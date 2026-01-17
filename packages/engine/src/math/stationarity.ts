/** Unit root and cointegration tests. */
import { cholesky, eigenSymmetric, type Matrix, matrix, multiply, transpose } from './linalg.ts';
import { ols } from './regression.ts';
import { normalCdf } from './special.ts';
import { mean } from './stats.ts';

/**
 * MacKinnon's response surfaces for p-values (1994) and critical values (2010).
 * The first row is for one series (ADF), the second for a pair (Engle-Granger).
 */
const SURFACE = {
  c: {
    max: [2.74, 0.92],
    min: [-18.83, -18.86],
    star: [-1.61, -2.62],
    small: [
      [2.1659, 1.4412, 0.038269],
      [2.92, 1.5012, 0.039796],
    ],
    large: [
      [1.7339, 0.93202, -0.12745, -0.010368],
      [2.1945, 0.64695, -0.29198, -0.042377],
    ],
    critical: [
      [
        [-3.43035, -6.5393, -16.786, -79.433],
        [-2.86154, -2.8903, -4.234, -40.04],
        [-2.56677, -1.5384, -2.809, 0],
      ],
      [
        [-3.89644, -10.9519, -33.527, 0],
        [-3.33613, -6.1101, -6.823, 0],
        [-3.04445, -4.2412, -2.72, 0],
      ],
    ],
  },
  ct: {
    max: [0.7, 0.63],
    min: [-16.18, -21.15],
    star: [-2.89, -3.19],
    small: [
      [3.2512, 1.6047, 0.049588],
      [3.6646, 1.5419, 0.036448],
    ],
    large: [
      [2.5261, 0.61654, -0.37956, -0.060285],
      [2.85, 0.5272, -0.36622, -0.051695],
    ],
    critical: [
      [
        [-3.95877, -9.0531, -28.428, -134.155],
        [-3.41049, -4.3904, -9.036, -45.374],
        [-3.12705, -2.5856, -3.925, -22.38],
      ],
      [
        [-4.32762, -15.4387, -35.679, 0],
        [-3.78057, -9.5106, -12.074, 0],
        [-3.49631, -7.0815, -7.538, 21.892],
      ],
    ],
  },
} as const;

type Trend = keyof typeof SURFACE;
const poly = (c: readonly number[], x: number) => c.reduceRight((s, v) => s * x + v, 0);

function unitRootP(t: number, trend: Trend, series: 1 | 2): number {
  const s = SURFACE[trend];
  const i = series - 1;
  if (t > s.max[i]!) return 1;
  if (t < s.min[i]!) return 0;
  return normalCdf(poly(t <= s.star[i]! ? s.small[i]! : s.large[i]!, t));
}

export interface UnitRootResult {
  statistic: number;
  p: number;
  lags: number;
  n: number;
  critical: { '1%': number; '5%': number; '10%': number };
}

function criticalValues(trend: Trend, series: 1 | 2, n: number) {
  const [a, b, c] = SURFACE[trend].critical[series - 1]!.map((row) => poly(row, 1 / n));
  return { '1%': a!, '5%': b!, '10%': c! };
}

function adfRegression(x: ArrayLike<number>, lags: number, skip: number, trend: Trend | 'n') {
  const n = x.length;
  const first = skip + 1;
  const rows = n - first;
  const take = (f: (t: number) => number) =>
    Float64Array.from({ length: rows }, (_, i) => f(i + first));
  const columns = [take((t) => x[t - 1]!)];
  for (let l = 1; l <= lags; l++) columns.push(take((t) => x[t - l]! - x[t - l - 1]!));
  if (trend === 'ct') columns.push(Float64Array.from({ length: rows }, (_, i) => i + 1));
  return ols(
    take((t) => x[t]! - x[t - 1]!),
    columns,
    { intercept: trend !== 'n' },
  );
}

function chooseLags(x: ArrayLike<number>, maxLags: number, trend: Trend | 'n'): number {
  let best = 0;
  let bestAic = Number.POSITIVE_INFINITY;
  for (let l = 0; l <= maxLags; l++) {
    const { aic } = adfRegression(x, l, maxLags, trend);
    if (aic < bestAic) {
      bestAic = aic;
      best = l;
    }
  }
  return best;
}

const defaultMaxLags = (n: number) => Math.min(Math.ceil(12 * (n / 100) ** 0.25), n >> 2);

/** Augmented Dickey-Fuller test. A small p-value is evidence against a random walk. */
export function adf(
  x: ArrayLike<number>,
  options: { trend?: Trend; lags?: number } = {},
): UnitRootResult {
  const trend = options.trend ?? 'c';
  const lags = options.lags ?? chooseLags(x, defaultMaxLags(x.length), trend);
  const fit = adfRegression(x, lags, lags, trend);
  const statistic = fit.t[1]!;
  return {
    statistic,
    p: unitRootP(statistic, trend, 1),
    lags,
    n: fit.n,
    critical: criticalValues(trend, 1, fit.n),
  };
}

