/** Time series models. Inputs must have no missing values unless noted. */
import { matrix, solveSpd } from './linalg.ts';
import { minimize } from './optimize.ts';
import { ols } from './regression.ts';
import { chi2Sf, normalPdf } from './special.ts';
import { mean, std, variance } from './stats.ts';

export function autocorrelation(x: ArrayLike<number>, lags: number): number[] {
  const m = mean(x);
  let c0 = 0;
  for (let i = 0; i < x.length; i++) c0 += (x[i]! - m) ** 2;
  return Array.from({ length: lags + 1 }, (_, l) => {
    let c = 0;
    for (let i = l; i < x.length; i++) c += (x[i]! - m) * (x[i - l]! - m);
    return c / c0;
  });
}

/** Partial autocorrelation by the Durbin-Levinson recursion. */
export function partialAutocorrelation(x: ArrayLike<number>, lags: number): number[] {
  const r = autocorrelation(x, lags);
  const out = [1];
  let phi: number[] = [];
  let v = 1;
  for (let k = 1; k <= lags; k++) {
    const a = (r[k]! - phi.reduce((s, p, j) => s + p * r[k - 1 - j]!, 0)) / v;
    phi = [...phi.map((p, j) => p - a * phi[k - 2 - j]!), a];
    v *= 1 - a * a;
    out.push(a);
  }
  return out;
}

/** Ljung-Box test. A small p-value means the series is autocorrelated. */
export function ljungBox(x: ArrayLike<number>, lags = 10): { statistic: number; p: number } {
  const n = x.length;
  const r = autocorrelation(x, lags);
  let q = 0;
  for (let l = 1; l <= lags; l++) q += r[l]! ** 2 / (n - l);
  q *= n * (n + 2);
  return { statistic: q, p: chi2Sf(q, lags) };
}

export interface ArFit {
  order: number;
  intercept: number;
  phi: number[];
  sigma2: number;
  bic: number;
}

/** Autoregression by least squares. */
export function fitAr(x: ArrayLike<number>, order: number): ArFit {
  const n = x.length;
  const y = Float64Array.from({ length: n - order }, (_, i) => x[i + order]!);
  const lags = Array.from({ length: order }, (_, l) =>
    Float64Array.from({ length: n - order }, (_, i) => x[i + order - l - 1]!),
  );
  const fit = ols(y, lags);
  return {
    order,
    intercept: fit.beta[0]!,
    phi: fit.beta.slice(1),
    sigma2: fit.sigma2,
    bic: fit.bic,
  };
}

export interface GarchFit {
  omega: number;
  alpha: number;
  beta: number;
  persistence: number;
  longRunVolatility: number;
  logLikelihood: number;
  variance: Float64Array;
}

/** GARCH(1,1) with normal errors, by maximum likelihood. */
export function fitGarch(returns: ArrayLike<number>): GarchFit {
  const m = mean(returns);
  const v0 = variance(returns, 0);
  const e2 = Float64Array.from(returns, (r) => (r - m) ** 2 / v0);
  const n = e2.length;
  const logistic = (z: number) => 1 / (1 + Math.exp(-z));
  const unpack = (p: number[]) => {
    const persistence = logistic(p[0]!) * 0.99999;
    const alpha = persistence * logistic(p[1]!);
    return { omega: Math.exp(p[2]!), alpha, beta: persistence - alpha };
  };
  const loss = (p: number[]) => {
    const { omega, alpha, beta } = unpack(p);
    let h = 1;
    let s = 0;
    for (let i = 0; i < n; i++) {
      if (i) h = omega + alpha * e2[i - 1]! + beta * h;
      s += Math.log(h) + e2[i]! / h;
    }
    return s / n;
  };
  const best = [
    [3.5, -2.5, -3.5],
    [2, -1.5, -2],
  ]
    .map((start) => minimize(loss, start, { step: [0.5, 0.5, 0.5], tolerance: 1e-13 }))
    .sort((a, b) => a.value - b.value)[0]!;
  const { omega, alpha, beta } = unpack(best.x);
  const h = new Float64Array(n);
  h[0] = v0;
  for (let i = 1; i < n; i++) h[i] = v0 * (omega + alpha * e2[i - 1]!) + beta * h[i - 1]!;
  return {
    omega: omega * v0,
    alpha,
    beta,
    persistence: alpha + beta,
    longRunVolatility: Math.sqrt((omega * v0) / (1 - alpha - beta)),
    logLikelihood: -0.5 * n * (Math.log(2 * Math.PI) + Math.log(v0) + best.value),
    variance: h,
  };
}

/**
 * Kalman filter for a hedge ratio that drifts: y = a_t + b_t * x + noise.
 * Returns filtered values, which use only data up to each day.
 */
export function kalmanHedge(
  y: ArrayLike<number>,
  x: ArrayLike<number>,
  options: { drift?: number; noise?: number } = {},
) {
  const q = options.drift ?? 1e-5;
  const r = options.noise ?? (variance(y) * 0.01 || 1e-6);
  const n = y.length;
  const intercept = new Float64Array(n);
  const slope = new Float64Array(n);
  const innovation = new Float64Array(n);
  const innovationSd = new Float64Array(n);
  let a = 0;
  let b = 0;
  let p00 = 1e3;
  let p01 = 0;
  let p11 = 1e3;
  for (let t = 0; t < n; t++) {
    p00 += q;
    p11 += q;
    const xt = x[t]!;
    const e = y[t]! - a - b * xt;
    const c0 = p00 + p01 * xt;
    const c1 = p01 + p11 * xt;
    const s = c0 + c1 * xt + r;
    const k0 = c0 / s;
    const k1 = c1 / s;
    a += k0 * e;
    b += k1 * e;
    p00 -= k0 * c0;
    p01 -= k0 * c1;
    p11 -= k1 * c1;
    intercept[t] = a;
    slope[t] = b;
    innovation[t] = e;
    innovationSd[t] = Math.sqrt(s);
  }
  return { intercept, slope, innovation, innovationSd };
}

