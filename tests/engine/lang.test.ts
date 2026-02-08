import * as fc from 'fast-check';
import { describe, expect, it } from 'vitest';
import {
  type AssetInput,
  buildPanel,
  type Panel,
  simulateEquities,
  slicePanel,
} from '../../packages/engine/src/data/index.ts';
import * as l from '../../packages/engine/src/lang/index.ts';
import { quantile, ranks, std } from '../../packages/engine/src/math/index.ts';

const panel = simulateEquities({ seed: 3, assets: 8, years: 1.6 }).panel;

/** A panel with holes, repeated values, and an asset that starts late. */
const rough: Panel = {
  ...panel,
  fields: Object.fromEntries(
    Object.entries(panel.fields).map(([name, data]) => [
      name,
      data.map((v, i) => {
        const d = i % panel.days.length;
        if (i < 60 || (i * 7919) % 211 === 0) return Number.NaN;
        return d % 50 > 44 ? Math.round(v) : v;
      }),
    ]),
  ),
};

const signal = (text: string) => l.compileOrThrow(`signal ${text}`);
const run = (text: string, p: Panel = panel, backend: 'wasm' | 'interpreter' = 'wasm') =>
  l.evaluate(signal(text), p, { backend });

const same = (a: Float64Array, b: Float64Array) => {
  expect(a.length).toBe(b.length);
  for (let i = 0; i < a.length; i++) {
    if (!Object.is(a[i], b[i])) expect.fail(`index ${i}: ${a[i]} against ${b[i]}`);
  }
};

/** Random expressions that are plain numbers. */
const window = fc.integer({ min: 2, max: 40 }).map(String);
const plain: fc.Arbitrary<string> = fc.letrec<{ e: string; test: string; p: string }>((tie) => ({
  p: fc.oneof(
    { withCrossShrink: true },
    fc.constantFrom('close', 'open', 'high', 'low'),
    fc
      .tuple(fc.constantFrom('mean', 'ema', 'highest', 'lowest', 'median'), tie('p'), window)
      .map(([f, x, n]) => `${f}(${x}, ${n})`),
    fc.tuple(tie('p'), window).map(([x, n]) => `lag(${x}, ${n})`),
  ),
  e: fc.oneof(
    { maxDepth: 4, withCrossShrink: true },
    fc.tuple(tie('p'), tie('p')).map(([a, b]) => `(${a} / ${b} - 1)`),
    fc.tuple(tie('p'), window).map(([a, n]) => `returns(${a}, ${n})`),
    fc
      .tuple(tie('e'), fc.constantFrom('+', '-', '*', '/'), tie('e'))
      .map(([a, o, b]) => `(${a} ${o} ${b})`),
    fc
      .tuple(
        fc.constantFrom(
          'abs',
          'sign',
          'tanh',
          'sqrt',
          'exp',
          'log',
          '-',
          'rank',
          'zscore',
          'demean',
          'std',
          'mean',
        ),
        tie('e'),
      )
      .map(([f, x]) => `${f}(${x})`),
    fc
      .tuple(
        fc.constantFrom('rank', 'zscore', 'std', 'mean', 'sum', 'slope', 'ema', 'lag', 'median'),
        tie('e'),
        window,
      )
      .map(([f, x, n]) => `${f}(${x}, ${n})`),
    fc
      .tuple(fc.constantFrom('corr', 'beta'), tie('e'), tie('e'), window)
      .map(([f, x, y, n]) => `${f}(${x}, ${y}, ${n} + 1)`),
    fc.tuple(tie('test'), tie('e'), tie('e')).map(([t, a, b]) => `if(${t}, ${a}, ${b})`),
    fc.tuple(tie('e'), fc.constantFrom('2', '3', '0.5', '-1')).map(([a, n]) => `(${a}) ^ ${n}`),
  ),
  test: fc.oneof(
    { maxDepth: 2 },
    fc
      .tuple(tie('e'), fc.constantFrom('<', '>', '<=', '>=', '==', '!='), tie('e'))
      .map(([a, o, b]) => `(${a} ${o} ${b})`),
    fc
      .tuple(tie('test'), fc.constantFrom('and', 'or'), tie('test'))
      .map(([a, o, b]) => `(${a} ${o} ${b})`),
    tie('test').map((t) => `(not ${t})`),
  ),
})).e;
const compiled = plain
  .map((text) => l.compile(`signal ${text}`).program)
  .filter((p): p is l.Program => p !== null);

