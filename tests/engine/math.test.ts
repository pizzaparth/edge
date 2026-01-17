import { describe, expect, it } from 'vitest';
import * as m from '../../packages/engine/src/math/index.ts';
import ref from '../fixtures/reference.json' with { type: 'json' };

/** Compare numbers with a relative tolerance, and an absolute one near zero. */
function close(actual: ArrayLike<number>, expected: ArrayLike<number>, tolerance = 1e-9) {
  expect(actual.length).toBe(expected.length);
  for (let i = 0; i < expected.length; i++) {
    const gap = Math.abs(actual[i]! - expected[i]!);
    if (!(gap <= tolerance * Math.max(1, Math.abs(expected[i]!)))) {
      expect.fail(`index ${i}: got ${actual[i]}, expected ${expected[i]}`);
    }
  }
}
const relative = (a: number[], b: number[], tolerance: number) =>
  close(
    a.map((v, i) => v / b[i]!),
    b.map(() => 1),
    tolerance,
  );

describe('distributions match SciPy', () => {
  const s = ref.special;
  it('normal', () => {
    relative(s.x.map(m.normalCdf), s.normalCdf, 1e-11);
    close(s.p.map(m.normalInv), s.normalInv, 1e-10);
  });
  it('student', () => {
    relative(
      s.x.map((x) => m.studentCdf(x, 4.5)),
      s.studentCdf,
      1e-10,
    );
    close(
      s.p.map((p) => m.studentInv(p, 4.5)),
      s.studentInv,
      1e-9,
    );
  });
  it('chi-squared, F, gamma', () => {
    relative(
      [0.5, 3, 20, 80].map((x) => m.chi2Sf(x, 7)),
      s.chi2Sf,
      1e-9,
    );
    relative(
      [0.5, 3, 20].map((x) => m.fSf(x, 3, 40)),
      s.fSf,
      1e-9,
    );
    close([0.1, 0.5, 3.3, 50].map(m.logGamma), s.logGamma, 1e-12);
    close([0.1, 0.5, 3.3, 50].map(m.digamma), s.digamma, 1e-10);
  });
});

describe('random numbers', () => {
  it('repeat for the same seed and differ for another', () => {
    const draw = (seed: number) => {
      const r = new m.Random(seed);
      return Array.from({ length: 5 }, () => r.uniform());
    };
    expect(draw(7)).toEqual(draw(7));
    expect(draw(7)).not.toEqual(draw(8));
  });
  it('have the right moments', () => {
    const r = new m.Random(3);
    const z = m.moments(Float64Array.from({ length: 200_000 }, () => r.normal()));
    expect(z.mean).toBeCloseTo(0, 1);
    expect(z.std).toBeCloseTo(1, 1);
    expect(z.kurtosis).toBeCloseTo(3, 0);
    const g = m.moments(Float64Array.from({ length: 100_000 }, () => r.gamma(2.5)));
    expect(g.mean).toBeCloseTo(2.5, 1);
    expect(m.mean(Float64Array.from({ length: 100_000 }, () => r.poisson(3)))).toBeCloseTo(3, 1);
  });
});

describe('linear algebra', () => {
  const a = m.fromRows(ref.linalg.a);
  it('eigenvalues and inverse match NumPy', () => {
    close(m.eigenSymmetric(a).values, ref.linalg.eigenvalues);
    close(m.inverseSpd(a).data, ref.linalg.inverse.flat());
  });
  it('rejects a matrix that is not positive definite', () => {
    expect(() =>
      m.cholesky(
        m.fromRows([
          [1, 2],
          [2, 1],
        ]),
      ),
    ).toThrow('positive definite');
  });
});

describe('regression matches statsmodels and scikit-learn', () => {
  const { x, y, ...want } = ref.regression;
  it('least squares', () => {
    const fit = m.ols(y, x);
    close(fit.beta, want.beta);
    close(fit.se, want.se);
    close(fit.p, want.p);
    close(
      [fit.r2, fit.adjustedR2, fit.f, fit.aic, fit.bic],
      [want.r2, want.adjustedR2, want.f, want.aic, want.bic],
    );
  });
  it('Newey-West errors', () => close(m.ols(y, x, { hac: 4 }).se, want.neweyWest));
  it('penalised fits', () => {
    const flat = (f: m.PenalisedResult) => [f.intercept, ...f.beta];
    close(flat(m.elasticNet(y, x, 0.1, 0.5)), want.elasticNet, 1e-7);
    close(flat(m.lasso(y, x, 0.1)), want.lasso, 1e-7);
    close(flat(m.ridge(y, x, 5)), want.ridge);
  });
  it('names the column that repeats another', () => {
    expect(() => m.ols(y, [x[0]!, x[0]!])).toThrow('column 3 depends');
  });
  it('Bayesian fit approaches least squares under a wide prior', () => {
    const fit = m.bayesianRegression(y, x, { priorScale: 1e4 });
    close(fit.mean, want.beta, 1e-4);
    close(fit.sd, want.se, 0.02);
    expect(fit.positive[1]).toBeGreaterThan(0.99);
  });
  it('Metropolis recovers a known posterior', () => {
    const { draws, acceptance } = m.metropolis((p) => -0.5 * ((p[0]! - 2) / 0.5) ** 2, [0], {
      samples: 20_000,
    });
    const first = draws.map((d) => d[0]!);
    expect(m.mean(first)).toBeCloseTo(2, 1);
    expect(m.std(first)).toBeCloseTo(0.5, 1);
    expect(acceptance).toBeGreaterThan(0.15);
  });
});

