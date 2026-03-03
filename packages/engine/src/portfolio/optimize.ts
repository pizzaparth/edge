/** Portfolio weights from a covariance matrix and, for some methods, expected returns. */
import { eigenSymmetric, type Matrix, matVec } from '../math/linalg.ts';

export interface Constraints {
  /** Smallest and largest weight of one asset. */
  min?: number;
  max?: number;
  /** Required sum of weights. Null leaves it free. */
  sum?: number | null;
}

/**
 * Closest point that satisfies the limits. With a fixed sum, a single shift applied to every
 * weight solves it, and the right shift is found by bisection.
 */
export function project(v: Float64Array, c: Required<Constraints>): Float64Array {
  const clip = (shift: number) => v.map((x) => Math.max(c.min, Math.min(c.max, x - shift)));
  if (c.sum === null) return clip(0);
  if (c.sum > v.length * c.max + 1e-12 || c.sum < v.length * c.min - 1e-12) {
    throw new Error('No portfolio satisfies these limits.');
  }
  let lo = Math.min(...v) - c.max;
  let hi = Math.max(...v) - c.min;
  for (let i = 0; i < 100; i++) {
    const mid = (lo + hi) / 2;
    if (clip(mid).reduce((s, x) => s + x, 0) > c.sum) lo = mid;
    else hi = mid;
  }
  return clip((lo + hi) / 2);
}

/** Maximise mean'w - aversion / 2 * w'Cw under the limits, by accelerated projected gradient. */
export function meanVariance(
  covariance: Matrix,
  mean: ArrayLike<number>,
  aversion: number,
  constraints: Constraints = {},
): Float64Array {
  const k = covariance.rows;
  const c = { min: 0, max: 1, sum: 1, ...constraints } as Required<Constraints>;
  const top = eigenSymmetric(covariance).values[0]! * aversion;
  const step = 1 / (top || 1);
  let w = project(new Float64Array(k).fill((c.sum ?? 0) / k), c);
  let y = w;
  let momentum = 1;
  for (let i = 0; i < 20_000; i++) {
    const slope = matVec(covariance, y);
    const next = project(
      y.map((v, j) => v - step * (aversion * slope[j]! - mean[j]!)),
      c,
    );
    let change = 0;
    let uphill = 0;
    for (let j = 0; j < k; j++) {
      change = Math.max(change, Math.abs(next[j]! - w[j]!));
      uphill += (y[j]! - next[j]!) * (next[j]! - w[j]!);
    }
    // Drop the accumulated speed when it points the wrong way.
    const m = uphill > 0 ? 1 : (1 + Math.sqrt(1 + 4 * momentum * momentum)) / 2;
    const push = uphill > 0 ? 0 : (momentum - 1) / m;
    y = next.map((v, j) => v + push * (v - w[j]!));
    momentum = m;
    w = next;
    if (change < 1e-13 && i > 10) break;
  }
  return w;
}

export const minimumVariance = (covariance: Matrix, constraints?: Constraints) =>
  meanVariance(covariance, new Float64Array(covariance.rows), 1, constraints);

export interface FrontierPoint {
  weights: Float64Array;
  mean: number;
  volatility: number;
  sharpe: number;
}

/** The best trade-offs between risk and expected return, from cautious to bold. */
export function efficientFrontier(
  covariance: Matrix,
  mean: ArrayLike<number>,
  constraints: Constraints = {},
  points = 24,
): FrontierPoint[] {
  const scale = eigenSymmetric(covariance).values[0]!;
  const reach = Math.max(...Array.from(mean, Math.abs)) || 1;
  return Array.from({ length: points }, (_, i) => {
    const aversion = (reach / scale) * 10 ** (3.5 - (5 * i) / (points - 1));
    return describe(meanVariance(covariance, mean, aversion, constraints), covariance, mean);
  });
}

function describe(w: Float64Array, c: Matrix, mean: ArrayLike<number>): FrontierPoint {
  const cw = matVec(c, w);
  let m = 0;
  let v = 0;
  for (let i = 0; i < w.length; i++) {
    m += w[i]! * mean[i]!;
    v += w[i]! * cw[i]!;
  }
  const volatility = Math.sqrt(v);
  return { weights: w, mean: m, volatility, sharpe: m / volatility };
}

export function maximumSharpe(
  covariance: Matrix,
  mean: ArrayLike<number>,
  constraints?: Constraints,
): Float64Array {
  return efficientFrontier(covariance, mean, constraints, 60).reduce((a, b) =>
    b.sharpe > a.sharpe ? b : a,
  ).weights;
}