/** KPSS test. A small p-value is evidence against stationarity, the reverse of ADF. */
export function kpss(
  x: ArrayLike<number>,
  options: { lags?: number } = {},
): { statistic: number; p: number; lags: number } {
  const n = x.length;
  const m = mean(x);
  const e = Float64Array.from(x, (v) => v - m);
  const lags = options.lags ?? Math.min(Math.ceil(12 * (n / 100) ** 0.25), n - 1);
  let cumulative = 0;
  let eta = 0;
  let s = 0;
  for (let i = 0; i < n; i++) {
    cumulative += e[i]!;
    eta += cumulative * cumulative;
    s += e[i]! * e[i]!;
  }
  for (let l = 1; l <= lags; l++) {
    let c = 0;
    for (let i = l; i < n; i++) c += e[i]! * e[i - l]!;
    s += 2 * c * (1 - l / (lags + 1));
  }
  const statistic = eta / (n * s);
  const table = [
    [0.347, 0.1],
    [0.463, 0.05],
    [0.574, 0.025],
    [0.739, 0.01],
  ] as const;
  let p = 0.1;
  if (statistic >= 0.739) p = 0.01;
  else {
    for (let i = 0; i < 3; i++) {
      const [a, pa] = table[i]!;
      const [b, pb] = table[i + 1]!;
      if (statistic >= a && statistic < b) p = pa + ((statistic - a) / (b - a)) * (pb - pa);
    }
  }
  return { statistic, p, lags };
}

/** Engle-Granger test: do two series share a stable long-run relationship? */
export function engleGranger(
  y: ArrayLike<number>,
  x: ArrayLike<number>,
  options: { lags?: number } = {},
): UnitRootResult & { hedge: number; intercept: number; residuals: Float64Array } {
  const fit = ols(y, [x]);
  const e = fit.residuals;
  const lags = options.lags ?? chooseLags(e, defaultMaxLags(e.length), 'n');
  const statistic = adfRegression(e, lags, lags, 'n').t[0]!;
  return {
    statistic,
    p: unitRootP(statistic, 'c', 2),
    lags,
    n: e.length,
    critical: criticalValues('c', 2, e.length - 1),
    hedge: fit.beta[1]!,
    intercept: fit.beta[0]!,
    residuals: e,
  };
}

/** Johansen trace test critical values with a constant: 90%, 95%, 99% (MacKinnon et al. 1999). */
const TRACE = [
  [2.7055, 3.8415, 6.6349],
  [13.4294, 15.4943, 19.9349],
  [27.0669, 29.7961, 35.4628],
  [44.4929, 47.8545, 54.6815],
  [65.8202, 69.8189, 77.8202],
  [91.109, 95.7542, 104.9637],
];

export interface JohansenResult {
  eigenvalues: number[];
  trace: number[];
  critical: number[][];
  /** Number of stable relationships at the 5% level. */
  rank: number;
  /** Weights of the most stable combination, scaled so that the first weight is 1. */
  vector: number[];
}

/** Johansen test for up to six series with one lagged difference and a constant. */
export function johansen(series: ArrayLike<number>[]): JohansenResult {
  const k = series.length;
  if (k < 2 || k > 6) throw new Error('the Johansen test needs two to six series');
  const n = series[0]!.length;
  const rows = n - 2;
  const at = (f: (s: ArrayLike<number>, t: number) => number) =>
    series.map((s) => Float64Array.from({ length: rows }, (_, i) => f(s, i + 2)));
  const demean = (c: Float64Array) => {
    const m = mean(c);
    return c.map((v) => v - m);
  };
  const centred = series.map((s) => demean(Float64Array.from(s)));
  const lagged = at((s, t) => s[t - 1]! - s[t - 2]!).map(demean);
  const residual = (c: Float64Array) => ols(demean(c), lagged, { intercept: false }).residuals;
  const r0 = at((s, t) => s[t]! - s[t - 1]!).map(residual);
  const r1 = centred
    .map((s) => Float64Array.from({ length: rows }, (_, i) => s[i + 1]!))
    .map(residual);
  const product = (a: Float64Array[], b: Float64Array[]): Matrix => {
    const m = matrix(k, k);
    for (let i = 0; i < k; i++) {
      for (let j = 0; j < k; j++) {
        let s = 0;
        for (let t = 0; t < rows; t++) s += a[i]![t]! * b[j]![t]!;
        m.data[i * k + j] = s / rows;
      }
    }
    return m;
  };
  const s01 = product(r0, r1);
  const lowerInverse = (m: Matrix) => {
    const l = cholesky(m);
    const inv = matrix(k, k);
    for (let c = 0; c < k; c++) {
      for (let i = c; i < k; i++) {
        let s = i === c ? 1 : 0;
        for (let j = c; j < i; j++) s -= l.data[i * k + j]! * inv.data[j * k + c]!;
        inv.data[i * k + c] = s / l.data[i * k + i]!;
      }
    }
    return inv;
  };
  const l0 = lowerInverse(product(r0, r0));
  const l1 = lowerInverse(product(r1, r1));
  const a = multiply(multiply(l0, s01), transpose(l1));
  const { values, vectors } = eigenSymmetric(multiply(transpose(a), a));
  const trace = Array.from(values, (_, i) => {
    let s = 0;
    for (let j = i; j < k; j++) s -= rows * Math.log(1 - values[j]!);
    return s;
  });
  let rank = 0;
  while (rank < k && trace[rank]! > TRACE[k - 1 - rank]![1]!) rank++;
  const v = Array.from({ length: k }, (_, i) => {
    let s = 0;
    for (let j = 0; j < k; j++) s += l1.data[j * k + i]! * vectors[0]![j]!;
    return s;
  });
  return {
    eigenvalues: Array.from(values),
    trace,
    critical: trace.map((_, i) => TRACE[k - 1 - i]!),
    rank,
    vector: v.map((w) => w / v[0]!),
  };
}
