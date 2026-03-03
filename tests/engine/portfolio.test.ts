import * as fc from 'fast-check';
import { describe, expect, it } from 'vitest';
import * as e from '../../packages/engine/src/index.ts';
import ref from '../fixtures/reference.json' with { type: 'json' };

const { matrix, matVec, Random } = e.math;
const sum = (x: ArrayLike<number>) => Array.from(x).reduce((a, b) => a + b, 0);

/** Random covariance matrices with a realistic mix of sizes. */
const problem = fc.integer({ min: 1, max: 1e6 }).map((seed) => {
  const rng = new Random(seed);
  const k = 2 + rng.int(7);
  const f = Array.from({ length: k }, () => Array.from({ length: k }, () => rng.normal()));
  const scale = Array.from({ length: k }, () => 0.05 + 0.3 * rng.uniform());
  const c = matrix(k, k);
  for (let i = 0; i < k; i++) {
    for (let j = 0; j < k; j++) {
      const v = f[i]!.reduce((s, x, q) => s + x * f[j]![q]!, 0) / k + (i === j ? 0.3 : 0);
      c.data[i * k + j] = v * scale[i]! * scale[j]!;
    }
  }
  return { c, k, mean: Float64Array.from({ length: k }, () => 0.08 * rng.normal()) };
});

it('shrinkage matches scikit-learn', () => {
  const { covariance, shrinkage } = e.shrunkCovariance(ref.shrinkage.returns);
  expect(shrinkage).toBeCloseTo(ref.shrinkage.shrinkage, 10);
  ref.shrinkage.covariance.flat().forEach((v, i) => {
    expect(covariance.data[i]).toBeCloseTo(v, 10);
  });
});

describe('optimal weights', () => {
  it('meet the limits and the optimality conditions', () => {
    fc.assert(
      fc.property(problem, fc.constantFrom(1, 5, 50), ({ c, k, mean }, aversion) => {
        const max = Math.max(0.6, 1.2 / k);
        const w = e.meanVariance(c, mean, aversion, { min: 0, max });
        expect(sum(w)).toBeCloseTo(1, 9);
        // Assets strictly inside the limits share one marginal value. Assets at zero have no
        // more, and assets at the maximum have no less.
        const slope = matVec(c, w).map((v, i) => mean[i]! - aversion * v);
        const inside = slope.filter((_, i) => w[i]! > 1e-7 && w[i]! < max - 1e-7);
        for (const v of inside) expect(Math.abs(v - inside[0]!)).toBeLessThan(1e-6);
        if (!inside.length) return;
        slope.forEach((v, i) => {
          if (w[i]! <= 1e-7) expect(v).toBeLessThan(inside[0]! + 1e-6);
          if (w[i]! >= max - 1e-7) expect(v).toBeGreaterThan(inside[0]! - 1e-6);
        });
      }),
      { numRuns: 60 },
    );
  });
  it('minimum variance without limits matches the closed form', () => {
    fc.assert(
      fc.property(problem, ({ c, k }) => {
        const w = e.minimumVariance(c, { min: -50, max: 50 });
        const x = e.math.solveSpd(c, new Array(k).fill(1));
        const s = sum(x);
        w.forEach((v, i) => {
          expect(Math.abs(v - x[i]! / s)).toBeLessThan(1e-5);
        });
      }),
      { numRuns: 40 },
    );
  });
  it('risk parity spreads risk evenly', () => {
    fc.assert(
      fc.property(problem, ({ c, k }) => {
        const w = e.riskParity(c);
        expect(sum(w)).toBeCloseTo(1, 10);
        for (const r of e.riskContributions(c, w)) expect(r).toBeCloseTo(1 / k, 8);
      }),
    );
  });
  it('hierarchical risk parity is positive, sums to one, and prefers calm assets', () => {
    fc.assert(
      fc.property(problem, ({ c }) => {
        const { weights, order } = e.hierarchicalRiskParity(c);
        expect(sum(weights)).toBeCloseTo(1, 10);
        expect(Math.min(...weights)).toBeGreaterThan(0);
        expect(new Set(order).size).toBe(weights.length);
      }),
    );
    const two = matrix(2, 2, [1, 0, 0, 4]);
    expect(Array.from(e.hierarchicalRiskParity(two).weights)).toEqual([0.8, 0.2]);
  });
  it('the frontier rises, and the best Sharpe weights lie on it', () => {
    const c = matrix(3, 3, [0.04, 0.01, 0, 0.01, 0.09, 0.02, 0, 0.02, 0.16]);
    const mean = [0.05, 0.08, 0.12];
    const f = e.efficientFrontier(c, mean);
    for (let i = 1; i < f.length; i++) expect(f[i]!.mean).toBeGreaterThan(f[i - 1]!.mean - 1e-9);
    const x = e.math.solveSpd(c, mean);
    const w = e.maximumSharpe(c, mean);
    w.forEach((v, i) => {
      expect(v).toBeCloseTo(x[i]! / sum(x), 1);
    });
  });
  it('full Kelly is the inverse covariance times the mean', () => {
    const c = matrix(2, 2, [0.04, 0.01, 0.01, 0.09]);
    const w = e.kelly(c, [0.04, 0.06], { fraction: 1, min: -10, max: 10 });
    const x = e.math.solveSpd(c, [0.04, 0.06]);
    w.forEach((v, i) => {
      expect(v).toBeCloseTo(x[i]!, 6);
    });
    const half = e.kelly(c, [0.04, 0.06], { fraction: 0.5, min: -10, max: 10 });
    expect(half[0]! / w[0]!).toBeCloseTo(0.5, 6);
  });
  it('refuses limits that cannot be met', () => {
    expect(() => e.minimumVariance(matrix(2, 2, [1, 0, 0, 1]), { max: 0.3 })).toThrow('limits');
  });
});