describe('compiled programs', () => {
  it('agree with the interpreter bit for bit', () => {
    fc.assert(
      fc.property(compiled, fc.boolean(), (p, holes) => {
        const data = holes ? rough : panel;
        same(
          l.evaluate(p, data, { backend: 'wasm' }),
          l.evaluate(p, data, { backend: 'interpreter' }),
        );
      }),
      { numRuns: 400 },
    );
  });
  it('never change the past when the future is removed', () => {
    fc.assert(
      fc.property(compiled, fc.integer({ min: 50, max: 380 }), (p, cut) => {
        const full = l.evaluate(p, rough);
        const short = l.evaluate(p, slicePanel(rough, 0, cut));
        const t = rough.days.length;
        for (let a = 0; a < 8; a++) {
          same(full.slice(a * t, a * t + cut), short.slice(a * cut, (a + 1) * cut));
        }
      }),
      { numRuns: 200 },
    );
  });
  it('have all the history they need once the warm-up ends', () => {
    // Dropping the first days must not change anything after the warm-up, unless the program
    // uses an exponential average, which never fully forgets.
    fc.assert(
      fc.property(compiled, fc.integer({ min: 1, max: 60 }), (p, drop) => {
        if (p.nodes.some((n) => n.op === 'ts_ema')) return;
        const t = panel.days.length;
        const full = l.evaluate(p, panel);
        const late = l.evaluate(p, slicePanel(panel, drop, t));
        for (let d = p.warmup; d < t - drop; d++) {
          expect(Number.isNaN(late[d]!)).toBe(Number.isNaN(full[d + drop]!));
        }
        expect(full.subarray(0, Math.min(t, p.warmup)).every(Number.isNaN)).toBe(true);
      }),
      { numRuns: 200 },
    );
  });
  it('print back to source with the same meaning', () => {
    fc.assert(
      fc.property(plain, (text) => {
        const source = `signal ${text}`;
        const p = l.compile(source).program;
        if (!p) return;
        const again = l.compileOrThrow(l.printStrategy(l.parse(source)));
        expect(l.listing(again.nodes)).toEqual(l.listing(p.nodes));
      }),
      { numRuns: 300 },
    );
  });
});

describe('kernels match a direct calculation', () => {
  const t = panel.days.length;
  const r = Float64Array.from({ length: t }, (_, d) =>
    d ? panel.fields.close![d]! / panel.fields.close![d - 1]! - 1 : Number.NaN,
  );
  const v = Float64Array.from({ length: t }, (_, d) =>
    d ? panel.fields.open![d]! / panel.fields.open![d - 1]! - 1 : Number.NaN,
  );
  const sum = (x: Float64Array) => x.reduce((s, y) => s + y, 0);
  const cases: [string, (x: Float64Array, y: Float64Array) => number][] = [
    ['mean(R, 20)', (x) => sum(x) / 20],
    ['sum(R, 20)', sum],
    ['std(R, 20)', (x) => std(x)],
    ['highest(R, 20)', (x) => Math.max(...x)],
    ['lowest(R, 20)', (x) => Math.min(...x)],
    ['median(R, 20)', (x) => quantile(x, 0.5)],
    ['rank(R, 20)', (x) => (ranks(x)[19]! - 1) / 19],
    ['zscore(R, 20)', (x) => (x[19]! - sum(x) / 20) / std(x)],
    [
      'slope(R, 20)',
      (x) => sum(x.map((y, i) => (i - 9.5) * y)) / sum(x.map((_, i) => (i - 9.5) ** 2)),
    ],
    [
      'beta(R, V, 20)',
      (x, y) => {
        const my = sum(y) / 20;
        return sum(x.map((a, i) => a * (y[i]! - my))) / sum(y.map((b) => (b - my) ** 2));
      },
    ],
  ];
  it.each(cases)('%s', (text, direct) => {
    const out = run(text.replace('R', 'returns(close)').replace('V', 'returns(open)'));
    for (let d = 20; d < t; d++) {
      const want = direct(r.slice(d - 19, d + 1), v.slice(d - 19, d + 1));
      expect(Math.abs(out[d]! - want)).toBeLessThan(1e-11 * Math.max(1, Math.abs(want)));
    }
    expect(out[19]).toBeNaN();
    expect(out[20]).not.toBeNaN();
  });
  it('ranks across assets', () => {
    const out = run('rank(returns(close, 5))');
    const day = Array.from({ length: 8 }, (_, a) => out[a * t + 100]!).sort((a, b) => a - b);
    day.forEach((x, i) => {
      expect(x).toBeCloseTo(i / 7, 12);
    });
  });
});

describe('optimiser', () => {
  it('computes a shared part once and fuses arithmetic into one loop', () => {
    const p = l.compileOrThrow(
      'let r = close / lag(close, 20) - 1\nsignal (close / lag(close, 20) - 1) / std(r, 60) + r * 0 + r * 1',
    );
    expect(p.nodes.filter((n) => n.op === 'lag')).toHaveLength(1);
    expect(p.operations.after).toBeLessThan(p.operations.before);
    expect(l.wasmStats(p, panel)).toMatchObject({ loops: 2 });
  });
  it('folds constants and joins lags', () => {
    const p = signal('lag(lag(close, 3), 4) / close * (2 * 3 - 5)');
    expect(l.listing(p.nodes)).toEqual(['%0 = field close', '%1 = lag %0, 7', '%2 = div %1, %0']);
    expect(p.warmup).toBe(7);
  });
});

