import { describe, expect, it } from 'vitest';
import * as e from '../../packages/engine/src/index.ts';
import ref from '../fixtures/reference.json' with { type: 'json' };

const { Random } = e.math;
const noise = (rng: e.math.Random, n: number, mean = 0) =>
  Float64Array.from({ length: n }, () => mean + 0.01 * rng.normal());

describe('Sharpe ratio tests', () => {
  it('reproduce the worked example in the deflated Sharpe ratio paper', () => {
    // Bailey and Lopez de Prado (2014): SR 2.5, 100 trials with variance 1/2, 5 years of days.
    const benchmark = e.expectedMaximum(100, 0.5 / 250);
    expect(benchmark).toBeCloseTo(0.1132, 4);
    const track = { ratio: 2.5 / Math.sqrt(250), n: 1250, skew: -3, kurtosis: 10 };
    expect(e.confidenceAbove(track, benchmark)).toBeCloseTo(0.9004, 3);
  });
  it('the expected maximum matches a simulation', () => {
    const rng = new Random(1);
    let sum = 0;
    for (let i = 0; i < 4000; i++) {
      let best = -9;
      for (let k = 0; k < 200; k++) best = Math.max(best, rng.normal());
      sum += best / 4000;
    }
    expect(e.expectedMaximum(200, 1)).toBeCloseTo(sum, 1);
  });
  it('the best of many random strategies does not pass', () => {
    const rng = new Random(2);
    let passes = 0;
    for (let world = 0; world < 100; world++) {
      let best = noise(rng, 800);
      for (let k = 1; k < 60; k++) {
        const next = noise(rng, 800);
        if (e.sharpe(next) > e.sharpe(best)) best = next;
      }
      expect(e.probabilisticSharpe(best)).toBeGreaterThan(0.8);
      if (e.deflatedSharpe(best, 60).probability > 0.95) passes++;
    }
    expect(passes).toBeLessThanOrEqual(10);
  });
  it('copies of one strategy count as one attempt', () => {
    const rng = new Random(3);
    const one = noise(rng, 500);
    const copies = Array.from({ length: 50 }, () => one.map((v) => v + 1e-5 * rng.normal()));
    expect(e.effectiveTrials(copies)).toBeLessThan(1.5);
    const separate = Array.from({ length: 50 }, () => noise(rng, 500));
    expect(e.effectiveTrials(separate)).toBeGreaterThan(47);
  });
  it('a longer record is needed for a weaker result', () => {
    const rng = new Random(4);
    const weak = e.minimumTrackRecord(noise(rng, 5000, 0.0004));
    const strong = e.minimumTrackRecord(noise(rng, 5000, 0.001));
    expect(weak).toBeGreaterThan(strong);
    expect(e.minimumTrackRecord(noise(rng, 5000, -0.001))).toBe(Number.POSITIVE_INFINITY);
  });
});

describe('tests on all attempts', () => {
  it('overfitting is likely on noise and unlikely with one real strategy', () => {
    const rng = new Random(5);
    const random = Array.from(
      { length: 10 },
      () => e.backtestOverfitting(Array.from({ length: 40 }, () => noise(rng, 480))).probability,
    );
    expect(e.math.mean(random)).toBeGreaterThan(0.35);
    expect(e.math.mean(random)).toBeLessThan(0.65);
    const real = Array.from({ length: 40 }, (_, i) => noise(rng, 480, i === 7 ? 0.003 : 0));
    expect(e.backtestOverfitting(real).probability).toBeLessThan(0.02);
  });
  it('the superior ability test holds its size and has power', () => {
    const rng = new Random(6);
    let rejections = 0;
    for (let i = 0; i < 60; i++) {
      const set = Array.from({ length: 20 }, () => noise(rng, 300));
      if (e.superiorAbility(set, { samples: 200, seed: i }).p < 0.05) rejections++;
    }
    expect(rejections).toBeLessThanOrEqual(8);
    const set = Array.from({ length: 20 }, (_, i) => noise(rng, 300, i === 3 ? 0.003 : 0));
    expect(e.superiorAbility(set).p).toBeLessThan(0.02);
  });
  it('adjusted p-values match statsmodels', () => {
    const { p, ...want } = ref.multiple;
    for (const method of ['bonferroni', 'holm', 'bh'] as const) {
      e.adjustP(p, method).forEach((v, i) => {
        expect(v).toBeCloseTo(want[method][i]!, 12);
      });
    }
  });
});

