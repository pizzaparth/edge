//! Fast simulator: walks the arrays once. A search calls it thousands of times.

use super::costs::{CAPITAL, Costs};
use super::targets::Targets;
use crate::Market;
use crate::lang::Spec;

/// Days out of the market after the drawdown limit is hit.
pub const COOL_OFF: usize = 63;

pub struct Simulation {
    /// Net return of each day.
    pub net: Vec<f64>,
    /// Return of each day before costs.
    pub gross: Vec<f64>,
    /// Value traded each day, as a share of equity.
    pub turnover: Vec<f64>,
    /// First day on which something was traded, or the number of days.
    pub start: usize,
}

struct Book<'a> {
    market: &'a Market<'a>,
    costs: Costs,
    held: Vec<f64>,
    /// Target weights that have not been filled yet. NaN means none.
    want: Vec<f64>,
    last: Vec<f64>,
    equity: f64,
    start: usize,
}

impl Book<'_> {
    fn reprice(&mut self, price: &[f64], d: usize) -> f64 {
        let mut gain = 0.0;
        for a in 0..self.held.len() {
            let p = price[a * self.market.days + d];
            if p.is_nan() {
                continue;
            }
            if self.held[a] != 0.0 {
                let change = self.held[a] * (p / self.last[a] - 1.0);
                self.held[a] += change;
                gain += change;
            }
            self.last[a] = p;
        }
        self.equity += gain;
        gain
    }

    /// Returns the value traded as a share of equity.
    fn fill(&mut self, d: usize) -> f64 {
        let base = self.equity;
        let (mut traded, mut paid) = (0.0, 0.0);
        for a in 0..self.held.len() {
            let i = a * self.market.days + d;
            let target = if self.market.gone(a, d) {
                0.0
            } else if self.market.fresh[i] == 0 {
                continue;
            } else {
                self.want[a]
            };
            if target.is_nan() {
                continue;
            }
            let trade = target * base - self.held[a];
            self.want[a] = f64::NAN;
            if trade == 0.0 {
                continue;
            }
            let size = trade.abs();
            traded += size;
            paid += size * self.costs.share(i, size / base * CAPITAL);
            self.held[a] = target * base;
        }
        self.equity -= paid;
        if traded > 0.0 && self.start == self.market.days {
            self.start = d;
        }
        traded / base
    }
}

pub fn run(targets: &Targets, market: &Market, spec: &Spec) -> Simulation {
    let days = market.days;
    let mut out = Simulation {
        net: vec![0.0; days],
        gross: vec![0.0; days],
        turnover: vec![0.0; days],
        start: days,
    };
    let mut book = Book {
        market,
        costs: Costs::new(market, spec),
        held: vec![0.0; market.assets],
        want: vec![f64::NAN; market.assets],
        last: vec![f64::NAN; market.assets],
        equity: 1.0,
        start: days,
    };
    let borrow = spec.borrow / 252.0;
    let mut peak = 1.0;
    let mut resume = 0;
    for d in 0..days {
        let before = book.equity;
        if borrow > 0.0 {
            let fee = book.held.iter().filter(|h| **h < 0.0).fold(0.0, |s, h| s - h * borrow);
            book.equity -= fee;
        }
        let mut gain = 0.0;
        if let Some(open) = market.open {
            gain += book.reprice(open, d);
            out.turnover[d] = book.fill(d);
            gain += book.reprice(market.close, d);
        } else {
            gain += book.reprice(market.close, d);
            out.turnover[d] = book.fill(d);
        }
        out.gross[d] = gain / before;
        out.net[d] = book.equity / before - 1.0;
        if book.equity.is_nan() || book.equity <= 1e-9 {
            // The account is empty, so the simulation ends here.
            out.net[d] = -1.0;
            break;
        }
        if let Some(limit) = spec.max_drawdown {
            peak = f64::max(peak, book.equity);
            if d >= resume && book.equity < peak * (1.0 - limit) {
                resume = d + COOL_OFF;
                peak = book.equity;
                book.want.fill(0.0);
                continue;
            }
            if d < resume {
                peak = book.equity;
                continue;
            }
        }
        if targets.rebalance[d] {
            for a in 0..market.assets {
                book.want[a] = targets.weights[a * days + d];
            }
        }
    }
    out.start = book.start;
    out
}
