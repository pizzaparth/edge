/** Splitting and resampling: walk-forward, purged cross-validation, and Monte Carlo. */
import { Random } from '../math/random.ts';
import { sortedQuantile } from '../math/stats.ts';
import { drawdowns, sharpe } from './metrics.ts';

export interface Fold {
  trainFrom: number;
  trainTo: number;
  testFrom: number;
  testTo: number;
}

/** Consecutive test periods, each after its own training period and a gap. */
export function walkForwardFolds(
  n: number,
  options: { train: number; test: number; gap?: number; expanding?: boolean },
): Fold[] {
  const { train, test, gap = 0, expanding = false } = options;
  const out: Fold[] = [];
  for (let from = train + gap; from + test / 2 <= n; from += test) {
    out.push({
      trainFrom: expanding ? 0 : from - gap - train,
      trainTo: from - gap,
      testFrom: from,
      testTo: Math.min(n, from + test),
    });
  }
  return out;
}

export interface WalkForward {
  folds: (Fold & { chosen: number; trainSharpe: number; testSharpe: number })[];
  /** The test periods joined together. */
  returns: Float64Array;
  from: number;
}

/**
 * Pick the best variant on each training period and record what it earned next. The variants
 * must already be causal, which every compiled strategy is.
 */
export function walkForward(
  variants: ArrayLike<number>[],
  options: { train: number; test: number; gap?: number; expanding?: boolean },
): WalkForward {
  const series = variants.map((v) => Float64Array.from(v));
  const n = series[0]!.length;
  const folds = walkForwardFolds(n, options).map((f) => {
    let chosen = 0;
    let trainSharpe = Number.NEGATIVE_INFINITY;
    series.forEach((v, i) => {
      const s = sharpe(v.subarray(f.trainFrom, f.trainTo));
      if (s > trainSharpe) {
        trainSharpe = s;
        chosen = i;
      }
    });
    const testSharpe = sharpe(series[chosen]!.subarray(f.testFrom, f.testTo));
    return { ...f, chosen, trainSharpe, testSharpe };
  });
  const from = folds[0]?.testFrom ?? n;
  const returns = new Float64Array(n - from);
  for (const f of folds)
    returns.set(series[f.chosen]!.subarray(f.testFrom, f.testTo), f.testFrom - from);
  return { folds, returns: returns.subarray(0, (folds.at(-1)?.testTo ?? from) - from), from };
}

export interface PurgedSplit {
  test: [number, number][];
  /** Training ranges, with days next to each test range removed. */
  train: [number, number][];
}

/**
 * Combinatorial purged cross-validation. Cuts the days into groups and uses every choice of
 * `testGroups` groups as a test set. `purge` days before each test range are dropped because
 * their labels overlap it, and `embargo` days after it because they are still correlated.
 */
export function purgedSplits(
  n: number,
  options: { groups?: number; testGroups?: number; purge?: number; embargo?: number } = {},
): PurgedSplit[] {
  const { groups = 6, testGroups = 2, purge = 0, embargo = 0 } = options;
  const edge = (g: number) => Math.round((g * n) / groups);
  return combinations(groups, testGroups).map((chosen) => {
    const test: [number, number][] = [];
    for (const g of chosen) {
      const last = test.at(-1);
      if (last && last[1] === edge(g)) last[1] = edge(g + 1);
      else test.push([edge(g), edge(g + 1)]);
    }
    const train: [number, number][] = [];
    let from = 0;
    for (const [a, b] of test) {
      if (a - purge > from) train.push([from, a - purge]);
      from = b + embargo;
    }
    if (from < n) train.push([from, n]);
    return { test, train };
  });
}

export function combinations(n: number, k: number): number[][] {
  const out: number[][] = [];
  const pick = (from: number, chosen: number[]) => {
    if (chosen.length === k) {
      out.push(chosen);
      return;
    }
    for (let i = from; i <= n - (k - chosen.length); i++) pick(i + 1, [...chosen, i]);
  };
  pick(0, []);
  return out;
}

/**
 * Row numbers for one stationary bootstrap sample (Politis and Romano). Blocks of random length
 * keep the short-term dependence that shuffling single days would destroy.
 */
export function bootstrapIndex(n: number, block: number, rng: Random, out = new Int32Array(n)) {
  const jump = 1 / block;
  let i = rng.int(n);
  for (let k = 0; k < n; k++) {
    out[k] = i;
    i = rng.uniform() < jump ? rng.int(n) : i + 1 === n ? 0 : i + 1;
  }
  return out;
}

export interface MonteCarlo {
  paths: number;
  sharpe: { low: number; middle: number; high: number; belowZero: number };
  maxDrawdown: { typical: number; bad: number };
  loss: number;
  /** Equity percentiles along the path, for a fan chart. */
  fan: { step: number; p5: number[]; p25: number[]; p50: number[]; p75: number[]; p95: number[] };
}

/** Replay the strategy's own returns in a different order, many times. */
export function monteCarlo(
  returns: ArrayLike<number>,
  options: { paths?: number; block?: number; seed?: number; points?: number } = {},
): MonteCarlo {
  const { paths = 1000, block = 21, seed = 1, points = 60 } = options;
  const n = returns.length;
  const rng = new Random(seed);
  const index = new Int32Array(n);
  const sample = new Float64Array(n);
  const step = Math.max(1, Math.floor(n / points));
  const marks = Math.floor(n / step);
  const levels = Array.from({ length: marks + 1 }, () => new Float64Array(paths).fill(1));
  const ratios = new Float64Array(paths);
  const falls = new Float64Array(paths);
  let losing = 0;
  for (let p = 0; p < paths; p++) {
    bootstrapIndex(n, block, rng, index);
    let equity = 1;
    for (let i = 0; i < n; i++) {
      sample[i] = returns[index[i]!]!;
      equity *= 1 + sample[i]!;
      if ((i + 1) % step === 0 && (i + 1) / step <= marks) levels[(i + 1) / step]![p] = equity;
    }
    ratios[p] = sharpe(sample);
    let deepest = 0;
    for (const v of drawdowns(sample)) if (v < deepest) deepest = v;
    falls[p] = deepest;
    if (equity < 1) losing++;
  }
  ratios.sort();
  falls.sort();
  for (const l of levels) l.sort();
  const band = (q: number) => levels.map((l) => sortedQuantile(l, q));
  return {
    paths,
    sharpe: {
      low: sortedQuantile(ratios, 0.025),
      middle: sortedQuantile(ratios, 0.5),
      high: sortedQuantile(ratios, 0.975),
      belowZero: ratios.filter((r) => r <= 0).length / paths,
    },
    maxDrawdown: { typical: sortedQuantile(falls, 0.5), bad: sortedQuantile(falls, 0.05) },
    loss: losing / paths,
    fan: {
      step,
      p5: band(0.05),
      p25: band(0.25),
      p50: band(0.5),
      p75: band(0.75),
      p95: band(0.95),
    },
  };
}
