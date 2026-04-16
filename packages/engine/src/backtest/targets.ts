/** Turns signal values into target weights. Each target uses data up to the close of its own day. */
import { core } from '../core/core.ts';
import { specNumbers } from '../core/market.ts';
import type { Panel } from '../data/panel.ts';
import type { PortfolioSpec } from '../lang/ast.ts';

export interface Targets {
  /** Weight per asset and day. Only rows on rebalance days have meaning. */
  weights: Float64Array;
  /** 1 on days when new targets are set. */
  rebalance: Uint8Array;
  /** First day with a target, or the number of days if there is none. */
  first: number;
}

/** The first trading day of each week or month, which is known without looking ahead. */
export function rebalanceDays(days: Int32Array, rule: PortfolioSpec['rebalance']): Uint8Array {
  const period = (day: number) => {
    if (rule === 'daily') return day;
    if (rule === 'weekly') return Math.floor((day + 3) / 7);
    const date = new Date(day * 86_400_000);
    return date.getUTCFullYear() * 12 + date.getUTCMonth();
  };
  const out = new Uint8Array(days.length);
  let last = Number.NaN;
  for (let d = 0; d < days.length; d++) {
    const p = period(days[d]!);
    if (p !== last) out[d] = 1;
    last = p;
  }
  return out;
}

export function buildTargets(
  signal: Float64Array,
  panel: Panel,
  spec: PortfolioSpec,
  returns = dailyReturns(panel),
): Targets {
  const assets = panel.assets.length;
  const t = panel.days.length;
  const c = core();
  return c.scope((scope) => {
    const rebalance = rebalanceDays(panel.days, spec.rebalance);
    const flags = scope.copy(rebalance);
    const weights = scope.space(assets * t);
    const first = c.exports.edge_targets(
      scope.copy(signal),
      c.pin(panel.fields.close!),
      c.pin(returns),
      assets,
      t,
      scope.copy(specNumbers(spec)),
      flags,
      weights,
    );
    rebalance.set(new Uint8Array(c.exports.memory.buffer, flags, t));
    return { weights: c.view(weights, assets * t).slice(), rebalance, first };
  });
}

const known = new WeakMap<Panel, Float64Array>();

/** Close-to-close returns for all assets, with zero where a price is missing. */
export function dailyReturns(panel: Panel): Float64Array {
  let returns = known.get(panel);
  if (!returns) {
    const { close } = panel.fields as { close: Float64Array };
    const c = core();
    returns = c.scope((scope) => {
      const out = scope.space(close.length);
      c.exports.edge_returns(out, scope.copy(close), panel.assets.length, panel.days.length);
      return c.view(out, close.length).slice();
    });
    known.set(panel, returns);
  }
  return returns;
}
