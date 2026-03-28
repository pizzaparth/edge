/** Scans for links between variables: pairs, lead and lag, features, and factor premiums. */
import { type Metrics, measure, sharpe } from '../backtest/metrics.ts';
import { simulate } from '../backtest/simulate.ts';
import type { Targets } from '../backtest/targets.ts';
import { assetReturns, type Panel, selectAssets, series } from '../data/panel.ts';
import { DEFAULT_PORTFOLIO } from '../lang/ast.ts';
import { compileOrThrow, evaluate } from '../lang/program.ts';
import { informationTest } from '../math/information.ts';
import { type Pca, pca } from '../math/pca.ts';
import { fitOrnsteinUhlenbeck } from '../math/process.ts';
import { completeRows, ols } from '../math/regression.ts';
import { studentP } from '../math/special.ts';
import { engleGranger } from '../math/stationarity.ts';
import { correlation, mean, spearman, std } from '../math/stats.ts';
import { adjustP } from '../validity/overfit.ts';
import { type Formula, type SymbolicOptions, symbolicRegression } from './symbolic.ts';

export interface PairResult {
  a: string;
  b: string;
  hedge: number;
  p: number;
  /** p-value after allowing for the number of pairs tested. */
  adjusted: number;
  /** Days for half of a gap to close. */
  halfLife: number;
  correlation: number;
}

/** Test every pair within an asset class for a stable long-run relationship. */
export function scanPairs(panel: Panel, to = panel.days.length): PairResult[] {
  const logs = panel.assets.map((_, a) => series(panel, a).subarray(0, to).map(Math.log));
  const returns = assetReturns(panel).map((r) => r.subarray(0, to));
  const out: Omit<PairResult, 'adjusted'>[] = [];
  for (let i = 0; i < logs.length; i++) {
    for (let j = i + 1; j < logs.length; j++) {
      if (panel.assets[i]!.class !== panel.assets[j]!.class) continue;
      const [y, x] = completeRows(logs[i]!, logs[j]!);
      if (y!.length < 500) continue;
      const test = engleGranger(y!, x!, { lags: 5 });
      out.push({
        a: panel.assets[i]!.symbol,
        b: panel.assets[j]!.symbol,
        hedge: test.hedge,
        p: test.p,
        halfLife: fitOrnsteinUhlenbeck(test.residuals).halfLife,
        correlation: correlation(returns[i]!, returns[j]!),
      });
    }
  }
  const adjusted = adjustP(
    out.map((o) => o.p),
    'bh',
  );
  return out.map((o, i) => ({ ...o, adjusted: adjusted[i]! })).sort((x, y) => x.p - y.p);
}

export interface PairTrade {
  returns: Float64Array;
  /** How far the spread is from its recent average, in standard deviations. */
  zscore: Float64Array;
  start: number;
  metrics: Metrics;
}

