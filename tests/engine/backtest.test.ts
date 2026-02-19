import * as fc from 'fast-check';
import { describe, expect, it } from 'vitest';
import * as b from '../../packages/engine/src/backtest/index.ts';
import { buildPanel, type Panel, simulateEquities } from '../../packages/engine/src/data/index.ts';
import {
  compileOrThrow,
  DEFAULT_PORTFOLIO,
  evaluate,
  type PortfolioSpec,
} from '../../packages/engine/src/lang/index.ts';
import { correlation, Random } from '../../packages/engine/src/math/index.ts';

const stocks = simulateEquities({ seed: 11, assets: 12, years: 5 }).panel;
/** The same market without splits and dividends, so both simulators see the same prices. */
const { raw: _, ...rest } = stocks;
const clean: Panel = { ...rest, actions: [] };
const { open: __, ...noOpen } = clean.fields;
const closeOnly: Panel = {
  ...clean,
  fields: noOpen,
  fresh: clean.fresh.map((f, i) => (i % 37 === 5 ? 0 : f)),
};
const spec = (s: Partial<PortfolioSpec> = {}): PortfolioSpec => ({ ...DEFAULT_PORTFOLIO, ...s });
const signal = (p: Panel) => evaluate(compileOrThrow('signal close / lag(close, 20) - 1'), p);
const both = (p: Panel, s: PortfolioSpec) => {
  const targets = b.buildTargets(signal(p), p, s);
  return { fast: b.simulate(targets, p, s), full: b.runBacktest(targets, p, s) };
};

const anySpec: fc.Arbitrary<PortfolioSpec> = fc.record({
  weights: fc.constantFrom('proportional', 'rank', 'equal'),
  neutral: fc.boolean(),
  longOnly: fc.boolean(),
  volatility: fc.constantFrom(null, 0.1),
  leverage: fc.constantFrom(1, 3),
  maxWeight: fc.constantFrom(0.2, 1),
  rebalance: fc.constantFrom('daily', 'weekly', 'monthly'),
  cost: fc.constantFrom(0, 0.001),
  impact: fc.constantFrom(0, 0.5),
  borrow: fc.constantFrom(0, 0.01),
  maxDrawdown: fc.constantFrom(null, 0.05),
});

describe('the two simulators', () => {
  it('give the same returns under every setting', () => {
    fc.assert(
      fc.property(anySpec, fc.boolean(), (s, withOpen) => {
        const { fast, full } = both(withOpen ? clean : closeOnly, s);
        expect(fast.start).toBe(full.start);
        for (let d = 0; d < fast.returns.length; d++) {
          expect(Math.abs(fast.returns[d]! - full.returns[d]!)).toBeLessThan(1e-10);
          expect(Math.abs(fast.gross[d]! - full.gross[d]!)).toBeLessThan(1e-10);
          expect(Math.abs(fast.turnover[d]! - full.turnover[d]!)).toBeLessThan(1e-9);
        }
      }),
      { numRuns: 60 },
    );
  });
  it('stay close when splits and dividends are paid in cash', () => {
    expect(stocks.actions.length).toBeGreaterThan(20);
    const { fast, full } = both(stocks, spec());
    expect(correlation(fast.returns, full.returns)).toBeGreaterThan(0.9999);
    expect(full.dividends).not.toBe(0);
  });
});

