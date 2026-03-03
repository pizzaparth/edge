/** Covariance estimates for several return series. */
import { type Matrix, matrix } from '../math/linalg.ts';
import { mean } from '../math/stats.ts';

/** Sample covariance with n in the denominator, as the shrinkage formula expects. */
export function sampleCovariance(series: ArrayLike<number>[]): Matrix {
  const k = series.length;
  const n = series[0]!.length;
  const m = series.map((s) => mean(s));
  const out = matrix(k, k);
  for (let i = 0; i < k; i++) {
    for (let j = i; j < k; j++) {
      let s = 0;
      for (let t = 0; t < n; t++) s += (series[i]![t]! - m[i]!) * (series[j]![t]! - m[j]!);
      out.data[i * k + j] = s / n;
      out.data[j * k + i] = s / n;
    }
  }
  return out;
}

/**
 * Ledoit-Wolf shrinkage toward equal variances and no correlation. A sample covariance matrix
 * is too confident about small differences, and optimisers bet heavily on exactly those.
 */
export function shrunkCovariance(series: ArrayLike<number>[]): {
  covariance: Matrix;
  shrinkage: number;
} {
  const k = series.length;
  const n = series[0]!.length;
  const x = series.map((s) => {
    const m = mean(s);
    return Float64Array.from(s, (v) => v - m);
  });
  const s = sampleCovariance(series);
  let mu = 0;
  for (let i = 0; i < k; i++) mu += s.data[i * k + i]! / k;
  let delta = 0;
  let beta = 0;
  for (let i = 0; i < k; i++) {
    for (let j = 0; j < k; j++) {
      const v = s.data[i * k + j]!;
      delta += (v - (i === j ? mu : 0)) ** 2;
      let square = 0;
      for (let t = 0; t < n; t++) square += (x[i]![t]! * x[j]![t]!) ** 2;
      beta += (square / n - v * v) / n;
    }
  }
  const shrinkage = delta > 0 ? Math.min(beta, delta) / delta : 0;
  const covariance = matrix(k, k);
  for (let i = 0; i < k * k; i++) {
    covariance.data[i] = (1 - shrinkage) * s.data[i]! + (i % (k + 1) === 0 ? shrinkage * mu : 0);
  }
  return { covariance, shrinkage };
}