/** Trade a pair: enter when the spread is stretched, leave when it returns to normal. */
export function tradePair(
  dataset: Panel,
  a: string,
  b: string,
  options: { window?: number; enter?: number; leave?: number; cost?: number } = {},
): PairTrade {
  const { window = 252, enter = 2, leave = 0.5, cost = 0.0002 } = options;
  const panel = selectAssets(dataset, (x) => x.symbol === a || x.symbol === b);
  if (panel.assets.length !== 2) throw new Error(`Cannot find both ${a} and ${b}.`);
  const t = panel.days.length;
  const first = panel.assets[0]!.symbol === a ? 0 : 1;
  const y = series(panel, first).map(Math.log);
  const x = series(panel, 1 - first).map(Math.log);
  const zscore = new Float64Array(t).fill(Number.NaN);
  const targets: Targets = {
    weights: new Float64Array(2 * t),
    rebalance: new Uint8Array(t),
    first: t,
  };
  let side = 0;
  for (let d = window; d < t; d++) {
    // The hedge ratio and the average use only the window that ends today.
    const yw = y.subarray(d - window + 1, d + 1);
    const xw = x.subarray(d - window + 1, d + 1);
    if (yw.some(Number.isNaN) || xw.some(Number.isNaN)) continue;
    const mx = mean(xw);
    const my = mean(yw);
    let xx = 0;
    let xy = 0;
    for (let i = 0; i < window; i++) {
      xx += (xw[i]! - mx) ** 2;
      xy += (xw[i]! - mx) * (yw[i]! - my);
    }
    const hedge = Math.max(0, xy / xx);
    const spread = yw.map((v, i) => v - hedge * xw[i]!);
    const z = (spread[window - 1]! - mean(spread)) / std(spread);
    zscore[d] = z;
    const before = side;
    if (side === 0 && Math.abs(z) > enter) side = -Math.sign(z);
    else if (side !== 0 && side * z > -leave) side = 0;
    if (side === before) continue;
    targets.rebalance[d] = 1;
    targets.first = Math.min(targets.first, d);
    const gross = 1 + hedge;
    targets.weights[first * t + d] = side / gross;
    targets.weights[(1 - first) * t + d] = (-side * hedge) / gross;
  }
  const run = simulate(targets, panel, { ...DEFAULT_PORTFOLIO, cost });
  const live = run.returns.subarray(Math.min(window, t));
  return { returns: run.returns, zscore, start: window, metrics: measure(live) };
}

export interface LeadLag {
  leader: string;
  follower: string;
  /** Correlation between the leader today and the follower tomorrow. */
  correlation: number;
  p: number;
  adjusted: number;
}

export function leadLag(panel: Panel, to = panel.days.length): LeadLag[] {
  const r = assetReturns(panel).map((x) => x.subarray(0, to));
  const out: Omit<LeadLag, 'adjusted'>[] = [];
  r.forEach((x, i) => {
    r.forEach((y, j) => {
      if (i === j) return;
      const [a, b] = completeRows(x.subarray(0, to - 1), y.subarray(1));
      if (a!.length < 250) return;
      const c = correlation(a!, b!);
      if (c !== c) return;
      const n = a!.length;
      out.push({
        leader: panel.assets[i]!.symbol,
        follower: panel.assets[j]!.symbol,
        correlation: c,
        p: studentP(c * Math.sqrt((n - 2) / (1 - c * c)), n - 2),
      });
    });
  });
  const adjusted = adjustP(
    out.map((o) => o.p),
    'bh',
  );
  return out.map((o, i) => ({ ...o, adjusted: adjusted[i]! })).sort((a, b) => a.p - b.p);
}

export const FEATURES: { key: string; name: string; signal: string }[] = [
  { key: 'ret5', name: '1-week return', signal: 'returns(close, 5) / std(returns(close), 63)' },
  { key: 'ret21', name: '1-month return', signal: 'returns(close, 21) / std(returns(close), 63)' },
  {
    key: 'ret126',
    name: '6-month return',
    signal: 'returns(close, 126) / std(returns(close), 63)',
  },
  {
    key: 'ret252',
    name: '12-month return',
    signal: 'returns(close, 252) / std(returns(close), 63)',
  },
  { key: 'high', name: 'Distance from 1-year high', signal: 'close / highest(close, 252) - 1' },
  {
    key: 'vol',
    name: 'Volatility against its year',
    signal: 'std(returns(close), 21) / std(returns(close), 252) - 1',
  },
  { key: 'gap', name: 'Gap to the average asset', signal: 'zscore(returns(close, 21))' },
  { key: 'season', name: 'Same month last year', signal: 'returns(lag(close, 231), 21)' },
];

export interface FeatureResult {
  key: string;
  name: string;
  /** Rank correlation with the return of the next month. */
  rank: number;
  /** Mutual information beyond what shifted data gives, in nats. */
  information: number;
  p: number;
  adjusted: number;
  /** A link that a straight line would miss. */
  nonlinear: boolean;
}