describe('accounting', () => {
  it('equity equals cash plus positions, and profits add up', () => {
    fc.assert(
      fc.property(anySpec, (s) => {
        const r = both(stocks, s).full;
        const total = r.profit.reduce((a, x) => a + x, 0);
        expect(Math.abs(r.equity.at(-1)! - 1 - total)).toBeLessThan(1e-9);
        const compounded = r.returns.reduce((e, x) => e * (1 + x), 1);
        expect(Math.abs(r.equity.at(-1)! - compounded)).toBeLessThan(1e-9);
      }),
      { numRuns: 40 },
    );
  });
  it('a hand-worked example', () => {
    const p = buildPanel(
      [
        {
          symbol: 'A',
          observations: [100, 100, 110, 121].map((close, i) => ({
            day: 19000 + i,
            values: { close },
          })),
        },
      ],
      { id: 'x', name: 'x', source: 'import' },
    ).panel;
    const s = spec({ rebalance: 'daily', cost: 0.01 });
    const targets = b.buildTargets(Float64Array.of(1, 1, 1, 1), p, s);
    const r = b.runBacktest(targets, p, s);
    // Decide on day 0, buy at the close of day 1 and pay 1%, then earn 10%.
    expect(r.returns[0]).toBe(0);
    expect(r.returns[1]).toBeCloseTo(-0.01, 12);
    // Day 2: 1.0 invested against 0.99 of equity earns 0.1, then a small trade back to 100%.
    const equity = 0.99 + 0.1;
    expect(r.equity[2]).toBeCloseTo(equity - 0.01 * (1.1 - equity), 12);
    expect(r.trades[0]).toMatchObject({ day: 1, shares: 10_000, price: 100, cost: 10_000 });
  });
  it('applies splits to shares and pays dividends in cash', () => {
    const l = new b.Ledger(1, 1000);
    l.mark(0, 100);
    l.trade({ day: 0, asset: 0, shares: 10, price: 100, cost: 0, delay: 1 });
    l.split(0, 4);
    expect(l.shares[0]).toBe(40);
    expect(l.equity()).toBe(1000);
    l.dividend(0, 0.5);
    expect(l.cash).toBe(20);
  });
});

describe('orders', () => {
  it('never fill on the day of the signal', () => {
    const r = both(stocks, spec({ rebalance: 'daily' })).full;
    expect(Math.min(...r.trades.map((x) => x.delay))).toBe(1);
  });
  it('wait when no price was quoted', () => {
    const r = both(closeOnly, spec({ rebalance: 'daily' })).full;
    for (const x of r.trades)
      expect(closeOnly.fresh[x.asset * closeOnly.days.length + x.day]).toBe(1);
    expect(both(closeOnly, spec({ rebalance: 'monthly' })).full.delayed).toBeGreaterThan(0);
  });
  it('close positions in delisted companies', () => {
    const p = [1, 2, 3, 4, 5]
      .map((seed) => simulateEquities({ seed, assets: 40, years: 5 }).panel)
      .find((x) => x.assets.some((a) => a.delisted !== undefined))!;
    const r = both(p, spec({ weights: 'equal' })).full;
    const t = p.days.length;
    p.assets.forEach((a, i) => {
      if (a.delisted !== undefined && a.delisted + 1 < t)
        expect(r.weights[i * t + a.delisted + 1]).toBe(0);
    });
    expect(r.equity.every(Number.isFinite)).toBe(true);
  });
  it('respect the limits when targets are set', () => {
    const s = spec({ volatility: 0.15, leverage: 2, maxWeight: 0.3 });
    const { weights } = b.buildTargets(signal(clean), clean, s);
    const t = clean.days.length;
    for (let d = 0; d < t; d++) {
      let gross = 0;
      for (let a = 0; a < 12; a++) {
        const w = Math.abs(weights[a * t + d]!);
        expect(w).toBeLessThanOrEqual(0.3 + 1e-12);
        gross += w;
      }
      expect(gross).toBeLessThanOrEqual(2 + 1e-12);
    }
  });
  it('reach the volatility target on average', () => {
    const s = spec({ volatility: 0.1, leverage: 10, maxWeight: 10 });
    const r = both(clean, s).full;
    expect(b.measure(r.returns.subarray(r.start)).volatility).toBeCloseTo(0.1, 1);
  });
  it('stop trading after the drawdown limit', () => {
    const s = spec({ maxDrawdown: 0.05, cost: 0.002, rebalance: 'daily' });
    const r = both(clean, s).full;
    expect(r.stops.length).toBeGreaterThan(0);
    expect(r.grossExposure[r.stops[0]! + 3]).toBe(0);
  });
});

