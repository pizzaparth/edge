/** Rolling allocation: choose weights on past data, hold them for a month, repeat. */
import { mean } from '../math/stats.ts';
import { shrunkCovariance } from './covariance.ts';
import {
  type Constraints,
  hierarchicalRiskParity,
  kelly,
  maximumSharpe,
  minimumVariance,
  riskParity,
} from './optimize.ts';

export const METHODS = {
  equal: 'Equal weights',
  minimum: 'Minimum variance',
  sharpe: 'Mean-variance',
  parity: 'Risk parity',
  hrp: 'Hierarchical risk parity',
  kelly: 'Half Kelly',
} as const;
export type Method = keyof typeof METHODS;

export function weightsFor(
  method: Method,
  history: ArrayLike<number>[],
  limits: Constraints = {},
): Float64Array {
  const k = history.length;
  if (method === 'equal' || k === 1) return new Float64Array(k).fill(1 / k);
  const { covariance } = shrunkCovariance(history);
  const mu = history.map((h) => mean(h));
  switch (method) {
    case 'minimum':
      return minimumVariance(covariance, limits);
    case 'sharpe':
      return mu.some((m) => m > 0)
        ? maximumSharpe(covariance, mu, limits)
        : minimumVariance(covariance, limits);
    case 'parity':
      return riskParity(covariance);
    case 'hrp':
      return hierarchicalRiskParity(covariance).weights;
    case 'kelly':
      return kelly(covariance, mu, { max: limits.max ?? 1 });
  }
}

export interface Allocation {
  method: Method;
  returns: Float64Array;
  /** Weights chosen at each step. */
  steps: { day: number; weights: number[] }[];
  /** First day with a position. */
  start: number;
}

export interface AllocationOptions {
  window?: number;
  every?: number;
  limits?: Constraints;
  /** Cost per unit of weight traded. */
  cost?: number;
  /** Largest acceptable fall from the peak. Exposure shrinks to zero as it gets closer. */
  drawdownLimit?: number | null;
}

export function allocate(
  series: ArrayLike<number>[],
  method: Method,
  options: AllocationOptions = {},
): Allocation {
  const { window = 252, every = 21, limits, cost = 0.0002, drawdownLimit = null } = options;
  const n = series[0]!.length;
  const data = series.map((s) => Float64Array.from(s, (v) => (v === v ? v : 0)));
  const returns = new Float64Array(n);
  const steps: Allocation['steps'] = [];
  let w = new Float64Array(series.length);
  let base = w;
  let equity = 1;
  let peak = 1;
  for (let t = window; t < n; t++) {
    let trade = 0;
    if ((t - window) % every === 0) {
      base = Float64Array.from(
        weightsFor(
          method,
          data.map((s) => s.subarray(t - window, t)),
          limits,
        ),
      );
      steps.push({ day: t, weights: Array.from(base) });
    }
    const next = base.map((v) => v * exposure(equity / peak - 1, drawdownLimit));
    for (let i = 0; i < w.length; i++) trade += Math.abs(next[i]! - w[i]!);
    w = next;
    let r = -trade * cost;
    for (let i = 0; i < w.length; i++) r += w[i]! * data[i]![t]!;
    returns[t] = r;
    equity *= 1 + r;
    peak = Math.max(peak, equity);
  }
  return { method, returns, steps, start: window };
}

/** Grossman and Zhou's rule: hold risk in proportion to the distance from the limit. */
export function exposure(drawdown: number, limit: number | null): number {
  if (limit === null) return 1;
  return Math.max(0, Math.min(1, (limit + drawdown) / (limit * (1 + drawdown))));
}