function monthlySample(panel: Panel, to: number, horizon: number) {
  const t = panel.days.length;
  const future = evaluate(
    compileOrThrow(`signal returns(close, ${horizon}) / std(returns(close), 63)`),
    panel,
  );
  const signals = FEATURES.map((f) => evaluate(compileOrThrow(`signal ${f.signal}`), panel));
  const rows: { x: number[]; y: number }[] = [];
  // One sample per month, so that targets do not overlap.
  for (let d = 273; d + 1 + horizon < to; d += horizon) {
    for (let a = 0; a < panel.assets.length; a++) {
      const y = future[a * t + d + 1 + horizon]!;
      const x = signals.map((s) => s[a * t + d]!);
      if (Number.isFinite(y) && x.every(Number.isFinite)) rows.push({ x, y });
    }
  }
  return rows;
}

export function scanFeatures(panel: Panel, to = panel.days.length, horizon = 21): FeatureResult[] {
  const rows = monthlySample(panel, to, horizon);
  const y = rows.map((r) => r.y);
  const out = FEATURES.map((f, i) => {
    const x = rows.map((r) => r.x[i]!);
    const info = informationTest(x, y, { bins: 6, shuffles: 200, seed: 7 });
    return { key: f.key, name: f.name, rank: spearman(x, y), information: info.excess, p: info.p };
  });
  const adjusted = adjustP(
    out.map((o) => o.p),
    'bh',
  );
  return out
    .map((o, i) => ({
      ...o,
      adjusted: adjusted[i]!,
      nonlinear: adjusted[i]! < 0.1 && Math.abs(o.rank) * Math.sqrt(rows.length) < 2,
    }))
    .sort((a, b) => a.p - b.p || b.information - a.information);
}

/** Look for a formula that predicts next month's return from the standard features. */
export function discoverFormula(
  panel: Panel,
  to = panel.days.length,
  options: SymbolicOptions = {},
): Formula[] {
  const rows = monthlySample(panel, to, 21);
  const columns = Object.fromEntries(FEATURES.map((f, i) => [f.key, rows.map((r) => r.x[i]!)]));
  return symbolicRegression(
    columns,
    rows.map((r) => r.y),
    { gap: panel.assets.length, ...options },
  );
}

export interface FactorModel {
  components: Pca;
  symbols: string[];
  /** Average monthly reward for each feature, by Fama-MacBeth regression. */
  premiums: { key: string; name: string; premium: number; t: number }[];
}

export function factorModel(panel: Panel, to = panel.days.length): FactorModel {
  const t = panel.days.length;
  const r = assetReturns(panel).map((x) => x.subarray(1, to));
  const horizon = 21;
  const future = evaluate(compileOrThrow(`signal returns(close, ${horizon})`), panel);
  const premiums = FEATURES.map((f) => {
    const x = evaluate(compileOrThrow(`signal zscore(${f.signal})`), panel);
    const slopes: number[] = [];
    for (let d = 273; d + 1 + horizon < to; d += horizon) {
      const xs: number[] = [];
      const ys: number[] = [];
      for (let a = 0; a < panel.assets.length; a++) {
        const u = x[a * t + d]!;
        const v = future[a * t + d + 1 + horizon]!;
        if (Number.isFinite(u) && Number.isFinite(v)) {
          xs.push(u);
          ys.push(v);
        }
      }
      if (xs.length >= 5 && std(xs) > 1e-9) slopes.push(ols(ys, [xs]).beta[1]!);
    }
    const m = mean(slopes);
    return {
      key: f.key,
      name: f.name,
      premium: m,
      t: (m / std(slopes)) * Math.sqrt(slopes.length),
    };
  });
  return { components: pca(r), symbols: panel.assets.map((a) => a.symbol), premiums };
}

/** Sharpe ratio on two halves, to see at a glance whether a pair kept working. */
export const halves = (r: Float64Array): [number, number] => [
  sharpe(r.subarray(0, r.length >> 1)),
  sharpe(r.subarray(r.length >> 1)),
];
