import { eigenSymmetric, matrix } from './linalg.ts';
import { correlation, covariance, mean, std } from './stats.ts';

export interface Pca {
  /** Share of variance explained by each component, largest first. */
  explained: number[];
  values: number[];
  /** One loading per input series for each component. */
  loadings: number[][];
  scores: Float64Array[];
}

/** Principal components of several series. Standardises each series by default. */
export function pca(series: ArrayLike<number>[], options: { standardise?: boolean } = {}): Pca {
  const k = series.length;
  const standardise = options.standardise ?? true;
  const c = matrix(k, k);
  for (let i = 0; i < k; i++) {
    for (let j = i; j < k; j++) {
      const v = standardise
        ? i === j
          ? 1
          : correlation(series[i]!, series[j]!)
        : covariance(series[i]!, series[j]!);
      c.data[i * k + j] = v === v ? v : 0;
      c.data[j * k + i] = c.data[i * k + j]!;
    }
  }
  const { values, vectors } = eigenSymmetric(c);
  let total = 0;
  for (const v of values) total += v;
  const m = series.map((s) => mean(s));
  const sd = series.map((s) => (standardise ? std(s) || 1 : 1));
  return {
    values: Array.from(values),
    explained: Array.from(values, (v) => v / total),
    loadings: vectors.map((v) => Array.from(v)),
    scores: vectors.map((v) =>
      Float64Array.from({ length: series[0]!.length }, (_, t) => {
        let s = 0;
        for (let i = 0; i < k; i++) {
          const x = series[i]![t]!;
          if (x === x) s += (v[i]! * (x - m[i]!)) / sd[i]!;
        }
        return s;
      }),
    ),
  };
}
