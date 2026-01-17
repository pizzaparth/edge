/** Dependence and extremes: copulas, tail fits, and risk measures. */
import { minimize, minimizeScalar } from './optimize.ts';
import type { Random } from './random.ts';
import { logGamma, normalCdf, normalInv, studentCdf, studentInv } from './special.ts';
import { finite, mean, ranks } from './stats.ts';

/** Ranks scaled to (0, 1), so that only the dependence between series is left. */
export function uniforms(x: ArrayLike<number>): Float64Array {
  const r = ranks(x);
  return r.map((v) => v / (x.length + 1));
}

export function kendallTau(x: ArrayLike<number>, y: ArrayLike<number>): number {
  const n = x.length;
  let s = 0;
  let tx = 0;
  let ty = 0;
  for (let i = 0; i < n; i++) {
    for (let j = 0; j < i; j++) {
      const a = Math.sign(x[i]! - x[j]!);
      const b = Math.sign(y[i]! - y[j]!);
      s += a * b;
      tx += a * a;
      ty += b * b;
    }
  }
  return s / Math.sqrt(tx * ty);
}

export type CopulaFamily = 'gaussian' | 'student' | 'clayton';

export interface CopulaFit {
  family: CopulaFamily;
  /** Correlation, or theta for Clayton. */
  parameter: number;
  df?: number;
  logLikelihood: number;
  aic: number;
  /** Chance that one falls to an extreme low given that the other has. */
  lowerTail: number;
  upperTail: number;
}

export function gaussianCopulaDensity(u: number, v: number, rho: number): number {
  const a = normalInv(u);
  const b = normalInv(v);
  const d = 1 - rho * rho;
  return -0.5 * Math.log(d) - (rho * rho * (a * a + b * b) - 2 * rho * a * b) / (2 * d);
}

/** Fit all three families by maximum likelihood on ranks and sort by AIC. */
export function fitCopulas(x: ArrayLike<number>, y: ArrayLike<number>): CopulaFit[] {
  const u = uniforms(x);
  const v = uniforms(y);
  const n = u.length;
  const zu = u.map(normalInv);
  const zv = v.map(normalInv);
  let square = 0;
  let cross = 0;
  for (let i = 0; i < n; i++) {
    square += zu[i]! ** 2 + zv[i]! ** 2;
    cross += zu[i]! * zv[i]!;
  }
  const gaussian = (rho: number) => {
    const d = 1 - rho * rho;
    return -0.5 * n * Math.log(d) - (rho * rho * square - 2 * rho * cross) / (2 * d);
  };
  const rho = minimizeScalar((r) => -gaussian(r), -0.999, 0.999);

  const studentAt = (df: number) => {
    const inverse = tabulateStudent(df);
    const a = u.map(inverse);
    const b = v.map(inverse);
    const constant = logGamma((df + 2) / 2) + logGamma(df / 2) - 2 * logGamma((df + 1) / 2);
    let margins = 0;
    for (let i = 0; i < n; i++) {
      margins += Math.log1p(a[i]! ** 2 / df) + Math.log1p(b[i]! ** 2 / df);
    }
    const value = (r: number) => {
      const d = 1 - r * r;
      let s = n * (constant - 0.5 * Math.log(d)) + ((df + 1) / 2) * margins;
      for (let i = 0; i < n; i++) {
        const q = (a[i]! ** 2 + b[i]! ** 2 - 2 * r * a[i]! * b[i]!) / d;
        s -= ((df + 2) / 2) * Math.log1p(q / df);
      }
      return s;
    };
    const r = minimizeScalar((p) => -value(p), -0.999, 0.999);
    return { r, value: value(r) };
  };
  const logDf = minimizeScalar((l) => -studentAt(Math.exp(l)).value, Math.log(2.05), Math.log(60));
  const df = Math.exp(logDf);
  const student = studentAt(df);

  const clayton = (theta: number) => {
    let s = n * Math.log1p(theta);
    for (let i = 0; i < n; i++) {
      const lu = Math.log(u[i]!);
      const lv = Math.log(v[i]!);
      s -= (1 + theta) * (lu + lv);
      s -= (2 + 1 / theta) * Math.log(Math.exp(-theta * lu) + Math.exp(-theta * lv) - 1);
    }
    return s;
  };
  const theta = minimizeScalar((t) => -clayton(t), 1e-4, 20);
  const studentTail =
    2 * studentCdf(-Math.sqrt(((df + 1) * (1 - student.r)) / (1 + student.r)), df + 1);
  const fits: CopulaFit[] = [
    {
      family: 'gaussian',
      parameter: rho,
      logLikelihood: gaussian(rho),
      aic: 2 - 2 * gaussian(rho),
      lowerTail: 0,
      upperTail: 0,
    },
    {
      family: 'student',
      parameter: student.r,
      df,
      logLikelihood: student.value,
      aic: 4 - 2 * student.value,
      lowerTail: studentTail,
      upperTail: studentTail,
    },
    {
      family: 'clayton',
      parameter: theta,
      logLikelihood: clayton(theta),
      aic: 2 - 2 * clayton(theta),
      lowerTail: 2 ** (-1 / theta),
      upperTail: 0,
    },
  ];
  return fits.sort((a, b) => a.aic - b.aic);
}

