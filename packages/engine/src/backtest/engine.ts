/**
 * Event-driven backtest. It trades shares at the prices that were quoted, pays dividends in
 * cash, applies splits, and closes positions in companies that stop trading.
 *
 * Each day runs: corporate actions, open, close, fills, risk check, then the signal. Orders
 * from today's signal can fill tomorrow at the earliest. Orders fill at the open when the data
 * has one, and at the close otherwise.
 */
import type { Panel } from '../data/panel.ts';
import type { PortfolioSpec } from '../lang/ast.ts';
import { CAPITAL, CostModel } from './costs.ts';
import { EventQueue } from './events.ts';
import { Ledger, type Trade } from './ledger.ts';
import { COOL_OFF } from './simulate.ts';
import type { Targets } from './targets.ts';

interface Order {
  asset: number;
  /** Desired position as a share of equity at the time of the fill. */
  weight: number;
  placed: number;
}

export interface Backtest {
  equity: Float64Array;
  returns: Float64Array;
  gross: Float64Array;
  turnover: Float64Array;
  /** Long plus short exposure, and long minus short, as shares of equity. */
  grossExposure: Float64Array;
  netExposure: Float64Array;
  /** End-of-day weights by asset and day. */
  weights: Float64Array;
  trades: Trade[];
  /** Profit by asset, as a share of starting capital. */
  profit: number[];
  costs: number;
  dividends: number;
  borrowing: number;
  /** Fills that had to wait because no price was quoted. */
  delayed: number;
  stops: number[];
  start: number;
}

export function runBacktest(targets: Targets, panel: Panel, spec: PortfolioSpec): Backtest {
  const assets = panel.assets.length;
  const t = panel.days.length;
  const quoted = panel.raw ?? panel.fields;
  const close = quoted.close!;
  const open = quoted.open;
  const costs = new CostModel(panel, spec);
  const ledger = new Ledger(assets, CAPITAL);
  const orders = new Map<number, Order>();
  const queue = new EventQueue();

  const equity = new Float64Array(t).fill(CAPITAL);
  const out = {
    returns: new Float64Array(t),
    gross: new Float64Array(t),
    turnover: new Float64Array(t),
    grossExposure: new Float64Array(t),
    netExposure: new Float64Array(t),
    weights: new Float64Array(assets * t),
  };
  const stops: number[] = [];
  let start = t;
  let peak = CAPITAL;
  let resume = -1;
  let ruined = false;
  let action = 0;
  let spentBefore = 0;

  const mark = (prices: Float64Array, d: number) => {
    for (let a = 0; a < assets; a++) {
      const p = prices[a * t + d]!;
      if (p === p) ledger.mark(a, p);
    }
  };

  const handlers = {
    actions(d: number) {
      spentBefore = ledger.costs + ledger.borrowing;
      if (spec.borrow) ledger.borrow(spec.borrow / 252);
      for (; action < panel.actions.length && panel.actions[action]!.day <= d; action++) {
        const act = panel.actions[action]!;
        if (act.kind === 'split') ledger.split(act.asset, act.value);
        else ledger.dividend(act.asset, act.value);
      }
      queue.push({ day: d, phase: open ? 'open' : 'close' });
    },
    open(d: number) {
      mark(open!, d);
      fill(d);
      queue.push({ day: d, phase: 'close' });
    },
    close(d: number) {
      mark(close, d);
      queue.push({ day: d, phase: open ? 'risk' : 'fill' });
    },
    fill(d: number) {
      fill(d);
      queue.push({ day: d, phase: 'risk' });
    },
    risk(d: number) {
      const now = ledger.equity();
      const before = d ? equity[d - 1]! : CAPITAL;
      const spent = ledger.costs + ledger.borrowing - spentBefore;
      equity[d] = now;
      out.returns[d] = now / before - 1;
      out.gross[d] = (now + spent) / before - 1;
      for (let a = 0; a < assets; a++) {
        const w = ledger.value(a) / now;
        out.weights[a * t + d] = w;
        out.grossExposure[d]! += Math.abs(w);
        out.netExposure[d]! += w;
      }
      if (!(now > CAPITAL * 1e-9)) {
        out.returns[d] = -1;
        equity.fill(0, d);
        ruined = true;
        return;
      }
      if (d + 1 < t) queue.push({ day: d + 1, phase: 'actions' });
      if (spec.maxDrawdown !== null) {
        if (now > peak) peak = now;
        if (d >= resume && now < peak * (1 - spec.maxDrawdown)) {
          resume = d + COOL_OFF;
          peak = now;
          stops.push(d);
          for (let a = 0; a < assets; a++) orders.set(a, { asset: a, weight: 0, placed: d });
          return;
        }
        if (d < resume) {
          peak = now;
          return;
        }
      }
      if (targets.rebalance[d]) queue.push({ day: d, phase: 'signal' });
    },
    signal(d: number) {
      for (let a = 0; a < assets; a++) {
        orders.set(a, { asset: a, weight: targets.weights[a * t + d]!, placed: d });
      }
    },
  };

  function fill(d: number) {
    const base = ledger.equity();
    const prices = open ?? close;
    let traded = 0;
    for (let a = 0; a < assets; a++) {
      const i = a * t + d;
      const gone = panel.assets[a]!.delisted;
      const dead = gone !== undefined && d > gone;
      const order = dead ? { asset: a, weight: 0, placed: gone } : orders.get(a);
      if (!order || (!dead && !panel.fresh[i])) continue;
      orders.delete(a);
      const change = order.weight * base - ledger.value(a);
      if (change === 0 || (order.weight === 0 && ledger.shares[a] === 0)) continue;
      const price = dead ? ledger.price[a]! : prices[i]!;
      const cost = Math.abs(change) * costs.share(i, (Math.abs(change) / base) * CAPITAL);
      traded += Math.abs(change);
      ledger.trade({
        day: d,
        asset: a,
        // Selling everything must leave exactly nothing behind.
        shares: order.weight === 0 ? -ledger.shares[a]! : change / price,
        price,
        cost,
        delay: d - order.placed,
      });
    }
    out.turnover[d] = traded / base;
    if (traded && start === t) start = d;
  }

  queue.push({ day: 0, phase: 'actions' });
  for (let e = queue.pop(); e && !ruined; e = queue.pop()) handlers[e.phase](e.day);

  return {
    ...out,
    equity: equity.map((v) => v / CAPITAL),
    trades: ledger.trades,
    profit: Array.from(ledger.profit, (p) => p / CAPITAL),
    costs: ledger.costs / CAPITAL,
    dividends: ledger.dividends / CAPITAL,
    borrowing: ledger.borrowing / CAPITAL,
    delayed: ledger.trades.filter((x) => x.delay > 1).length,
    stops,
    start,
  };
}
