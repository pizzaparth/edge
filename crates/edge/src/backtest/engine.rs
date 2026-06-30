//! Event-driven backtest. It trades shares at the prices that were quoted, pays dividends in cash,
//! applies splits, and closes positions in companies that stop trading.
//!
//! Each day runs: corporate actions, open, close, fills, risk check, then the signal. Orders from
//! today's signal can fill tomorrow at the earliest.

use std::cmp::Reverse;
use std::collections::BinaryHeap;

use super::costs::{CAPITAL, Costs};
use super::simulate::COOL_OFF;
use super::targets::Targets;
use crate::Market;
use crate::data::{Action, ActionKind, Panel};
use crate::lang::Spec;

/// The order of the variants is the order of events within a day.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub enum Phase {
    Actions,
    Open,
    Close,
    Fill,
    Risk,
    Signal,
}

type Event = (usize, Phase);

#[derive(Clone, Copy, Debug)]
pub struct Trade {
    pub day: usize,
    pub asset: usize,
    pub shares: f64,
    pub price: f64,
    pub cost: f64,
    /// Trading days between the decision and the fill.
    pub delay: usize,
}

#[derive(Clone, Copy)]
struct Order {
    /// Desired position as a share of equity at the time of the fill.
    weight: f64,
    placed: usize,
}

/// Cash and positions, as a broker statement would show them.
pub struct Ledger {
    pub cash: f64,
    pub shares: Vec<f64>,
    pub price: Vec<f64>,
    /// Profit per asset after costs.
    pub profit: Vec<f64>,
    pub costs: f64,
    pub dividends: f64,
    pub borrowing: f64,
}

impl Ledger {
    pub fn new(assets: usize, cash: f64) -> Ledger {
        Ledger {
            cash,
            shares: vec![0.0; assets],
            price: vec![f64::NAN; assets],
            profit: vec![0.0; assets],
            costs: 0.0,
            dividends: 0.0,
            borrowing: 0.0,
        }
    }

    pub fn value(&self, asset: usize) -> f64 {
        if self.shares[asset] == 0.0 { 0.0 } else { self.shares[asset] * self.price[asset] }
    }

    pub fn equity(&self) -> f64 {
        (0..self.shares.len()).fold(self.cash, |s, a| s + self.value(a))
    }

    pub fn mark(&mut self, asset: usize, price: f64) {
        if self.shares[asset] != 0.0 {
            self.profit[asset] += self.shares[asset] * (price - self.price[asset]);
        }
        self.price[asset] = price;
    }

    pub fn split(&mut self, asset: usize, ratio: f64) {
        self.shares[asset] *= ratio;
        self.price[asset] /= ratio;
    }

    /// Holders receive the dividend and short sellers pay it.
    pub fn dividend(&mut self, asset: usize, cash: f64) {
        let amount = self.shares[asset] * cash;
        self.cash += amount;
        self.dividends += amount;
        self.profit[asset] += amount;
        // The share is worth less by what it paid. This matters until the next price arrives.
        if self.price[asset] > cash {
            self.mark(asset, self.price[asset] - cash);
        }
    }

    fn borrow(&mut self, rate: f64) {
        for a in 0..self.shares.len() {
            let v = self.value(a);
            if v < 0.0 {
                self.cash += v * rate;
                self.borrowing -= v * rate;
                self.profit[a] += v * rate;
            }
        }
    }

    pub fn trade(&mut self, t: &Trade) {
        self.shares[t.asset] += t.shares;
        self.cash -= t.shares * t.price + t.cost;
        self.costs += t.cost;
        self.profit[t.asset] -= t.cost;
    }
}

pub struct Backtest {
    /// Value of one unit of starting capital.
    pub equity: Vec<f64>,
    pub returns: Vec<f64>,
    pub gross: Vec<f64>,
    pub turnover: Vec<f64>,
    pub gross_exposure: Vec<f64>,
    pub net_exposure: Vec<f64>,
    /// End-of-day weights by asset and day.
    pub weights: Vec<f64>,
    pub trades: Vec<Trade>,
    /// Days on which the drawdown limit was hit.
    pub stops: Vec<usize>,
    pub ledger: Ledger,
    pub start: usize,
}

