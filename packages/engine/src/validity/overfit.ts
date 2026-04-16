/** Tests that look at every attempt at once. Each row is the return series of one attempt. */
import { core } from '../core/core.ts';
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
  const c = core();
  const rows = c.scope((scope) => {
    const length = c.exports.edge_split_count(blocks) * 3;
    const out = scope.space(length);
    c.exports.edge_cross_validate(scope.copy(flatten(trials)), k, n, blocks, perYear, out);
    return Array.from(c.view(out, length));
  });
  const points: [number, number][] = [];
  const ranks: number[] = [];
  for (let i = 0; i < rows.length; i += 3) {
    points.push([rows[i]!, rows[i + 1]!]);
    ranks.push(rows[i + 2]!);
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
  const c = core();
  return c.scope((scope) => {
    const out = scope.space(2);
    const data = scope.copy(flatten(trials));
    const n = trials[0]!.length;
    c.exports.edge_superior_ability(data, trials.length, n, samples, block, seed, out);
    const [statistic, p] = c.view(out, 2) as unknown as [number, number];
    return { statistic, p };
  });
}

/** One block of memory with a row for each attempt. */
export function flatten(trials: ArrayLike<number>[]): Float32Array {
  const n = trials[0]!.length;
  const out = new Float32Array(trials.length * n);
  trials.forEach((r, i) => {
    out.set(r, i * n);
  });
  return out;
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