/** Weights under which every asset adds the same amount of risk. Coordinate descent (Spinu). */
export function riskParity(covariance: Matrix, budget?: ArrayLike<number>): Float64Array {
  const k = covariance.rows;
  const c = covariance.data;
  const b = budget ? Float64Array.from(budget) : new Float64Array(k).fill(1 / k);
  const x = Float64Array.from({ length: k }, (_, i) => 1 / Math.sqrt(c[i * k + i]!));
  for (let round = 0; round < 1000; round++) {
    let change = 0;
    for (let i = 0; i < k; i++) {
      let others = 0;
      for (let j = 0; j < k; j++) if (j !== i) others += c[i * k + j]! * x[j]!;
      const v = c[i * k + i]!;
      const next = (-others + Math.sqrt(others * others + 4 * v * b[i]!)) / (2 * v);
      change = Math.max(change, Math.abs(next / x[i]! - 1));
      x[i] = next;
    }
    if (change < 1e-13) break;
  }
  const sum = x.reduce((s, v) => s + v, 0);
  return x.map((v) => v / sum);
}

/** Share of total risk that each position adds. */
export function riskContributions(covariance: Matrix, w: ArrayLike<number>): number[] {
  const cw = matVec(covariance, w);
  let total = 0;
  for (let i = 0; i < w.length; i++) total += w[i]! * cw[i]!;
  return Array.from(w, (v, i) => (v * cw[i]!) / total);
}

/**
 * Kelly weights maximise long-run growth. Estimated returns are uncertain, so a fraction of the
 * full bet is standard. `fraction` of 0.5 keeps three quarters of the growth at half the risk.
 */
export function kelly(
  covariance: Matrix,
  mean: ArrayLike<number>,
  options: { fraction?: number; min?: number; max?: number } = {},
): Float64Array {
  const { fraction = 0.5, min = 0, max = 1 } = options;
  return meanVariance(covariance, mean, 1 / fraction, { min, max, sum: null });
}

export interface HrpResult {
  weights: Float64Array;
  /** Asset order after similar assets are placed next to each other. */
  order: number[];
}

/**
 * Hierarchical risk parity (Lopez de Prado). Groups similar assets, then splits risk between
 * groups. It never inverts the covariance matrix, so it stays stable with many similar assets.
 */
export function hierarchicalRiskParity(covariance: Matrix): HrpResult {
  const k = covariance.rows;
  const c = covariance.data;
  const distance = (i: number, j: number) => {
    const r = c[i * k + j]! / Math.sqrt(c[i * k + i]! * c[j * k + j]!);
    return Math.sqrt(Math.max(0, (1 - r) / 2));
  };
  const between = (i: number, j: number) => {
    let s = 0;
    for (let q = 0; q < k; q++) s += (distance(i, q) - distance(j, q)) ** 2;
    return Math.sqrt(s);
  };
  let clusters = Array.from({ length: k }, (_, i) => [i]);
  const gap = Array.from({ length: k }, (_, i) =>
    Array.from({ length: k }, (_, j) => between(i, j)),
  );
  while (clusters.length > 1) {
    let best = [0, 1];
    let nearest = Number.POSITIVE_INFINITY;
    for (let i = 0; i < clusters.length; i++) {
      for (let j = i + 1; j < clusters.length; j++) {
        let d = Number.POSITIVE_INFINITY;
        for (const a of clusters[i]!) for (const b of clusters[j]!) d = Math.min(d, gap[a]![b]!);
        if (d < nearest) {
          nearest = d;
          best = [i, j];
        }
      }
    }
    const [i, j] = best as [number, number];
    const joined = [...clusters[i]!, ...clusters[j]!];
    clusters = [...clusters.filter((_, q) => q !== i && q !== j), joined];
  }
  const order = clusters[0]!;
  const w = new Float64Array(k).fill(1);
  const variance = (items: number[]) => {
    const inverse = items.map((i) => 1 / c[i * k + i]!);
    const sum = inverse.reduce((s, v) => s + v, 0);
    let v = 0;
    items.forEach((a, i) => {
      items.forEach((b, j) => {
        v += (inverse[i]! / sum) * (inverse[j]! / sum) * c[a * k + b]!;
      });
    });
    return v;
  };
  const divide = (items: number[]) => {
    if (items.length < 2) return;
    const half = items.length >> 1;
    const left = items.slice(0, half);
    const right = items.slice(half);
    const a = variance(left);
    const b = variance(right);
    for (const i of left) w[i]! *= b / (a + b);
    for (const i of right) w[i]! *= a / (a + b);
    divide(left);
    divide(right);
  };
  divide(order);
  return { weights: w, order };
}