describe('rolling allocation', () => {
  const rng = new Random(8);
  const series = [0.004, 0.01, 0.02].map((s) =>
    Float64Array.from({ length: 1500 }, () => 0.0003 + s * rng.normal()),
  );
  it('uses only past data', () => {
    for (const method of Object.keys(e.METHODS) as e.Method[]) {
      const full = e.allocate(series, method);
      const short = e.allocate(
        series.map((s) => s.subarray(0, 900)),
        method,
      );
      expect(Array.from(full.returns.subarray(0, 900))).toEqual(Array.from(short.returns));
    }
  });
  it('risk-based methods are calmer than equal weights', () => {
    const vol = (m: e.Method) => e.measure(e.allocate(series, m).returns.subarray(252)).volatility;
    for (const m of ['minimum', 'parity', 'hrp'] as const)
      expect(vol(m)).toBeLessThan(vol('equal'));
  });
  it('the drawdown rule holds losses near the limit', () => {
    const bad = [Float64Array.from({ length: 1500 }, () => -0.0005 + 0.01 * rng.normal())];
    const free = e.measure(e.allocate(bad, 'equal').returns).maxDrawdown;
    const held = e.measure(e.allocate(bad, 'equal', { drawdownLimit: 0.1 }).returns).maxDrawdown;
    expect(free).toBeLessThan(-0.2);
    expect(held).toBeGreaterThan(-0.12);
  });
});

it('factor exposure finds the factor a strategy is made of', () => {
  const panel = e.simulateEquities({ seed: 2, assets: 20, years: 6 }).panel;
  const factors = e.buildFactors(panel);
  const mixed = factors[1]!.returns.map((v, i) => 0.7 * v + 0.0001 * Math.sin(i));
  const x = e.factorExposure(mixed, factors, 320);
  expect(x.betas.find((b) => b.key === 'trend')!.beta).toBeCloseTo(0.7, 1);
  expect(x.r2).toBeGreaterThan(0.95);
});
