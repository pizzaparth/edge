/** Linear models: ordinary least squares, penalised regression, and Bayesian regression. */
import {
  cholesky,
  dot,
  fromColumns,
  inverseSpd,
  leastSquares,
  type Matrix,
  matrix,
  matVec,
} from './linalg.ts';
import { Random } from './random.ts';
import { fSf, logGamma, studentInv, studentP } from './special.ts';
import { mean, std } from './stats.ts';

export interface OlsResult {
  names: string[];
  beta: number[];
  se: number[];
  t: number[];
  p: number[];
  r2: number;
  adjustedR2: number;
  f: number;
  fP: number;
  sigma2: number;
  n: number;
  df: number;
  residuals: Float64Array;
  fitted: Float64Array;
  aic: number;
  bic: number;
}

export interface OlsOptions {
  names?: string[];
  intercept?: boolean;
  /** Lags for Newey-West standard errors. 0 gives White errors. Leave out for classical errors. */
  hac?: number;
}

/** Rows with a missing value are dropped by the caller; see `completeRows`. */
export function ols(
  y: ArrayLike<number>,
  columns: ArrayLike<number>[],
  options: OlsOptions = {},
): OlsResult {
  const n = y.length;
  const intercept = options.intercept ?? true;
  const design = intercept ? [new Float64Array(n).fill(1), ...columns] : columns;
  const names = [
    ...(intercept ? ['intercept'] : []),
    ...(options.names ?? columns.map((_, i) => `x${i + 1}`)),
  ];
  const x = fromColumns(design);
  const k = x.cols;
  const { beta, xtxInverse } = leastSquares(x, y);
  const fitted = matVec(x, beta);
  const residuals = fitted.map((f, i) => y[i]! - f);
  const rss = dot(residuals, residuals);
  const centre = intercept ? mean(y) : 0;
  let tss = 0;
  for (let i = 0; i < n; i++) tss += (y[i]! - centre) ** 2;
  const df = n - k;
  const sigma2 = rss / df;
  const cov =
    options.hac === undefined
      ? scale(xtxInverse, sigma2)
      : neweyWest(x, residuals, xtxInverse, options.hac);
  const se = Array.from({ length: k }, (_, i) => Math.sqrt(cov.data[i * k + i]!));
  const t = se.map((s, i) => beta[i]! / s);
  const r2 = 1 - rss / tss;
  const slopes = k - (intercept ? 1 : 0);
  const f = slopes ? (tss - rss) / slopes / sigma2 : Number.NaN;
  const logLik = (-n / 2) * (Math.log(2 * Math.PI) + Math.log(rss / n) + 1);
  return {
    names,
    beta: Array.from(beta),
    se,
    t,
    p: t.map((v) => studentP(v, df)),
    r2,
    adjustedR2: 1 - ((1 - r2) * (n - (intercept ? 1 : 0))) / df,
    f,
    fP: slopes ? fSf(f, slopes, df) : Number.NaN,
    sigma2,
    n,
    df,
    residuals,
    fitted,
    aic: 2 * k - 2 * logLik,
    bic: k * Math.log(n) - 2 * logLik,
  };
}

function scale(m: Matrix, s: number): Matrix {
  return { ...m, data: m.data.map((v) => v * s) };
}

/** Covariance that stays valid when errors are autocorrelated and uneven (Bartlett weights). */
function neweyWest(x: Matrix, e: Float64Array, bread: Matrix, lags: number): Matrix {
  const { rows: n, cols: k } = x;
  const meat = matrix(k, k);
  for (let l = 0; l <= lags; l++) {
    const w = 1 - l / (lags + 1);
    for (let t = l; t < n; t++) {
      const ee = w * e[t]! * e[t - l]!;
      for (let i = 0; i < k; i++) {
        for (let j = 0; j < k; j++) {
          const v = ee * x.data[t * k + i]! * x.data[(t - l) * k + j]!;
          meat.data[i * k + j]! += v;
          if (l) meat.data[j * k + i]! += v;
        }
      }
    }
  }
  const out = matrix(k, k);
  for (let i = 0; i < k; i++) {
    for (let j = 0; j < k; j++) {
      let s = 0;
      for (let a = 0; a < k; a++) {
        for (let b = 0; b < k; b++) {
          s += bread.data[i * k + a]! * meat.data[a * k + b]! * bread.data[b * k + j]!;
        }
      }
      out.data[i * k + j] = s;
    }
  }
  return out;
}

