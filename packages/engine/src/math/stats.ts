/** Descriptive statistics. Every function skips missing values unless it says otherwise. */
import { normalInv } from './special.ts';

export type Vec = ArrayLike<number>;

export function finite(x: Vec): Float64Array {
  const out = new Float64Array(x.length);
  let n = 0;
  for (let i = 0; i < x.length; i++) if (Number.isFinite(x[i]!)) out[n++] = x[i]!;
  return out.slice(0, n);
}

export function mean(x: Vec): number {
  let sum = 0;
  let n = 0;
  for (let i = 0; i < x.length; i++) {
    const v = x[i]!;
    if (v === v) {
      sum += v;
      n++;
    }
  }
  return n ? sum / n : Number.NaN;
}

export function variance(x: Vec, ddof = 1): number {
  const m = mean(x);
  let sum = 0;
  let n = 0;
  for (let i = 0; i < x.length; i++) {
    const v = x[i]!;
    if (v === v) {
      sum += (v - m) ** 2;
      n++;
    }
  }
  return n > ddof ? sum / (n - ddof) : Number.NaN;
}

export const std = (x: Vec, ddof = 1) => Math.sqrt(variance(x, ddof));

/** Skewness and kurtosis from population moments. Kurtosis of a normal variable is 3. */
export function moments(x: Vec): {
  n: number;
  mean: number;
  std: number;
  skew: number;
  kurtosis: number;
} {
  const m = mean(x);
  let n = 0;
  let m2 = 0;
  let m3 = 0;
  let m4 = 0;
  for (let i = 0; i < x.length; i++) {
    const v = x[i]!;
    if (v !== v) continue;
    const d = v - m;
    n++;
    m2 += d * d;
    m3 += d * d * d;
    m4 += d * d * d * d;
  }
  m2 /= n;
  const flat = !(m2 > 0);
  return {
    n,
    mean: m,
    std: Math.sqrt((m2 * n) / (n - 1)),
    skew: flat ? 0 : m3 / n / m2 ** 1.5,
    kurtosis: flat ? 3 : m4 / n / (m2 * m2),
  };
}

export function covariance(x: Vec, y: Vec): number {
  let n = 0;
  let mx = 0;
  let my = 0;
  let c = 0;
  for (let i = 0; i < x.length; i++) {
    const a = x[i]!;
    const b = y[i]!;
    if (a !== a || b !== b) continue;
    n++;
    const dx = a - mx;
    mx += dx / n;
    my += (b - my) / n;
    c += dx * (b - my);
  }
  return n > 1 ? c / (n - 1) : Number.NaN;
}

export function correlation(x: Vec, y: Vec): number {
  let n = 0;
  let sx = 0;
  let sy = 0;
  for (let i = 0; i < x.length; i++) {
    if (x[i] !== x[i] || y[i] !== y[i]) continue;
    n++;
    sx += x[i]!;
    sy += y[i]!;
  }
  if (n < 2) return Number.NaN;
  sx /= n;
  sy /= n;
  let xx = 0;
  let yy = 0;
  let xy = 0;
  for (let i = 0; i < x.length; i++) {
    if (x[i] !== x[i] || y[i] !== y[i]) continue;
    const a = x[i]! - sx;
    const b = y[i]! - sy;
    xx += a * a;
    yy += b * b;
    xy += a * b;
  }
  return xx > 0 && yy > 0 ? xy / Math.sqrt(xx * yy) : Number.NaN;
}

/** Average ranks starting at 1, with ties sharing their mean rank. Missing values stay missing. */
export function ranks(x: Vec): Float64Array {
  const index: number[] = [];
  for (let i = 0; i < x.length; i++) if (x[i] === x[i]) index.push(i);
  index.sort((a, b) => x[a]! - x[b]!);
  const out = new Float64Array(x.length).fill(Number.NaN);
  for (let i = 0; i < index.length; ) {
    let j = i;
    while (j + 1 < index.length && x[index[j + 1]!] === x[index[i]!]) j++;
    for (let k = i; k <= j; k++) out[index[k]!] = (i + j) / 2 + 1;
    i = j + 1;
  }
  return out;
}

export const spearman = (x: Vec, y: Vec) => correlation(ranks(x), ranks(y));

/** Quantile by linear interpolation, the default in NumPy. */
export function quantile(x: Vec, q: number): number {
  return sortedQuantile(finite(x).sort(), q);
}

export function sortedQuantile(sorted: Vec, q: number): number {
  if (!sorted.length) return Number.NaN;
  const h = (sorted.length - 1) * q;
  const lo = Math.floor(h);
  const hi = Math.min(lo + 1, sorted.length - 1);
  return sorted[lo]! + (h - lo) * (sorted[hi]! - sorted[lo]!);
}

export const median = (x: Vec) => quantile(x, 0.5);

/** Map values to normal scores by rank. */
export function normalScores(x: Vec): Float64Array {
  const r = ranks(x);
  const n = finite(x).length;
  return r.map((v) => (v === v ? normalInv(v / (n + 1)) : v));
}

export function histogram(x: Vec, bins: number): { edges: number[]; counts: number[] } {
  const v = finite(x).sort();
  const lo = v[0] ?? 0;
  const hi = v[v.length - 1] ?? 1;
  const width = (hi - lo) / bins || 1;
  const counts = new Array<number>(bins).fill(0);
  for (const value of v) counts[Math.min(bins - 1, Math.floor((value - lo) / width))]!++;
  return { edges: Array.from({ length: bins + 1 }, (_, i) => lo + i * width), counts };
}
