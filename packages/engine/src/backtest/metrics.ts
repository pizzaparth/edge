/** Performance statistics from daily returns. */
import { yearOf } from '../data/panel.ts';
import { moments, quantile } from '../math/stats.ts';
import { historicalRisk } from '../math/tails.ts';

/** Trading days in a year. Fixed, so that results from different datasets compare. */
export const YEAR = 252;

export interface Metrics {
  days: number;
  years: number;
  total: number;
  /** Compound yearly growth. */
  growth: number;
  volatility: number;
  sharpe: number;
  sortino: number;
  maxDrawdown: number;
  /** Longest time below a previous peak, in days. */
  underwater: number;
  calmar: number;
  skew: number;
  kurtosis: number;
  hitRate: number;
  best: number;
  worst: number;
  var95: number;
  es95: number;
  /** t statistic of the mean daily return. */
  t: number;
}

export function sharpe(returns: ArrayLike<number>): number {
  const n = returns.length;
  let sum = 0;
  let square = 0;
  for (let i = 0; i < n; i++) {
    sum += returns[i]!;
    square += returns[i]! ** 2;
  }
  const m = sum / n;
  const v = (square - n * m * m) / (n - 1);
  return v > 1e-20 ? (m / Math.sqrt(v)) * Math.sqrt(YEAR) : 0;
}

export function drawdowns(returns: ArrayLike<number>): Float64Array {
  const out = new Float64Array(returns.length);
  let equity = 1;
  let peak = 1;
  for (let i = 0; i < out.length; i++) {
    equity *= 1 + returns[i]!;
    if (equity > peak) peak = equity;
    out[i] = equity / peak - 1;
  }
  return out;
}

export function cumulative(returns: ArrayLike<number>): Float64Array {
  const out = new Float64Array(returns.length);
  let equity = 1;
  for (let i = 0; i < out.length; i++) out[i] = equity *= 1 + returns[i]!;
  return out;
}

export function measure(returns: ArrayLike<number>): Metrics {
  const n = returns.length;
  const m = moments(returns);
  const dd = drawdowns(returns);
  let total = 1;
  let up = 0;
  let active = 0;
  let down = 0;
  let deepest = 0;
  let run = 0;
  let longest = 0;
  let best = 0;
  let worst = 0;
  for (let i = 0; i < n; i++) {
    const r = returns[i]!;
    total *= 1 + r;
    if (r !== 0) active++;
    if (r > 0) up++;
    if (r < 0) down += r * r;
    if (r > best) best = r;
    if (r < worst) worst = r;
    if (dd[i]! < deepest) deepest = dd[i]!;
    run = dd[i]! < 0 ? run + 1 : 0;
    if (run > longest) longest = run;
  }
  const years = n / YEAR;
  const growth = total > 0 ? total ** (1 / years) - 1 : -1;
  const risk = historicalRisk(returns, 0.95);
  const flat = !(m.std > 1e-10);
  return {
    days: n,
    years,
    total: total - 1,
    growth,
    volatility: m.std * Math.sqrt(YEAR),
    sharpe: sharpe(returns),
    sortino: down > 0 ? (m.mean * YEAR) / (Math.sqrt(down / n) * Math.sqrt(YEAR)) : 0,
    maxDrawdown: deepest,
    underwater: longest,
    calmar: deepest < 0 ? growth / -deepest : 0,
    skew: m.skew,
    kurtosis: m.kurtosis,
    hitRate: active ? up / active : 0,
    best,
    worst,
    var95: risk.var,
    es95: risk.es,
    t: flat ? 0 : (m.mean / m.std) * Math.sqrt(n),
  };
}

export function rollingSharpe(returns: ArrayLike<number>, window = YEAR): Float64Array {
  const out = new Float64Array(returns.length).fill(Number.NaN);
  const r = Float64Array.from(returns);
  let sum = 0;
  let square = 0;
  for (let i = 0; i < r.length; i++) {
    sum += r[i]!;
    square += r[i]! ** 2;
    if (i >= window) {
      sum -= r[i - window]!;
      square -= r[i - window]! ** 2;
    }
    if (i < window - 1) continue;
    const m = sum / window;
    const v = square / window - m * m;
    out[i] = v > 1e-16 ? (m / Math.sqrt(v)) * Math.sqrt(YEAR) : 0;
  }
  return out;
}

export function yearlyReturns(
  returns: ArrayLike<number>,
  days: ArrayLike<number>,
): { year: number; value: number }[] {
  const out: { year: number; value: number }[] = [];
  for (let i = 0; i < returns.length; i++) {
    const year = yearOf(days[i]!);
    if (out.at(-1)?.year !== year) out.push({ year, value: 0 });
    const row = out.at(-1)!;
    row.value = (1 + row.value) * (1 + returns[i]!) - 1;
  }
  return out;
}

/** Add up daily returns over blocks of days. Smaller data for tests that need many series. */
export function aggregate(returns: ArrayLike<number>, block = 5): Float32Array {
  const out = new Float32Array(Math.floor(returns.length / block));
  for (let i = 0; i < out.length; i++) {
    let s = 0;
    for (let k = 0; k < block; k++) s += returns[i * block + k]!;
    out[i] = s;
  }
  return out;
}

export const typicalValue = (x: ArrayLike<number>) => quantile(x, 0.5);
