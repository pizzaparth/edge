import { describe, expect, it } from 'vitest';
import * as e from '../../packages/engine/src/index.ts';

const { Random } = e.math;
const small = e.simulateEquities({ seed: 31, assets: 15, years: 7 }).panel;

describe('strategy search', () => {
  it('repeats exactly for a seed and counts every attempt once', () => {
    const run = () => e.runSearch(small, { budget: 150, population: 30, seed: 9 });
    const a = run();
    expect(a.trials).toEqual(run().trials);
    expect(a.trials).toHaveLength(150);
    expect(a.history).toHaveLength(150);
    expect(new Set(a.trials.map((t) => t.signal)).size).toBe(150);
  });
  it('is not affected by the locked data', () => {
    const locked = e.lockedStart(small);
    const t = small.days.length;
    const altered: e.Panel = {
      ...small,
      fields: Object.fromEntries(
        Object.entries(small.fields).map(([k, v]) => [
          k,
          v.map((x, i) => (i % t >= locked ? x * 1.7 : x)),
        ]),
      ),
    };
    const options = { budget: 120, population: 30, seed: 3 };
    expect(e.runSearch(small, options).trials).toEqual(e.runSearch(altered, options).trials);
  });
  it('writes candidates that compile and give the same result', () => {
    const r = e.runSearch(small, { budget: 100, population: 30, seed: 5 });
    for (const trial of r.finalists) {
      const p = e.compileOrThrow(e.trialSource(trial, r.portfolio));
      const panel = e.slicePanel(small, 0, r.locked);
      const s = e.simulate(
        e.buildTargets(e.evaluate(p, panel), panel, p.portfolio),
        panel,
        p.portfolio,
      );
      expect(e.sharpe(s.returns.subarray(260))).toBeCloseTo(trial.sharpe, 8);
    }
  });
  it('recovers a planted signal, and the referee lets it through', () => {
    const panel = e.simulateEquities({
      seed: 8,
      assets: 60,
      years: 12,
      signal: 'reversal',
      strength: 0.06,
    }).panel;
    const r = e.runSearch(panel, { budget: 200, population: 40, seed: 2 });
    const best = r.finalists[0]!;
    const j = e.judge(e.compileOrThrow(e.trialSource(best, r.portfolio)), panel, {
      trials: r.trials.length,
      history: r.history,
      quick: true,
    });
    expect(j.verdict).toBe('survives');
    // The best strategy should follow the planted rule: buy recent losers against their peers.
    const rule = e.compileOrThrow(
      'signal -demean(returns(close, 5))\nportfolio {\nvolatility 10%\n}',
    );
    const s = e.simulate(
      e.buildTargets(e.evaluate(rule, panel), panel, rule.portfolio),
      panel,
      rule.portfolio,
    );
    const found = Float64Array.from(j.backtest.returns.subarray(300));
    expect(e.math.correlation(found, s.returns.subarray(300))).toBeGreaterThan(0.5);
  });
});

describe('symbolic regression', () => {
  const rng = new Random(4);
  const x = Array.from({ length: 600 }, () => rng.normal());
  const z = Array.from({ length: 600 }, () => rng.normal());
  it('finds a nonlinear formula', () => {
    const y = x.map((v, i) => 2 * v * z[i]! + 1 + 0.1 * rng.normal());
    const front = e.symbolicRegression({ x, z }, y, { generations: 12, seed: 1 });
    expect(front.at(-1)!.test).toBeGreaterThan(0.98);
    expect(front.find((f) => f.size === 3)!.test).toBeGreaterThan(0.98);
  });
  it('finds nothing useful in noise', () => {
    const y = x.map(() => rng.normal());
    const front = e.symbolicRegression({ x, z }, y, { generations: 10, seed: 1 });
    expect(front.at(-1)!.test).toBeLessThan(0.02);
  });
});

/** Three assets: B follows A over the long run, and C is on its own. */
const linked = (() => {
  const rng = new Random(12);
  const n = 1800;
  const gap = e.math.ornsteinUhlenbeck(new Random(5), n, { speed: 25, level: 0, volatility: 0.35 });
  const symbols: Record<string, number[]> = { A: [], B: [], C: [] };
  let a = 4;
  let c = 4;
  for (let i = 0; i < n; i++) {
    a += 0.01 * rng.normal();
    c += 0.01 * rng.normal();
    symbols.A!.push(Math.exp(a));
    symbols.B!.push(Math.exp(0.8 * a + 0.5 + gap[i]!));
    symbols.C!.push(Math.exp(c));
  }
  return e.buildPanel(
    Object.entries(symbols).map(([symbol, v]) => ({
      symbol,
      class: 'fx' as const,
      observations: v.map((close, i) => ({ day: 12000 + i, values: { close } })),
    })),
    { id: 'linked', name: 'linked', source: 'import' },
  ).panel;
})();

describe('pairs', () => {
  it('finds the pair that moves together and its hedge ratio', () => {
    const [best, ...others] = e.scanPairs(linked);
    expect([best!.a, best!.b]).toEqual(['A', 'B']);
    expect(best!.adjusted).toBeLessThan(0.01);
    for (const o of others) expect(o.adjusted).toBeGreaterThan(0.05);
  });
  it('trades it at a profit, without looking ahead', () => {
    const full = e.tradePair(linked, 'B', 'A', { window: 120 });
    expect(full.metrics.sharpe).toBeGreaterThan(1);
    const short = e.tradePair(e.slicePanel(linked, 0, 900), 'B', 'A', { window: 120 });
    expect(Array.from(short.returns)).toEqual(Array.from(full.returns.subarray(0, 900)));
  });
});

describe('relationship scans', () => {
  it('see one asset leading another', () => {
    const rng = new Random(3);
    let a = 100;
    let b = 100;
    let last = 0;
    const rows = Array.from({ length: 900 }, (_, i) => {
      const r = 0.01 * rng.normal();
      a *= 1 + r;
      b *= 1 + 0.5 * last + 0.008 * rng.normal();
      last = r;
      return [i, a, b] as const;
    });
    const panel = e.buildPanel(
      ['LEAD', 'LAG'].map((symbol, k) => ({
        symbol,
        observations: rows.map((r) => ({ day: 15000 + r[0], values: { close: r[k + 1]! } })),
      })),
      { id: 'x', name: 'x', source: 'import' },
    ).panel;
    const [first, second] = e.leadLag(panel);
    expect([first!.leader, first!.follower]).toEqual(['LEAD', 'LAG']);
    expect(first!.adjusted).toBeLessThan(1e-6);
    expect(second!.adjusted).toBeGreaterThan(0.01);
  });
  it('report nothing on a market without a signal, and the signal when there is one', () => {
    const none = e.scanFeatures(e.simulateEquities({ seed: 6, assets: 40, years: 8 }).panel);
    expect(none.filter((f) => f.adjusted < 0.05).length).toBeLessThanOrEqual(1);
    const planted = e.simulateEquities({
      seed: 6,
      assets: 60,
      years: 12,
      signal: 'momentum',
      strength: 0.08,
    }).panel;
    const model = e.factorModel(planted);
    expect(model.premiums.find((p) => p.key === 'ret126')!.t).toBeGreaterThan(2);
    expect(model.components.explained[0]).toBeGreaterThan(0.1);
  });
});