/** Newey and West's rule of thumb for the number of lags. */
export const defaultLags = (n: number) => Math.floor(4 * (n / 100) ** (2 / 9));

/** Keep only the positions where every series has a value. */
export function completeRows(...series: ArrayLike<number>[]): Float64Array[] {
  const keep: number[] = [];
  for (let i = 0; i < series[0]!.length; i++) {
    if (series.every((s) => Number.isFinite(s[i]!))) keep.push(i);
  }
  return series.map((s) => Float64Array.from(keep, (i) => s[i]!));
}

export interface PenalisedResult {
  intercept: number;
  beta: number[];
  iterations: number;
}

/**
 * Elastic net by coordinate descent. Minimises
 * ||y - Xb||^2 / (2n) + lambda * (l1 * |b|_1 + (1 - l1) / 2 * |b|_2^2).
 * `l1` of 1 is the lasso and 0 is ridge. Columns are used as given, so standardise first.
 */
export function elasticNet(
  y: ArrayLike<number>,
  columns: ArrayLike<number>[],
  lambda: number,
  l1 = 0.5,
): PenalisedResult {
  const n = y.length;
  const k = columns.length;
  const my = mean(y);
  const mx = columns.map((c) => mean(c));
  const x = columns.map((c, j) => Float64Array.from(c, (v) => v - mx[j]!));
  const norm = x.map((c) => dot(c, c) / n);
  const r = Float64Array.from(y, (v) => v - my);
  const beta = new Array<number>(k).fill(0);
  let iterations = 0;
  for (; iterations < 10000; iterations++) {
    let change = 0;
    for (let j = 0; j < k; j++) {
      if (norm[j] === 0) continue;
      const old = beta[j]!;
      const rho = dot(x[j]!, r) / n + norm[j]! * old;
      const shrunk = Math.sign(rho) * Math.max(0, Math.abs(rho) - lambda * l1);
      const next = shrunk / (norm[j]! + lambda * (1 - l1));
      if (next !== old) {
        for (let i = 0; i < n; i++) r[i]! -= (next - old) * x[j]![i]!;
        beta[j] = next;
        change = Math.max(change, Math.abs(next - old) * Math.sqrt(norm[j]!));
      }
    }
    if (change < 1e-12 * (std(y) || 1)) break;
  }
  return { intercept: my - beta.reduce((s, b, j) => s + b * mx[j]!, 0), beta, iterations };
}

export const lasso = (y: ArrayLike<number>, x: ArrayLike<number>[], lambda: number) =>
  elasticNet(y, x, lambda, 1);

/** Ridge regression, minimising ||y - Xb||^2 + alpha * |b|^2 with a free intercept. */
export function ridge(
  y: ArrayLike<number>,
  columns: ArrayLike<number>[],
  alpha: number,
): PenalisedResult {
  const my = mean(y);
  const mx = columns.map((c) => mean(c));
  const k = columns.length;
  const x = columns.map((c, j) => Float64Array.from(c, (v) => v - mx[j]!));
  const a = matrix(k, k);
  for (let i = 0; i < k; i++) {
    for (let j = 0; j < k; j++) a.data[i * k + j] = dot(x[i]!, x[j]!) + (i === j ? alpha : 0);
  }
  const centred = Float64Array.from(y, (v) => v - my);
  const beta = Array.from(
    matVec(
      inverseSpd(a),
      x.map((c) => dot(c, centred)),
    ),
  );
  return { intercept: my - beta.reduce((s, b, j) => s + b * mx[j]!, 0), beta, iterations: 1 };
}

/** Choose the lasso penalty by validation blocks kept in time order. */
export function lassoPath(
  y: ArrayLike<number>,
  columns: ArrayLike<number>[],
  steps = 30,
): { lambda: number; beta: number[]; error: number }[] {
  const n = y.length;
  const cut = Math.floor(n * 0.7);
  const head = (c: ArrayLike<number>) => Float64Array.from(c).subarray(0, cut);
  const tail = (c: ArrayLike<number>) => Float64Array.from(c).subarray(cut);
  const yh = head(y);
  const yt = tail(y);
  const xh = columns.map(head);
  const xt = columns.map(tail);
  const m = mean(yh);
  const top = Math.max(
    ...xh.map((c) => {
      const mc = mean(c);
      let s = 0;
      for (let i = 0; i < cut; i++) s += (c[i]! - mc) * (yh[i]! - m);
      return Math.abs(s) / cut;
    }),
  );
  return Array.from({ length: steps }, (_, i) => {
    const lambda = top * 10 ** ((-3 * i) / (steps - 1));
    const fit = lasso(yh, xh, lambda);
    let error = 0;
    for (let t = 0; t < yt.length; t++) {
      const guess = fit.intercept + fit.beta.reduce((s, b, j) => s + b * xt[j]![t]!, 0);
      error += (yt[t]! - guess) ** 2 / yt.length;
    }
    return { lambda, beta: fit.beta, error };
  });
}