describe('time series match statsmodels and arch', () => {
  const t = ref.timeseries;
  it('autocorrelation and Ljung-Box', () => {
    close(m.autocorrelation(t.ar, 10), t.acf);
    close(m.partialAutocorrelation(t.ar, 10), t.pacf);
    const lb = m.ljungBox(t.ar, 10);
    close([lb.statistic, lb.p], t.ljungBox);
  });
  it('AR(2)', () => {
    const fit = m.fitAr(t.ar, 2);
    close([fit.intercept, ...fit.phi], t.ar2);
  });
  it('ADF', () => {
    for (const [series, options, want] of [
      [t.walk, {}, t.adfWalk],
      [t.ar, {}, t.adfAr],
      [t.walk, { trend: 'ct' }, t.adfTrend],
    ] as const) {
      const got = m.adf(series, options);
      expect(got.lags).toBe(want.lags);
      close([got.statistic, got.p], [want.statistic, want.p], 1e-7);
      close(Object.values(got.critical), want.critical, 1e-7);
    }
  });
  it('KPSS', () => {
    [t.walk, t.ar].forEach((series, i) => {
      const got = m.kpss(series, { lags: 10 });
      close([got.statistic, got.p], t.kpss[i]!, 1e-7);
    });
  });
  it('Engle-Granger', () => {
    const got = m.engleGranger(t.pair, t.walk);
    close([got.statistic, got.p], [t.engleGranger.statistic, t.engleGranger.p], 1e-6);
    close(Object.values(got.critical), t.engleGranger.critical, 1e-6);
    const fixed = m.engleGranger(t.pair, t.walk, { lags: 1 });
    close([fixed.statistic, fixed.p], [t.engleGrangerFixed.statistic, t.engleGrangerFixed.p], 1e-6);
  });
  it('Johansen', () => {
    const got = m.johansen([t.walk, t.pair, t.third]);
    close(got.eigenvalues, t.johansen.eigenvalues, 1e-7);
    close(got.trace, t.johansen.trace, 1e-6);
    close(got.vector, t.johansen.vector, 1e-6);
    expect(got.rank).toBe(1);
  });
  it('GARCH', () => {
    const fit = m.fitGarch(ref.garch.returns);
    const [, omega, alpha, beta] = ref.garch.params;
    close([fit.omega, fit.alpha, fit.beta], [omega!, alpha!, beta!], 0.02);
    // arch starts the variance from a weighted average, so the likelihoods differ slightly.
    expect(Math.abs(fit.logLikelihood - ref.garch.logLikelihood)).toBeLessThan(0.5);
  });
  it('Kalman filter equals least squares when the hedge ratio is fixed', () => {
    const k = m.kalmanHedge(t.pair, t.walk, { drift: 0, noise: 1 });
    expect(k.slope.at(-1)).toBeCloseTo(m.ols(t.pair, [t.walk]).beta[1]!, 4);
  });
  it('Kalman filter follows a hedge ratio that moves', () => {
    const r = new m.Random(3);
    const x = Float64Array.from({ length: 2000 }, () => 5 + r.normal());
    const y = x.map((v, i) => (1 + i / 1000) * v + 0.1 * r.normal());
    const k = m.kalmanHedge(y, x, { drift: 1e-4, noise: 0.01 });
    expect(k.slope.at(-1)).toBeCloseTo(3, 0);
  });
  it('regime model separates calm from volatile', () => {
    const r = new m.Random(5);
    const x = Float64Array.from(
      { length: 1200 },
      (_, i) => r.normal() * (Math.floor(i / 300) % 2 ? 3 : 1),
    );
    const fit = m.fitRegimes(x);
    close(fit.volatilities, [1, 3], 0.12);
    const right = fit.smoothed.filter((p, i) => p > 0.5 === (Math.floor(i / 300) % 2 === 1));
    expect(right.length / 1200).toBeGreaterThan(0.95);
  });
  it('Hurst exponent', () => {
    const r = new m.Random(2);
    let s = 0;
    const walk = Float64Array.from({ length: 5000 }, () => (s += r.normal()));
    expect(m.hurst(walk)).toBeCloseTo(0.5, 1);
    expect(m.hurst(t.ar)).toBeLessThan(0.35);
  });
});