struct Engine<'a> {
    market: Market<'a>,
    targets: &'a Targets,
    spec: &'a Spec,
    actions: &'a [Action],
    costs: Costs,
    orders: Vec<Option<Order>>,
    queue: BinaryHeap<Reverse<Event>>,
    next_action: usize,
    peak: f64,
    resume: usize,
    spent_before: f64,
    out: Backtest,
}

pub fn run(targets: &Targets, panel: &Panel, spec: &Spec) -> Backtest {
    let market = panel.quotes();
    let (assets, days) = (market.assets, market.days);
    let mut engine = Engine {
        market,
        targets,
        spec,
        actions: &panel.actions,
        costs: Costs::new(&panel.market(), spec),
        orders: vec![None; assets],
        queue: BinaryHeap::from([Reverse((0, Phase::Actions))]),
        next_action: 0,
        peak: CAPITAL,
        resume: 0,
        spent_before: 0.0,
        out: Backtest {
            equity: vec![CAPITAL; days],
            returns: vec![0.0; days],
            gross: vec![0.0; days],
            turnover: vec![0.0; days],
            gross_exposure: vec![0.0; days],
            net_exposure: vec![0.0; days],
            weights: vec![0.0; assets * days],
            trades: vec![],
            stops: vec![],
            ledger: Ledger::new(assets, CAPITAL),
            start: days,
        },
    };
    while let Some(Reverse((day, phase))) = engine.queue.pop() {
        engine.handle(day, phase);
    }
    engine.out.equity.iter_mut().for_each(|v| *v /= CAPITAL);
    engine.out
}

