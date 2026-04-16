/** Fast simulator, for the search. The work happens in `simulate.rs`. */
import { core } from '../core/core.ts';
import { column, delistedDays, specNumbers } from '../core/market.ts';
import type { Panel } from '../data/panel.ts';
import type { PortfolioSpec } from '../lang/ast.ts';
import type { Targets } from './targets.ts';

export interface Simulation {
  /** Net return of each day. */
  returns: Float64Array;
  /** Return of each day before costs. */
  gross: Float64Array;
  /** Value traded each day, as a share of equity. */
  turnover: Float64Array;
  /** First day on which something was traded. */
  start: number;
}

export function simulate(targets: Targets, panel: Panel, spec: PortfolioSpec): Simulation {
  const t = panel.days.length;
  const { close, open, volume } = panel.fields;
  const c = core();
  return c.scope((scope) => {
    const out = scope.space(3 * t);
    const start = c.exports.edge_simulate(
      scope.copy(targets.weights),
      scope.copy(targets.rebalance),
      panel.assets.length,
      t,
      column(close),
      column(open),
      column(volume),
      c.pin(panel.fresh),
      c.pin(delistedDays(panel)),
      scope.copy(specNumbers(spec)),
      out,
    );
    const all = c.view(out, 3 * t);
    return {
      returns: all.slice(0, t),
      gross: all.slice(t, 2 * t),
      turnover: all.slice(2 * t),
      start,
    };
  });
}
