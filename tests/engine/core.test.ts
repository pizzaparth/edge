/** The Rust core against the TypeScript code it replaced. "Same" means the same bits. */
import * as fc from 'fast-check';
import { describe, expect, it } from 'vitest';
import * as b from '../../packages/engine/src/backtest/index.ts';
import { SOURCE_HASH } from '../../packages/engine/src/core/binary.ts';
import { core } from '../../packages/engine/src/core/core.ts';
import { type Panel, simulateEquities } from '../../packages/engine/src/data/index.ts';
import {
  compileOrThrow,
  DEFAULT_PORTFOLIO,
  evaluate,
  type PortfolioSpec,
} from '../../packages/engine/src/lang/index.ts';
import type { CrossOp, WindowOp } from '../../packages/engine/src/lang/ir.ts';
import { KERNELS } from '../../packages/engine/src/lang/kernels.ts';
import { Random } from '../../packages/engine/src/math/index.ts';
import { hashSources } from '../../scripts/core_hash.ts';
import { CROSS, WINDOW } from '../reference/kernels.ts';
import { simulate as referenceSimulate } from '../reference/simulate.ts';
import { buildTargets as referenceTargets } from '../reference/targets.ts';

const same = (a: ArrayLike<number>, z: ArrayLike<number>) => {
  expect(a.length).toBe(z.length);
  for (let i = 0; i < a.length; i++) {
    if (!Object.is(a[i], z[i])) expect.fail(`index ${i}: ${a[i]} against ${z[i]}`);
  }
};

it('was built from the current Rust sources', () => {
  expect(SOURCE_HASH, 'run "npm run build:core"').toBe(hashSources());
});

/** Values that provoke trouble: gaps, repeats, flat stretches, and very different sizes. */
function series(rng: Random, size: number): Float64Array {
  let level = 1;
  return Float64Array.from({ length: size }, () => {
    const roll = rng.uniform();
    if (roll < 0.01) return Number.NaN;
    if (roll < 0.03) level = 10 ** (4 * rng.uniform() - 2);
    if (roll < 0.2) return level;
    return roll < 0.3 ? Math.round(level * rng.normal()) : level * rng.normal();
  });
}

describe('kernels', () => {
  it.each(Object.keys(KERNELS) as (WindowOp | CrossOp)[])('%s', (op) => {
    fc.assert(
      fc.property(fc.integer({ min: 1, max: 1e9 }), fc.integer({ min: 2, max: 60 }), (seed, n) => {
        const rng = new Random(seed);
        const assets = 1 + rng.int(6);
        const t = 150 + rng.int(300);
        const x = series(rng, assets * t);
        const y = series(rng, assets * t);
        const want = new Float64Array(assets * t);
        if (op in CROSS) CROSS[op as CrossOp](want, x, assets, t);
        else WINDOW[op as WindowOp](want, x, y, assets, t, n);
        const got = core().scope((s) => {
          const out = s.space(assets * t);
          core().exports.edge_kernel(KERNELS[op], out, s.copy(x), s.copy(y), assets, t, n);
          return core()
            .view(out, assets * t)
            .slice();
        });
        same(got, want);
      }),
      { numRuns: 60 },
    );
  });
});

const stocks = simulateEquities({ seed: 17, assets: 14, years: 4 }).panel;
const { open: _, ...withoutOpen } = stocks.fields;
const closeOnly: Panel = {
  ...stocks,
  fields: withoutOpen,
  fresh: stocks.fresh.map((f, i) => (i % 41 === 3 ? 0 : f)),
};
const anySpec: fc.Arbitrary<PortfolioSpec> = fc.record({
  weights: fc.constantFrom('proportional', 'rank', 'equal'),
  neutral: fc.boolean(),
  longOnly: fc.boolean(),
  volatility: fc.constantFrom(null, 0.12),
  leverage: fc.constantFrom(1, 3),
  maxWeight: fc.constantFrom(0.15, 1),
  rebalance: fc.constantFrom('daily', 'weekly', 'monthly'),
  cost: fc.constantFrom(0, 0.001),
  impact: fc.constantFrom(0, 0.5),
  borrow: fc.constantFrom(0, 0.01),
  maxDrawdown: fc.constantFrom(null, 0.04),
});

it('position sizing and the fast simulator', () => {
  const signals = ['returns(close, 20)', '-zscore(close, 10)', 'sign(returns(close, 5))'].map((s) =>
    compileOrThrow(`signal ${s}`),
  );
  fc.assert(
    fc.property(anySpec, fc.constantFrom(...signals), fc.boolean(), (spec, program, open) => {
      const panel = open ? stocks : closeOnly;
      const signal = evaluate(program, panel);
      const want = referenceTargets(signal, panel, spec);
      const got = b.buildTargets(signal, panel, spec);
      expect(got.first).toBe(want.first);
      same(got.rebalance, want.rebalance);
      same(got.weights, want.weights);
      const old = referenceSimulate(want, panel, spec);
      const now = b.simulate(got, panel, spec);
      expect(now.start).toBe(old.start);
      same(now.returns, old.returns);
      same(now.gross, old.gross);
      same(now.turnover, old.turnover);
    }),
    { numRuns: 120 },
  );
});

it('releases its memory', () => {
  const program = compileOrThrow('signal zscore(returns(close, 20))');
  const run = () => {
    const targets = b.buildTargets(evaluate(program, stocks), stocks, DEFAULT_PORTFOLIO);
    b.runBacktest(targets, stocks, DEFAULT_PORTFOLIO);
    b.monteCarlo(b.simulate(targets, stocks, DEFAULT_PORTFOLIO).returns, { paths: 50 });
  };
  for (let i = 0; i < 5; i++) run();
  const before = core().exports.memory.buffer.byteLength;
  for (let i = 0; i < 200; i++) run();
  expect(core().exports.memory.buffer.byteLength).toBe(before);
});