describe('messages', () => {
  const first = (source: string) => l.compile(source).diagnostics[0]!;
  it.each([
    ['signal lag(close, -1) / close', 'This looks 1 day into the future.', 1, 19],
    ['signal close + volume', 'Cannot add a price and a volume.', 1, 8],
    ['signal close', 'The signal is a price, so assets cannot be compared.', 1, 8],
    ['signal log(close)', 'log needs a plain number, and this is a price.', 1, 12],
    ['signal clsoe / open', '"clsoe" is not defined.', 1, 8],
    ['let a = 1\nsignal zscroe(returns(close))', 'There is no function called "zscroe".', 2, 8],
    ['signal mean(close, volume)', 'The number of days must be fixed.', 1, 20],
    ['signal mean(close, 2.5) / close', 'The number of days must be a whole number.', 1, 20],
    ['let x = 2', 'This strategy has no signal.', 1, 9],
    ['x = 3', 'A line cannot start with "x".', 1, 1],
    [
      'signal (close / open',
      'Expected ")" to close the bracket, found the end of the line.',
      1,
      21,
    ],
    ['signal close / open open', 'Did not expect "open" here.', 1, 21],
    ['signal close > open', 'This is true or false', 1, 8],
    ['signal 1 < close / open < 3', 'Comparisons cannot be chained.', 1, 25],
    [
      'signal returns(close)\nportfolio {\n  volatilty 10%\n}',
      '"volatilty" is not a portfolio setting.',
      3,
      3,
    ],
    ['signal returns(close)\nportfolio { cost 60% }', '60% is outside the allowed range', 2, 18],
    ['strategy "open', 'This text has no closing quote.', 1, 10],
    ['signal close / 0', 'This divides by zero.', 1, 16],
    ['signal 3', 'The signal is the same number every day.', 1, 8],
  ])('%s', (source, message, line, column) => {
    const d = first(source);
    expect(d.message).toContain(message);
    expect([d.line, d.column]).toEqual([line, column]);
  });
  it('suggests the likely word', () => {
    expect(first('signal clsoe / open').hint).toBe('Did you mean "close"?');
    expect(first('signl returns(close)').hint).toBe('Did you mean "signal"?');
  });
  it('reports every bad line once, without follow-on errors', () => {
    const { diagnostics } = l.compile('let a = foo\nlet b = close + volume\nsignal a / b');
    expect(diagnostics.map((d) => d.line)).toEqual([1, 2]);
  });
  it('warns about unused names and price levels across assets', () => {
    const { program, diagnostics } = l.compile('let a = returns(close)\nsignal zscore(close)');
    expect(program).not.toBeNull();
    expect(diagnostics.map((d) => d.severity)).toEqual(['warning', 'warning']);
  });
  it('says which columns a dataset has', () => {
    const d = l.compile('signal close / open', { close: 'price' }).diagnostics[0]!;
    expect(d.message).toBe('This dataset has no open.');
  });
});

describe('strategies', () => {
  const source = `# trend
strategy "Trend"
because "It keeps going."
universe equity
let trend = close / lag(close, 25%
  * 4 * 60) - 1
signal trend
  / std(returns(close), 20)
portfolio {
  weights rank
  neutral yes
  volatility 10%
  max_weight 25%
  rebalance monthly
  cost 2bps
}`;
  it('reads every section, and line breaks inside expressions', () => {
    const p = l.compileOrThrow(source);
    expect(p.ast).toMatchObject({ name: 'Trend', hypothesis: 'It keeps going.' });
    expect(p.warmup).toBe(60);
    expect(p.portfolio).toMatchObject({
      weights: 'rank',
      neutral: true,
      volatility: 0.1,
      leverage: 4,
      maxWeight: 0.25,
      rebalance: 'monthly',
      cost: 0.0002,
    });
  });
  it('round-trips through the printer', () => {
    const text = l.printStrategy(l.parse(source));
    expect(l.printStrategy(l.parse(text))).toBe(text);
  });
  it('explains itself in words', () => {
    expect(l.explain(l.inline(l.parse(source)))).toContain('the return of the closing price over');
  });
  it('limits the universe and refuses an empty one', () => {
    const p = l.compileOrThrow('universe fx\nsignal returns(close)');
    expect(() => l.universeOf(p, panel)).toThrow('no assets of class fx');
  });
  it('works on columns from a file', () => {
    const input: AssetInput = {
      symbol: 'A',
      observations: [1, 2, 3].map((v) => ({ day: v, values: { close: v, score: v * 10 } })),
    };
    const p = buildPanel([input], { id: 'x', name: 'x', source: 'import' }).panel;
    const program = l.compileOrThrow('signal score - lag(score, 1)', p.units);
    expect(Array.from(l.evaluate(program, p))).toEqual([Number.NaN, 10, 10]);
  });
});