describe('processes', () => {
  it('recovers Ornstein-Uhlenbeck parameters', () => {
    const path = m.ornsteinUhlenbeck(new m.Random(1), 50_000, {
      speed: 8,
      level: 2,
      volatility: 0.5,
    });
    const fit = m.fitOrnsteinUhlenbeck(path);
    close([fit.speed / 8, fit.level, fit.volatility], [1, 2, 0.5], 0.08);
    expect(fit.halfLife).toBeCloseTo((Math.log(2) / 8) * 252, -1);
  });
  it('finds jumps only where there are jumps', () => {
    const returns = (p: Float64Array) => p.slice(1).map((v, i) => Math.log(v / p[i]!));
    const smooth = m.geometricBrownian(new m.Random(1), 20_000, { drift: 0.05, volatility: 0.2 });
    const jumpy = m.jumpDiffusion(new m.Random(1), 20_000, {
      drift: 0.05,
      volatility: 0.2,
      jumpsPerYear: 10,
      jumpMean: 0,
      jumpStd: 0.06,
    });
    expect(m.fitDiffusion(returns(smooth)).jumpShare).toBeLessThan(0.05);
    expect(m.fitDiffusion(returns(jumpy)).jumpShare).toBeGreaterThan(0.2);
  });
});

describe('information', () => {
  it('mutual information of correlated normals is close to theory', () => {
    const r = new m.Random(9);
    const x = Float64Array.from({ length: 2000 }, () => r.normal());
    const y = x.map((v) => 0.8 * v + 0.6 * r.normal());
    const theory = -0.5 * Math.log(1 - 0.64);
    expect(m.kraskovInformation(x, y)).toBeCloseTo(theory, 1);
    expect(Math.abs(m.mutualInformation(x, y, 12) - theory)).toBeLessThan(0.06);
  });
  it('sees a U-shaped link that correlation misses', () => {
    const r = new m.Random(4);
    const x = Float64Array.from({ length: 1500 }, () => r.normal());
    const y = x.map((v) => v * v + 0.3 * r.normal());
    expect(Math.abs(m.correlation(x, y))).toBeLessThan(0.15);
    expect(m.informationTest(x, y).p).toBeLessThan(0.01);
  });
  it('transfer entropy points the right way', () => {
    const r = new m.Random(6);
    const x = Float64Array.from({ length: 4000 }, () => r.normal());
    const y = x.map((_, i) => (i ? 0.8 * x[i - 1]! : 0) + 0.6 * r.normal());
    expect(m.transferEntropy(x, y)).toBeGreaterThan(10 * m.transferEntropy(y, x));
  });
});

describe('dependence and tails', () => {
  const d = ref.dependence;
  it('correlations and moments match SciPy', () => {
    const z = m.moments(d.x);
    close(
      [m.correlation(d.x, d.y), m.spearman(d.x, d.y), m.kendallTau(d.x, d.y), z.skew, z.kurtosis],
      [d.pearson, d.spearman, d.kendall, d.skew, d.kurtosis],
    );
  });
  it('generalised Pareto fit matches SciPy', () => {
    const fit = m.fitTail(ref.tails.losses);
    close(
      [fit.shape, fit.scale, fit.threshold],
      [ref.tails.shape, ref.tails.scale, ref.tails.threshold],
      1e-3,
    );
    const { var: v, es } = m.tailRisk(fit, 0.99);
    expect(v).toBeCloseTo(m.quantile(ref.tails.losses, 0.99), 0);
    expect(es).toBeGreaterThan(v);
  });
  it('recovers each copula family from its own samples', () => {
    const base = { logLikelihood: 0, aic: 0, lowerTail: 0, upperTail: 0 };
    for (const truth of [
      { family: 'gaussian', parameter: 0.6, ...base },
      { family: 'student', parameter: 0.5, df: 3, ...base },
      { family: 'clayton', parameter: 2, ...base },
    ] as m.CopulaFit[]) {
      const pairs = m.sampleCopula(truth, 2500, new m.Random(12));
      const [best] = m.fitCopulas(
        pairs.map((p) => p[0]),
        pairs.map((p) => p[1]),
      );
      expect(best!.family).toBe(truth.family);
      expect(Math.abs(best!.parameter / truth.parameter - 1)).toBeLessThan(0.1);
    }
  });
  it('Hill estimator finds the tail index of a Pareto sample', () => {
    const r = new m.Random(8);
    const x = Float64Array.from({ length: 20_000 }, () => (1 - r.uniform()) ** (-1 / 3));
    expect(m.hill(x)).toBeCloseTo(3, 0);
  });
  it('PCA finds a common factor', () => {
    const r = new m.Random(11);
    const f = Float64Array.from({ length: 800 }, () => r.normal());
    const series = Array.from({ length: 5 }, () => f.map((v) => v + 0.4 * r.normal()));
    const p = m.pca(series);
    expect(p.explained[0]).toBeGreaterThan(0.8);
    expect(Math.abs(m.correlation(p.scores[0]!, f))).toBeGreaterThan(0.95);
  });
});
