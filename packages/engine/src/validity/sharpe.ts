/** How sure can we be about a Sharpe ratio? Ratios here are per day unless noted. */
import { normalCdf, normalInv } from '../math/special.ts';
import { moments } from '../math/stats.ts';

const EULER = 0.5772156649015329;

export interface Track {
  /** Observed ratio per day. */
  ratio: number;
  n: number;
  skew: number;
  kurtosis: number;
}

function track(returns: ArrayLike<number>): Track {
  const m = moments(returns);
  return { ratio: m.std > 1e-12 ? m.mean / m.std : 0, n: m.n, skew: m.skew, kurtosis: m.kurtosis };
}

/** Variance of the estimated ratio, times the number of days. Skew and fat tails raise it. */
const spread = (t: Track) =>
  Math.max(1e-12, 1 - t.skew * t.ratio + ((t.kurtosis - 1) / 4) * t.ratio ** 2);

/** Chance that the true ratio is above a benchmark (Bailey and Lopez de Prado). */
export const confidenceAbove = (t: Track, benchmark: number) =>
  normalCdf(((t.ratio - benchmark) * Math.sqrt(t.n - 1)) / Math.sqrt(spread(t)));

/** Probabilistic Sharpe ratio of a return series. */
export function probabilisticSharpe(returns: ArrayLike<number>, benchmark = 0): number {
  const t = track(returns);
  return t.ratio === 0 ? 0 : confidenceAbove(t, benchmark);
}

/** The best Sharpe ratio to expect from `trials` strategies that have no skill at all. */
export function expectedMaximum(trials: number, variance: number): number {
  if (trials <= 1) return 0;
  return (
    Math.sqrt(variance) *
    ((1 - EULER) * normalInv(1 - 1 / trials) + EULER * normalInv(1 - 1 / (trials * Math.E)))
  );
}

export interface Deflated {
  /** Chance that the strategy beats the luckiest of the attempts. */
  probability: number;
  /** Yearly Sharpe ratio that luck alone would be expected to reach. */
  hurdle: number;
  /** Yearly Sharpe ratio observed. */
  observed: number;
}

/**
 * Deflated Sharpe ratio. The attempts are assumed to have no skill, so their ratios vary by
 * 1 / n around zero.
 */
export function deflatedSharpe(returns: ArrayLike<number>, trials: number): Deflated {
  const t = track(returns);
  const benchmark = expectedMaximum(trials, 1 / t.n);
  return {
    probability: t.ratio === 0 ? 0 : confidenceAbove(t, benchmark),
    hurdle: benchmark * Math.sqrt(252),
    observed: t.ratio * Math.sqrt(252),
  };
}

/** Days of data needed before a ratio this high is convincing. */
export function minimumTrackRecord(returns: ArrayLike<number>, confidence = 0.95, benchmark = 0) {
  const t = track(returns);
  if (!(t.ratio > benchmark)) return Number.POSITIVE_INFINITY;
  return 1 + spread(t) * (normalInv(confidence) / (t.ratio - benchmark)) ** 2;
}

/**
 * Number of independent attempts behind a set of related ones. A hundred copies of one strategy
 * are one attempt. Uses the average correlation between a sample of pairs.
 */
export function effectiveTrials(series: ArrayLike<number>[], total = series.length): number {
  const k = series.length;
  if (k < 2) return total;
  let sum = 0;
  let count = 0;
  const step = Math.max(1, Math.floor((k * (k - 1)) / 2 / 3000));
  let c = 0;
  const z = series.map((s) => {
    const m = moments(s);
    return Float64Array.from(s, (v) => (m.std > 1e-12 ? (v - m.mean) / m.std : 0));
  });
  for (let i = 0; i < k; i++) {
    for (let j = i + 1; j < k; j++) {
      if (c++ % step) continue;
      let r = 0;
      for (let t = 0; t < z[i]!.length; t++) r += z[i]![t]! * z[j]![t]!;
      sum += r / (z[i]!.length - 1);
      count++;
    }
  }
  const average = Math.max(0, sum / count);
  return Math.max(1, average + (1 - average) * total);
}