export interface BayesianRegression {
  mean: number[];
  sd: number[];
  interval: [number, number][];
  /** Posterior probability that each coefficient is above zero. */
  positive: number[];
  logEvidence: number;
  noise: number;
}

/**
 * Bayesian linear regression with the conjugate normal inverse-gamma prior.
 * Coefficients have prior mean 0 and prior variance sigma^2 * priorScale^2.
 */
export function bayesianRegression(
  y: ArrayLike<number>,
  columns: ArrayLike<number>[],
  options: { priorScale?: number; a0?: number; b0?: number; level?: number } = {},
): BayesianRegression {
  const { priorScale = 10, a0 = 1e-3, b0 = 1e-3, level = 0.95 } = options;
  const n = y.length;
  const x = fromColumns([new Float64Array(n).fill(1), ...columns]);
  const k = x.cols;
  const precision = matrix(k, k);
  const xty = new Float64Array(k);
  for (let t = 0; t < n; t++) {
    for (let i = 0; i < k; i++) {
      const v = x.data[t * k + i]!;
      xty[i]! += v * y[t]!;
      for (let j = 0; j < k; j++) precision.data[i * k + j]! += v * x.data[t * k + j]!;
    }
  }
  for (let i = 0; i < k; i++) precision.data[i * k + i]! += 1 / priorScale ** 2;
  const v = inverseSpd(precision);
  const m = matVec(v, xty);
  const an = a0 + n / 2;
  const bn = b0 + 0.5 * (dot(y, y) - dot(m, xty));
  const df = 2 * an;
  const sd = Array.from(m, (_, i) => Math.sqrt((bn / an) * v.data[i * k + i]!));
  const half = studentInv(1 - (1 - level) / 2, df);
  const factor = cholesky(precision).data;
  let logDet = 0;
  for (let i = 0; i < k; i++) logDet += 2 * Math.log(factor[i * k + i]!);
  return {
    mean: Array.from(m),
    sd,
    interval: sd.map((s, i) => [m[i]! - half * s, m[i]! + half * s]),
    positive: sd
      .map((s, i) => 1 - studentP(m[i]! / s, df) / 2)
      .map((p, i) => (m[i]! > 0 ? p : 1 - p)),
    logEvidence:
      -0.5 * n * Math.log(2 * Math.PI) -
      0.5 * logDet -
      k * Math.log(priorScale) +
      a0 * Math.log(b0) -
      an * Math.log(bn) +
      logGamma(an) -
      logGamma(a0),
    noise: Math.sqrt(bn / (an - 1)),
  };
}

/** Random-walk Metropolis sampler with a step size tuned during burn-in. */
export function metropolis(
  logDensity: (x: number[]) => number,
  start: number[],
  options: { samples?: number; burn?: number; step?: number[]; seed?: number } = {},
): { draws: number[][]; acceptance: number } {
  const { samples = 4000, burn = 2000, seed = 1 } = options;
  const step = (options.step ?? start.map((v) => 0.1 * (Math.abs(v) || 1))).slice();
  const rng = new Random(seed);
  let x = start.slice();
  let lp = logDensity(x);
  const draws: number[][] = [];
  let accepted = 0;
  let recent = 0;
  for (let i = 0; i < burn + samples; i++) {
    const proposal = x.map((v, j) => v + step[j]! * rng.normal());
    const next = logDensity(proposal);
    if (Math.log(1 - rng.uniform()) < next - lp) {
      x = proposal;
      lp = next;
      recent++;
      if (i >= burn) accepted++;
    }
    if (i < burn && i % 100 === 99) {
      const f = recent / 100 > 0.3 ? 1.2 : 1 / 1.2;
      for (let j = 0; j < step.length; j++) step[j]! *= f;
      recent = 0;
    }
    if (i >= burn) draws.push(x);
  }
  return { draws, acceptance: accepted / samples };
}