/** Hurst exponent from how the spread of changes grows with the horizon. 0.5 is a random walk. */
export function hurst(x: ArrayLike<number>, maxLag = 100): number {
  const lags: number[] = [];
  for (let l = 2; l <= Math.min(maxLag, x.length / 4); l = Math.ceil(l * 1.4)) lags.push(l);
  const spread = lags.map((l) => {
    const d = Float64Array.from({ length: x.length - l }, (_, i) => x[i + l]! - x[i]!);
    return Math.log(std(d));
  });
  return ols(spread, [lags.map((l) => Math.log(l))]).beta[1]!;
}

export interface RegimeFit {
  means: number[];
  volatilities: number[];
  stay: number[];
  /** Probability of the high-volatility state, given all data. For description only. */
  smoothed: Float64Array;
  /** Probability of the high-volatility state, given data up to each day. */
  filtered: Float64Array;
}

/** Two-state Gaussian hidden Markov model fitted by EM. State 1 is the volatile one. */
export function fitRegimes(x: ArrayLike<number>, iterations = 60): RegimeFit {
  const n = x.length;
  const s = std(x);
  const mu = [mean(x), mean(x)];
  const sd = [0.6 * s, 1.8 * s];
  const stay = [0.97, 0.9];
  let start = [0.8, 0.2];
  const alpha = [new Float64Array(n), new Float64Array(n)];
  const beta = [new Float64Array(n), new Float64Array(n)];
  const scale = new Float64Array(n);
  const filtered = new Float64Array(n);
  const smoothed = new Float64Array(n);
  for (let it = 0; it < iterations; it++) {
    const density = (k: number, t: number) =>
      normalPdf((x[t]! - mu[k]!) / sd[k]!) / sd[k]! + 1e-300;
    const move = (i: number, j: number) => (i === j ? stay[i]! : 1 - stay[i]!);
    for (let t = 0; t < n; t++) {
      for (let k = 0; k < 2; k++) {
        const prior = t
          ? alpha[0]![t - 1]! * move(0, k) + alpha[1]![t - 1]! * move(1, k)
          : start[k]!;
        alpha[k]![t] = prior * density(k, t);
      }
      scale[t] = alpha[0]![t]! + alpha[1]![t]!;
      alpha[0]![t]! /= scale[t]!;
      alpha[1]![t]! /= scale[t]!;
      filtered[t] = alpha[1]![t]!;
    }
    beta[0]![n - 1] = 1;
    beta[1]![n - 1] = 1;
    for (let t = n - 2; t >= 0; t--) {
      for (let k = 0; k < 2; k++) {
        beta[k]![t] =
          (move(k, 0) * density(0, t + 1) * beta[0]![t + 1]! +
            move(k, 1) * density(1, t + 1) * beta[1]![t + 1]!) /
          scale[t + 1]!;
      }
    }
    const weight = [0, 0];
    const sum = [0, 0];
    const same = [0, 0];
    const from = [0, 0];
    for (let t = 0; t < n; t++) {
      for (let k = 0; k < 2; k++) {
        const g = alpha[k]![t]! * beta[k]![t]!;
        weight[k]! += g;
        sum[k]! += g * x[t]!;
        if (k) smoothed[t] = g;
        if (t < n - 1) {
          from[k]! += g;
          same[k]! +=
            (alpha[k]![t]! * stay[k]! * density(k, t + 1) * beta[k]![t + 1]!) / scale[t + 1]!;
        }
      }
    }
    const next = [sum[0]! / weight[0]!, sum[1]! / weight[1]!];
    const spread = [0, 0];
    for (let t = 0; t < n; t++) {
      spread[0]! += (1 - smoothed[t]!) * (x[t]! - next[0]!) ** 2;
      spread[1]! += smoothed[t]! * (x[t]! - next[1]!) ** 2;
    }
    start = [1 - smoothed[0]!, smoothed[0]!];
    for (let k = 0; k < 2; k++) {
      mu[k] = next[k]!;
      sd[k] = Math.max(Math.sqrt(spread[k]! / weight[k]!), 1e-3 * s);
      stay[k] = Math.min(same[k]! / from[k]!, 0.9999);
    }
  }
  if (sd[0]! > sd[1]!) {
    mu.reverse();
    sd.reverse();
    stay.reverse();
    for (let t = 0; t < n; t++) {
      smoothed[t] = 1 - smoothed[t]!;
      filtered[t] = 1 - filtered[t]!;
    }
  }
  return { means: mu, volatilities: sd, stay, smoothed, filtered };
}

/** Best linear prediction weights from a covariance matrix. Used by the AR forecaster. */
export function yuleWalker(x: ArrayLike<number>, order: number): number[] {
  const r = autocorrelation(x, order);
  const a = matrix(order, order);
  for (let i = 0; i < order; i++) {
    for (let j = 0; j < order; j++) a.data[i * order + j] = r[Math.abs(i - j)]!;
  }
  return Array.from(solveSpd(a, r.slice(1)));
}
