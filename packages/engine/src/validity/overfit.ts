/** Tests that look at every attempt at once. Each row is the return series of one attempt. */
import { bootstrapIndex, combinations } from '../backtest/resample.ts';
import { Random } from '../math/random.ts';
import { ols } from '../math/regression.ts';

export interface Overfit {
  /** Probability that the best attempt in-sample is worse than the median out of sample. */
  probability: number;
  /** Chance that the chosen attempt loses money out of sample. */
  loss: number;
  /** Slope of out-of-sample on in-sample Sharpe for the chosen attempts. */
  slope: number;
  /** One point per split: in-sample and out-of-sample yearly Sharpe of the winner. */
  points: [number, number][];
  /** Relative rank out of sample of each winner, from 0 to 1. */
  ranks: number[];
}

/**
 * Probability of backtest overfitting by combinatorially symmetric cross-validation (Bailey,
 * Borwein, Lopez de Prado, Zhu). Splits time into blocks, picks the winner on every choice of
 * half the blocks, and checks how that winner ranks on the other half.
 */
export function backtestOverfitting(
  trials: ArrayLike<number>[],
  options: { blocks?: number; perYear?: number } = {},
): Overfit {
  const { blocks = 12, perYear = 52 } = options;
  const k = trials.length;
  const n = trials[0]!.length;
  if (k < 2) throw new Error('this test needs at least two attempts');
  const size = Math.floor(n / blocks);
  const sum = new Float64Array(k * blocks);
  const square = new Float64Array(k * blocks);
  trials.forEach((r, i) => {
    for (let b = 0; b < blocks; b++) {
      for (let t = b * size; t < (b + 1) * size; t++) {
        sum[i * blocks + b]! += r[t]!;
        square[i * blocks + b]! += r[t]! ** 2;
      }
    }
  });
  const half = (size * blocks) / 2;
  const ratio = (s: number, q: number) => {
    const m = s / half;
    const v = q / half - m * m;
    return v > 1e-18 ? (m / Math.sqrt(v)) * Math.sqrt(perYear) : 0;
  };
  const points: [number, number][] = [];
  const ranks: number[] = [];
  const outside = new Float64Array(k);
  for (const chosen of combinations(blocks, blocks / 2)) {
    const inside = new Uint8Array(blocks);
    for (const b of chosen) inside[b] = 1;
    let best = 0;
    let bestRatio = Number.NEGATIVE_INFINITY;
    for (let i = 0; i < k; i++) {
      let s1 = 0;
      let q1 = 0;
      let s2 = 0;
      let q2 = 0;
      for (let b = 0; b < blocks; b++) {
        const at = i * blocks + b;
        if (inside[b]) {
          s1 += sum[at]!;
          q1 += square[at]!;
        } else {
          s2 += sum[at]!;
          q2 += square[at]!;
        }
      }
      const r = ratio(s1, q1);
      outside[i] = ratio(s2, q2);
      if (r > bestRatio) {
        bestRatio = r;
        best = i;
      }
    }
    const mine = outside[best]!;
    let below = 0;
    let ties = 0;
    for (let i = 0; i < k; i++) {
      if (outside[i]! < mine) below++;
      else if (outside[i] === mine) ties++;
    }
    ranks.push((below + (ties + 1) / 2) / (k + 1));
    points.push([bestRatio, mine]);
  }
  const x = points.map((p) => p[0]);
  const varied = Math.max(...x) - Math.min(...x) > 1e-9;
  return {
    probability: ranks.filter((r) => r <= 0.5).length / ranks.length,
    loss: points.filter((p) => p[1] < 0).length / points.length,
    slope: varied
      ? ols(
          points.map((p) => p[1]),
          [x],
        ).beta[1]!
      : 0,
    points,
    ranks,
  };
}

/**
 * Hansen's test for superior predictive ability. Asks whether the best attempt beats zero once
 * the number of attempts, and the links between them, are taken into account.
 */
export function superiorAbility(
  trials: ArrayLike<number>[],
  options: { samples?: number; block?: number; seed?: number } = {},
): { statistic: number; p: number } {
  const { samples = 400, block = 4, seed = 1 } = options;
  const k = trials.length;
  const n = trials[0]!.length;
  const rng = new Random(seed);
  const mean = trials.map((r) => {
    let s = 0;
    for (let t = 0; t < n; t++) s += r[t]!;
    return s / n;
  });
  const index = new Int32Array(n);
  const count = new Float64Array(n);
  const boot = new Float64Array(k * samples);
  for (let b = 0; b < samples; b++) {
    bootstrapIndex(n, block, rng, index);
    count.fill(0);
    for (let t = 0; t < n; t++) count[index[t]!]!++;
    for (let i = 0; i < k; i++) {
      const r = trials[i]!;
      let s = 0;
      for (let t = 0; t < n; t++) s += count[t]! * r[t]!;
      boot[i * samples + b] = s / n - mean[i]!;
    }
  }
  const limit = Math.sqrt(2 * Math.log(Math.log(n)));
  let statistic = 0;
  const highest = new Float64Array(samples);
  for (let i = 0; i < k; i++) {
    let v = 0;
    for (let b = 0; b < samples; b++) v += boot[i * samples + b]! ** 2;
    const sd = Math.sqrt(v / samples);
    if (!(sd > 1e-15)) continue;
    const z = mean[i]! / sd;
    statistic = Math.max(statistic, z);
    // Clearly bad attempts keep their negative mean, so adding them does not weaken the test.
    const centre = z < -limit ? z : 0;
    for (let b = 0; b < samples; b++) {
      highest[b] = Math.max(highest[b]!, boot[i * samples + b]! / sd + centre);
    }
  }
  let above = 0;
  for (const h of highest) if (h >= statistic) above++;
  return { statistic, p: (above + 1) / (samples + 1) };
}

/** Adjust p-values for the number of tests. */
export function adjustP(p: number[], method: 'bonferroni' | 'holm' | 'bh'): number[] {
  const n = p.length;
  if (method === 'bonferroni') return p.map((v) => Math.min(1, v * n));
  const order = p.map((_, i) => i).sort((a, b) => p[a]! - p[b]!);
  const out = new Array<number>(n);
  if (method === 'holm') {
    let running = 0;
    order.forEach((i, r) => {
      running = Math.max(running, Math.min(1, p[i]! * (n - r)));
      out[i] = running;
    });
  } else {
    let running = 1;
    for (let r = n - 1; r >= 0; r--) {
      running = Math.min(running, (p[order[r]!]! * n) / (r + 1));
      out[order[r]!] = running;
    }
  }
  return out;
}