impl Engine<'_> {
    fn push(&mut self, day: usize, phase: Phase) {
        self.queue.push(Reverse((day, phase)));
    }

    fn handle(&mut self, d: usize, phase: Phase) {
        let at_open = self.market.open.is_some();
        match phase {
            Phase::Actions => {
                self.apply_actions(d);
                self.push(d, if at_open { Phase::Open } else { Phase::Close });
            }
            Phase::Open => {
                self.mark(self.market.open.expect("an open price"), d);
                self.fill(d);
                self.push(d, Phase::Close);
            }
            Phase::Close => {
                self.mark(self.market.close, d);
                self.push(d, if at_open { Phase::Risk } else { Phase::Fill });
            }
            Phase::Fill => {
                self.fill(d);
                self.push(d, Phase::Risk);
            }
            Phase::Risk => self.risk(d),
            Phase::Signal => {
                for a in 0..self.market.assets {
                    let weight = self.targets.weights[a * self.market.days + d];
                    self.orders[a] = Some(Order { weight, placed: d });
                }
            }
        }
    }

    fn apply_actions(&mut self, d: usize) {
        let ledger = &mut self.out.ledger;
        self.spent_before = ledger.costs + ledger.borrowing;
        if self.spec.borrow > 0.0 {
            ledger.borrow(self.spec.borrow / 252.0);
        }
        while let Some(act) = self.actions.get(self.next_action).filter(|act| act.day <= d) {
            match act.kind {
                ActionKind::Split => ledger.split(act.asset, act.value),
                ActionKind::Dividend => ledger.dividend(act.asset, act.value),
            }
            self.next_action += 1;
        }
    }

    fn mark(&mut self, prices: &[f64], d: usize) {
        for a in 0..self.market.assets {
            let p = prices[a * self.market.days + d];
            if !p.is_nan() {
                self.out.ledger.mark(a, p);
            }
        }
    }

    fn fill(&mut self, d: usize) {
        let market = self.market;
        let prices = market.open.unwrap_or(market.close);
        let base = self.out.ledger.equity();
        let mut traded = 0.0;
        for a in 0..market.assets {
            let i = a * market.days + d;
            let gone = market.gone(a, d);
            let order = if gone {
                Order { weight: 0.0, placed: market.delisted[a] as usize }
            } else {
                match self.orders[a] {
                    Some(order) if market.fresh[i] != 0 => order,
                    _ => continue,
                }
            };
            self.orders[a] = None;
            let ledger = &mut self.out.ledger;
            let change = order.weight * base - ledger.value(a);
            if change == 0.0 || (order.weight == 0.0 && ledger.shares[a] == 0.0) {
                continue;
            }
            let price = if gone { ledger.price[a] } else { prices[i] };
            let size = change.abs();
            // Selling everything must leave exactly nothing behind.
            let shares = if order.weight == 0.0 { -ledger.shares[a] } else { change / price };
            let trade = Trade {
                day: d,
                asset: a,
                shares,
                price,
                cost: size * self.costs.share(i, size / base * CAPITAL),
                delay: d - order.placed,
            };
            traded += size;
            ledger.trade(&trade);
            self.out.trades.push(trade);
        }
        self.out.turnover[d] = traded / base;
        if traded > 0.0 && self.out.start == market.days {
            self.out.start = d;
        }
    }

    fn risk(&mut self, d: usize) {
        let days = self.market.days;
        let out = &mut self.out;
        let now = out.ledger.equity();
        let before = if d > 0 { out.equity[d - 1] } else { CAPITAL };
        let spent = out.ledger.costs + out.ledger.borrowing - self.spent_before;
        out.equity[d] = now;
        out.returns[d] = now / before - 1.0;
        out.gross[d] = (now + spent) / before - 1.0;
        for a in 0..self.market.assets {
            let w = out.ledger.value(a) / now;
            out.weights[a * days + d] = w;
            out.gross_exposure[d] += w.abs();
            out.net_exposure[d] += w;
        }
        if now.is_nan() || now <= CAPITAL * 1e-9 {
            out.returns[d] = -1.0;
            out.equity[d..].fill(0.0);
            return;
        }
        if d + 1 < days {
            self.push(d + 1, Phase::Actions);
        }
        if let Some(limit) = self.spec.max_drawdown {
            self.peak = f64::max(self.peak, now);
            if d >= self.resume && now < self.peak * (1.0 - limit) {
                self.resume = d + COOL_OFF;
                self.peak = now;
                self.out.stops.push(d);
                self.orders.fill(Some(Order { weight: 0.0, placed: d }));
                return;
            }
            if d < self.resume {
                self.peak = now;
                return;
            }
        }
        if self.targets.rebalance[d] {
            self.push(d, Phase::Signal);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn events_run_by_day_and_then_by_phase() {
        use Phase::{Actions, Close, Fill, Open, Risk, Signal};
        let mut queue = BinaryHeap::new();
        for day in [3, 1, 2] {
            for phase in [Signal, Fill, Open, Actions, Close, Risk] {
                queue.push(Reverse((day, phase)));
            }
        }
        let seen: Vec<Event> = std::iter::from_fn(|| queue.pop().map(|e| e.0)).collect();
        assert_eq!(seen[..6], [Actions, Open, Close, Fill, Risk, Signal].map(|p| (1, p)));
        assert!(seen.is_sorted());
    }

    #[test]
    fn splits_change_shares_and_dividends_change_cash() {
        let mut l = Ledger::new(1, 1000.0);
        l.mark(0, 100.0);
        l.trade(&Trade { day: 0, asset: 0, shares: 10.0, price: 100.0, cost: 0.0, delay: 1 });
        l.split(0, 4.0);
        assert_eq!((l.shares[0], l.equity()), (40.0, 1000.0));
        l.dividend(0, 0.5);
        assert_eq!(l.cash, 20.0);
    }

    #[test]
    fn equity_equals_starting_cash_plus_profit() {
        let mut l = Ledger::new(2, 500.0);
        l.mark(0, 10.0);
        l.mark(1, 20.0);
        l.trade(&Trade { day: 0, asset: 0, shares: 30.0, price: 10.0, cost: 1.5, delay: 1 });
        l.trade(&Trade { day: 0, asset: 1, shares: -8.0, price: 20.0, cost: 0.7, delay: 1 });
        l.mark(0, 12.5);
        l.borrow(0.001);
        l.mark(1, 26.0);
        let profit: f64 = l.profit.iter().sum();
        assert!((l.equity() - 500.0 - profit).abs() < 1e-9);
    }
}
