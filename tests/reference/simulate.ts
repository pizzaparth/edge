// The first version of this code, kept to check the Rust core against. Not used by the app.
/** Fast simulator: walks the arrays once. The search calls it thousands of times. */
import type { Panel } from '../../packages/engine/src/data/panel.ts';
import type { PortfolioSpec } from '../../packages/engine/src/lang/ast.ts';
import { CostModel } from './costs.ts';
import type { Targets } from './targets.ts';

export interface Simulation {
  /** Net return of each day. */
  returns: Float64Array;
  /** Return of each day before costs. */
  gross: Float64Array;
  /** Value traded each day, as a share of equity. */
  turnover: Float64Array;
  /** First day on which a position can earn something. */
  start: number;
}

/** Days out of the market after the drawdown limit is hit. */
export const COOL_OFF = 63;

export function simulate(
  targets: Targets,
  panel: Panel,
  spec: PortfolioSpec,
  costs = new CostModel(panel, spec),
): Simulation {
  const assets = panel.assets.length;
  const t = panel.days.length;
  const { close, open } = panel.fields as { close: Float64Array; open?: Float64Array };
  const { fresh } = panel;
  const net = new Float64Array(t);
  const gross = new Float64Array(t);
  const turnover = new Float64Array(t);
  const held = new Float64Array(assets);
  const want = new Float64Array(assets).fill(Number.NaN);
  const last = new Float64Array(assets).fill(Number.NaN);
  const borrow = spec.borrow / 252;
  let equity = 1;
  let peak = 1;
  let resume = -1;
  let start = t;

  const move = (price: Float64Array, d: number) => {
    let gain = 0;
    for (let a = 0; a < assets; a++) {
      const p = price[a * t + d]!;
      if (p !== p) continue;
      if (held[a] !== 0) {
        const change = held[a]! * (p / last[a]! - 1);
        held[a]! += change;
        gain += change;
      }
      last[a] = p;
    }
    equity += gain;
    return gain;
  };
  const fill = (d: number) => {
    let traded = 0;
    let paid = 0;
    const base = equity;
    for (let a = 0; a < assets; a++) {
      const i = a * t + d;
      let target = want[a]!;
      const gone = panel.assets[a]!.delisted;
      if (gone !== undefined && d > gone) target = 0;
      else if (!fresh[i]) continue;
      if (target !== target) continue;
      const trade = target * base - held[a]!;
      want[a] = Number.NaN;
      if (trade === 0) continue;
      const size = Math.abs(trade);
      traded += size;
      paid += size * costs.share(i, (size / base) * 1_000_000);
      held[a] = target * base;
    }
    equity -= paid;
    turnover[d] = traded / base;
    if (traded && start === t) start = d;
    return paid;
  };

  for (let d = 0; d < t; d++) {
    const before = equity;
    let gain = 0;
    let paid = 0;
    if (borrow) {
      for (let a = 0; a < assets; a++) if (held[a]! < 0) paid -= held[a]! * borrow;
      equity -= paid;
    }
    if (open) {
      gain += move(open, d);
      paid += fill(d);
      gain += move(close, d);
    } else {
      gain += move(close, d);
      paid += fill(d);
    }
    gross[d] = gain / before;
    net[d] = equity / before - 1;
    if (!(equity > 1e-9)) {
      // The account is empty, so the simulation ends here.
      net[d] = -1;
      break;
    }
    if (spec.maxDrawdown !== null) {
      if (equity > peak) peak = equity;
      if (d >= resume && equity < peak * (1 - spec.maxDrawdown)) {
        resume = d + COOL_OFF;
        peak = equity;
        want.fill(0);
        continue;
      }
      if (d < resume) {
        peak = equity;
        continue;
      }
    }
    if (targets.rebalance[d])
      for (let a = 0; a < assets; a++) want[a] = targets.weights[a * t + d]!;
  }
  return { returns: net, gross, turnover, start };
}