const quiet = e.simulateEquities({ seed: 21, assets: 30, years: 8 }).panel;

describe('leak detection', () => {
  it('catches a signal that uses tomorrow', () => {
    const t = quiet.days.length;
    const peek = (p: e.Panel) => {
      const n = p.days.length;
      const c = p.fields.close!;
      return c.map((v, i) => (i % n < n - 1 ? c[i + 1]! / v - 1 : Number.NaN));
    };
    expect(e.detectLeak(peek, quiet).clean).toBe(false);
    const honest = (p: e.Panel) => e.evaluate(e.compileOrThrow('signal returns(close, 5)'), p);
    expect(e.detectLeak(honest, quiet).clean).toBe(true);
    expect(t).toBeGreaterThan(1000);
  });
  it('catches a full-sample average, which is easy to miss', () => {
    const scaled = (p: e.Panel) => {
      const m = e.math.mean(p.fields.close!);
      return p.fields.close!.map((v) => v / m - 1);
    };
    expect(e.detectLeak(scaled, quiet).clean).toBe(false);
  });
});

describe('nearby versions', () => {
  it('change settings but not structure', () => {
    const ast = e.parse('let n = 0.5\nsignal n * (close / lag(close, 20) - 1)');
    expect(e.neighbours(ast).map((n) => n.change)).toEqual([
      '0.5 to 0.4',
      '0.5 to 0.6',
      '20 to 16',
      '20 to 24',
    ]);
  });
});

describe('verdicts', () => {
  const momentum = `strategy "Residual momentum"
signal rank(sum(demean(returns(close)), 60))
portfolio {
  weights rank
  neutral yes
  volatility 10%
  cost 1bps
}`;
  const strong = e.simulateEquities({
    seed: 4,
    assets: 60,
    years: 14,
    signal: 'momentum',
    strength: 0.05,
  }).panel;
  it('a planted signal survives', () => {
    const j = e.judge(e.compileOrThrow(momentum), strong, { trials: 5 });
    expect(j.verdict).toBe('survives');
    expect(j.checks.find((c) => c.id === 'survivorship')!.status).toBe('pass');
  });
  it('the same strategy is rejected where nothing was planted', () => {
    const j = e.judge(e.compileOrThrow(momentum), quiet, { trials: 5 });
    expect(j.verdict).toBe('rejected');
  });
  it('more attempts make the same result less convincing', () => {
    const p = e.compileOrThrow(momentum);
    const few = e.judge(p, quiet, { trials: 1, quick: true }).deflated;
    const many = e.judge(p, quiet, { trials: 1000, quick: true }).deflated;
    expect(many.observed).toBe(few.observed);
    expect(many.hurdle).toBeGreaterThan(few.hurdle);
    expect(many.probability).toBeLessThan(few.probability);
  });
  it('one failed core check is enough to reject', () => {
    const check = (status: e.Status, core = true): e.Check => ({
      id: 'x',
      title: 'X',
      question: '',
      finding: '',
      status,
      core,
    });
    expect(e.decide([check('pass'), check('fail')]).verdict).toBe('rejected');
    expect(e.decide([check('pass'), check('warn')]).verdict).toBe('inconclusive');
    expect(e.decide([check('pass'), check('skip'), check('fail', false)]).verdict).toBe('survives');
  });
  it('explains when there is too little data', () => {
    const short = e.slicePanel(quiet, 0, 200);
    expect(() => e.judge(e.compileOrThrow(momentum), short)).toThrow('too little data');
  });
});
