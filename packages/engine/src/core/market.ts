/** Passes panels and portfolio settings to the Rust core. */
import type { Panel } from '../data/panel.ts';
import type { PortfolioSpec } from '../lang/ast.ts';
import { core } from './core.ts';

const delisted = new WeakMap<Panel, Int32Array>();

export function delistedDays(panel: Panel): Int32Array {
  let days = delisted.get(panel);
  if (!days) {
    days = Int32Array.from(panel.assets, (a) => a.delisted ?? -1);
    delisted.set(panel, days);
  }
  return days;
}

/** Order must match `Spec::from_numbers` in the Rust core. */
export function specNumbers(s: PortfolioSpec): Float64Array {
  return Float64Array.of(
    ['proportional', 'rank', 'equal'].indexOf(s.weights),
    Number(s.neutral),
    Number(s.longOnly),
    s.volatility ?? Number.NaN,
    s.leverage,
    s.maxWeight,
    s.cost,
    s.impact,
    s.borrow,
    s.maxDrawdown ?? Number.NaN,
  );
}

/** Address of a column, or zero when the panel does not have it. */
export const column = (data: Float64Array | undefined) => (data ? core().pin(data) : 0);