/** Student quantiles for many ranks: exact on a grid of normal scores, interpolated between. */
function tabulateStudent(df: number): (p: number) => number {
  const points = 400;
  const reach = 5;
  const grid = Float64Array.from({ length: points + 1 }, (_, i) =>
    studentInv(normalCdf(-reach + (2 * reach * i) / points), df),
  );
  return (p) => {
    const z = ((normalInv(p) + reach) / (2 * reach)) * points;
    const i = Math.max(1, Math.min(points - 2, Math.floor(z)));
    const f = z - i;
    const [a, b, c, d] = [grid[i - 1]!, grid[i]!, grid[i + 1]!, grid[i + 2]!];
    return b + 0.5 * f * (c - a + f * (2 * a - 5 * b + 4 * c - d + f * (3 * (b - c) + d - a)));
  };
}

/** Draw pairs from a fitted copula. */
export function sampleCopula(fit: CopulaFit, n: number, rng: Random): [number, number][] {
  return Array.from({ length: n }, () => {
    if (fit.family === 'clayton') {
      const u = 1 - rng.uniform();
      const w = 1 - rng.uniform();
      const t = fit.parameter;
      return [u, (u ** -t * (w ** (-t / (1 + t)) - 1) + 1) ** (-1 / t)];
    }
    const a = rng.normal();
    const b = fit.parameter * a + Math.sqrt(1 - fit.parameter ** 2) * rng.normal();
    if (fit.family === 'gaussian') return [normalCdf(a), normalCdf(b)];
    const s = Math.sqrt(fit.df! / (2 * rng.gamma(fit.df! / 2)));
    return [studentCdf(a * s, fit.df!), studentCdf(b * s, fit.df!)];
  });
}

export interface TailFit {
  threshold: number;
  /** Shape. Above zero means a heavy tail, and moments above 1/shape do not exist. */
  shape: number;
  scale: number;
  exceedances: number;
  n: number;
}

/** Fit a generalised Pareto distribution to losses above a threshold quantile. */
export function fitTail(losses: ArrayLike<number>, quantileLevel = 0.95): TailFit {
  const sorted = finite(losses).sort();
  const n = sorted.length;
  const h = (n - 1) * quantileLevel;
  const lo = Math.floor(h);
  const threshold = sorted[lo]! + (h - lo) * ((sorted[lo + 1] ?? sorted[lo]!) - sorted[lo]!);
  const excess = sorted.filter((v) => v > threshold).map((v) => v - threshold);
  const { shape, scale } = fitPareto(excess);
  return { threshold, shape, scale, exceedances: excess.length, n };
}

export function fitPareto(excess: ArrayLike<number>): { shape: number; scale: number } {
  const m = mean(excess);
  const n = excess.length;
  const loss = ([shape, logScale]: number[]) => {
    const scale = Math.exp(logScale!);
    let s = n * logScale!;
    for (let i = 0; i < n; i++) {
      const z = excess[i]! / m / scale;
      if (Math.abs(shape!) < 1e-9) {
        s += z;
      } else {
        const a = 1 + shape! * z;
        if (a <= 0) return Number.POSITIVE_INFINITY;
        s += (1 + 1 / shape!) * Math.log(a);
      }
    }
    return s / n;
  };
  const best = minimize(loss, [0.1, 0], { step: [0.2, 0.2], tolerance: 1e-14 });
  return { shape: best.x[0]!, scale: m * Math.exp(best.x[1]!) };
}

/** Value at risk and expected shortfall from a fitted tail, as positive losses. */
export function tailRisk(fit: TailFit, level = 0.99): { var: number; es: number } {
  const ratio = (fit.n / fit.exceedances) * (1 - level);
  const value =
    Math.abs(fit.shape) < 1e-9
      ? fit.threshold - fit.scale * Math.log(ratio)
      : fit.threshold + (fit.scale / fit.shape) * (ratio ** -fit.shape - 1);
  const es =
    fit.shape < 1
      ? (value + fit.scale - fit.shape * fit.threshold) / (1 - fit.shape)
      : Number.POSITIVE_INFINITY;
  return { var: value, es };
}

/** Hill estimator of the tail index. Smaller means heavier; equities are usually near 3. */
export function hill(losses: ArrayLike<number>, k?: number): number {
  const sorted = finite(losses)
    .filter((v) => v > 0)
    .sort()
    .reverse();
  const m = Math.min(k ?? Math.ceil(sorted.length * 0.05), sorted.length - 1);
  let s = 0;
  for (let i = 0; i < m; i++) s += Math.log(sorted[i]! / sorted[m]!);
  return m / s;
}

/** Historical value at risk and expected shortfall, as positive losses. */
export function historicalRisk(returns: ArrayLike<number>, level = 0.95) {
  const sorted = finite(returns).sort();
  const k = Math.max(1, Math.floor(sorted.length * (1 - level)));
  return { var: -sorted[k - 1]!, es: -mean(sorted.subarray(0, k)) };
}