it('events run in time order, then phase order, then arrival order', () => {
  const q = new b.EventQueue();
  const phases = ['signal', 'fill', 'open', 'actions', 'close', 'risk'] as const;
  for (const day of [3, 1, 2]) for (const phase of phases) q.push({ day, phase });
  const seen: string[] = [];
  for (let e = q.pop(); e; e = q.pop()) seen.push(`${e.day}${e.phase}`);
  expect(seen.slice(0, 6)).toEqual(['1actions', '1open', '1close', '1fill', '1risk', '1signal']);
  expect(seen).toHaveLength(18);
});

describe('metrics', () => {
  it('match a direct calculation', () => {
    const r = [0.01, -0.02, 0.03, 0, -0.01];
    const m = b.measure(r);
    expect(m.total).toBeCloseTo(1.01 * 0.98 * 1.03 * 0.99 - 1, 12);
    expect(m.maxDrawdown).toBeCloseTo(-0.02, 12);
    expect(m.hitRate).toBe(0.5);
    const mean = 0.002;
    const sd = Math.sqrt(r.reduce((s, x) => s + (x - mean) ** 2, 0) / 4);
    expect(m.sharpe).toBeCloseTo((mean / sd) * Math.sqrt(252), 10);
    expect(m.t).toBeCloseTo((mean / sd) * Math.sqrt(5), 10);
  });
  it('compound each calendar year', () => {
    const years = b.yearlyReturns([0.1, 0.1, -0.5], [0, 364, 365]);
    expect(years[0]!.year).toBe(1970);
    expect(years[0]!.value).toBeCloseTo(0.21, 12);
    expect(years[1]).toEqual({ year: 1971, value: -0.5 });
  });
});

describe('splits and resampling', () => {
  it('walk-forward tests always follow their training data', () => {
    const folds = b.walkForwardFolds(1000, { train: 300, test: 100, gap: 5 });
    expect(folds).toHaveLength(7);
    for (const f of folds) expect(f.testFrom - f.trainTo).toBe(5);
    expect(folds.at(-1)!.testTo).toBe(1000);
  });
  it('walk-forward selection does not see the test period', () => {
    const a = Float64Array.from(
      { length: 400 },
      (_, i) => (i < 200 ? 0.01 : -0.01) + (i % 2) * 0.001,
    );
    const c = a.map((v) => -v);
    const w = b.walkForward([a, c], { train: 200, test: 200 });
    expect(w.folds[0]!.chosen).toBe(0);
    expect(w.folds[0]!.testSharpe).toBeLessThan(0);
  });
  it('purged splits leave a gap on both sides', () => {
    const splits = b.purgedSplits(600, { groups: 6, testGroups: 2, purge: 10, embargo: 20 });
    expect(splits).toHaveLength(15);
    for (const { train, test } of splits) {
      for (const [a, z] of test) {
        for (const [from, to] of train) expect(to <= a - 10 || from >= z + 20).toBe(true);
      }
    }
  });
  it('bootstrap intervals cover the observed Sharpe ratio', () => {
    const r = new Random(2);
    const x = Float64Array.from({ length: 1500 }, () => 0.0005 + 0.01 * r.normal());
    const m = b.monteCarlo(x, { paths: 500 });
    const s = b.sharpe(x);
    expect(m.sharpe.low).toBeLessThan(s);
    expect(m.sharpe.high).toBeGreaterThan(s);
    // The standard error of a yearly Sharpe ratio is close to 1 / sqrt(years).
    expect((m.sharpe.high - m.sharpe.low) / 3.92).toBeCloseTo(1 / Math.sqrt(1500 / 252), 1);
  });
});
