import { createHash } from 'node:crypto';
import { readFileSync } from 'node:fs';
import * as fc from 'fast-check';
import { describe, expect, it } from 'vitest';
import * as d from '../../packages/engine/src/data/index.ts';

const day = d.toDay;
const closes = (from: string, values: number[]) =>
  values.map((close, i) => ({ day: day(from) + i, values: { close } }));

describe('calendar', () => {
  it('knows the published NYSE holidays', () => {
    expect(d.nyseHolidays(2024).map(d.fromDay)).toEqual([
      '2024-01-01',
      '2024-01-15',
      '2024-02-19',
      '2024-03-29',
      '2024-05-27',
      '2024-06-19',
      '2024-07-04',
      '2024-09-02',
      '2024-11-28',
      '2024-12-25',
    ]);
    // New Year's Day 2022 fell on a Saturday and was not moved.
    expect(d.nyseHolidays(2022).map(d.fromDay)).not.toContain('2021-12-31');
    expect(d.sessions('nyse', day('2023-01-01'), day('2023-12-31')).length).toBe(250);
    expect(d.sessions('nyse', day('2024-01-01'), day('2024-12-31')).length).toBe(252);
  });
  it('recognises which calendar a dataset follows', () => {
    const days = d.sessions('nyse', day('2015-01-01'), day('2019-12-31'));
    expect(d.matchCalendar(days)).toEqual({ calendar: 'nyse', missing: [], unexpected: [] });
    const missing = d.matchCalendar(days.filter((_, i) => i !== 100));
    expect(missing.missing).toEqual([days[100]]);
    expect(d.matchCalendar(d.sessions('always', 0, 400)).calendar).toBe('always');
  });
});

describe('corporate actions', () => {
  const build = (values: number[], actions: d.AssetInput['actions']) =>
    d.buildPanel([{ symbol: 'A', observations: closes('2024-01-01', values), actions: actions! }], {
      id: 'x',
      name: 'x',
      source: 'import',
    }).panel;

  it('a split leaves returns unchanged', () => {
    const plain = build([100, 110, 121, 133.1], []);
    const split = build(
      [100, 110, 60.5, 66.55],
      [{ day: day('2024-01-03'), kind: 'split', value: 2 }],
    );
    const a = d.returnsOf(d.series(plain, 0)).slice(1);
    const b = d.returnsOf(d.series(split, 0)).slice(1);
    a.forEach((v, i) => {
      expect(b[i]).toBeCloseTo(v, 12);
    });
    expect(split.raw!.close![2]).toBe(60.5);
  });
  it('a dividend counts as return', () => {
    const p = build([100, 98], [{ day: day('2024-01-02'), kind: 'dividend', value: 2 }]);
    expect(d.returnsOf(d.series(p, 0))[1]).toBeCloseTo(0, 12);
  });
  it('a later split never changes an earlier price', () => {
    const prices = [100, 110, 60, 61, 62];
    const split = [{ day: day('2024-01-03'), kind: 'split' as const, value: 2 }];
    expect(d.series(build(prices, split), 0).slice(0, 2)).toEqual(
      d.series(build(prices, []), 0).slice(0, 2),
    );
  });
});

describe('gaps and bad prices', () => {
  const two = (values: number[]) =>
    d.buildPanel(
      [
        {
          symbol: 'A',
          observations: closes('2024-01-01', [1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12]),
        },
        {
          symbol: 'B',
          observations: closes('2024-01-01', values).filter(
            (o) => o.values.close === o.values.close,
          ),
        },
      ],
      { id: 'x', name: 'x', source: 'import', maxFill: 3 },
    );
  const x = Number.NaN;
  it('fills up to the limit and marks the filled days as not tradable', () => {
    const { panel, issues } = two([5, 6, x, x, x, x, x, 7, 8, 9, 9, 9]);
    expect(Array.from(d.series(panel, 1)).slice(0, 8)).toEqual([5, 6, 6, 6, 6, x, x, 7]);
    expect(Array.from(panel.fresh.slice(12, 20))).toEqual([1, 1, 0, 0, 0, 0, 0, 1]);
    expect(issues.map((i) => [i.kind, i.count])).toEqual([
      ['filled', 3],
      ['gap', 2],
    ]);
  });
  it('never fills before the first price', () => {
    expect(d.series(two([x, x, 5, 5, 5, 5, 5, 5, 5, 5, 5, 5]).panel, 1)[1]).toBeNaN();
  });
  it('treats a negative price as missing and says so', () => {
    const { issues } = two([5, 6, -37, 7, 7, 7, 7, 7, 7, 7, 7, 7]);
    expect(issues[0]).toMatchObject({ asset: 'B', kind: 'non-positive', count: 1 });
  });
});

describe('point in time', () => {
  it('returns what was known, not what was revised later', () => {
    const p = new d.PointInTime();
    p.add({ effective: 10, known: 15, value: 1 });
    p.add({ effective: 10, known: 40, value: 2 });
    p.add({ effective: 20, known: 25, value: 3 });
    expect(p.latest(14)).toBeUndefined();
    expect(p.latest(15)).toBe(1);
    expect(p.latest(30)).toBe(3);
    expect(p.asOf(30)).toEqual(
      new Map([
        [10, 1],
        [20, 3],
      ]),
    );
    expect(p.asOf(40).get(10)).toBe(2);
    expect(() => p.add({ effective: 5, known: 4, value: 0 })).toThrow('before its date');
  });
  it('never returns a value from the future, for any set of revisions', () => {
    const row = fc.record({ effective: fc.nat(50), lag: fc.nat(30), value: fc.integer() });
    fc.assert(
      fc.property(fc.array(row, { maxLength: 30 }), fc.nat(80), (rows, today) => {
        const all = new d.PointInTime();
        const past = new d.PointInTime();
        for (const r of rows) {
          const v = { effective: r.effective, known: r.effective + r.lag, value: r.value };
          all.add(v);
          if (v.known <= today) past.add(v);
        }
        expect(all.asOf(today)).toEqual(past.asOf(today));
        expect(all.latest(today)).toBe(past.latest(today));
      }),
    );
  });
});

describe('CSV import', () => {
  const load = (text: string) => d.importCsv(text, { name: 'mine' });
  it('reads a wide file of closing prices', () => {
    const { panel } = load('Date,AAA,BBB\n2024-01-02,1,10\n2024-01-03,2,\n2024-01-04,3,12\n');
    expect(panel.assets.map((a) => a.symbol)).toEqual(['AAA', 'BBB']);
    expect(Array.from(panel.fields.close!)).toEqual([1, 2, 3, 10, 10, 12]);
  });
  it('reads long OHLCV rows with quotes, classes, and splits', () => {
    const { panel } = load(
      'timestamp,ticker,open,high,low,close,volume,class,split\r\n' +
        '2024-01-02T16:00:00-05:00,"A,B",10,11,9,10,100,equity,\r\n' +
        '2024-01-03T16:00:00-05:00,"A,B",5,6,4,5.5,300,equity,2\r\n',
    );
    expect(panel.assets[0]).toMatchObject({ symbol: 'A,B', class: 'equity' });
    expect(panel.fields.close![1]).toBeCloseTo(11);
    expect(panel.fields.volume![1]).toBe(150);
  });
  it('places late-published values on the day they became known', () => {
    const { panel } = load(
      'date,symbol,close,earnings,known\n' +
        '2024-01-02,A,10,1.5,2024-01-04\n' +
        '2024-01-03,A,10,,\n2024-01-04,A,10,,\n2024-01-05,A,10,,\n',
    );
    expect(Array.from(panel.fields.earnings!)).toEqual([Number.NaN, Number.NaN, 1.5, 1.5]);
  });
  it.each([
    ['a,b\n1,2\n3,4', 'No date column'],
    ['date,A\n01/02/2024,1\n01/03/2024,2', 'Line 2: "01/02/2024" is not a date'],
    ['date,A\n2024-02-30,1\n2024-03-01,2', 'Line 2: "2024-02-30" is not a date'],
    ['date,A\n2024-01-01,1\n2024-01-01,2', 'Line 3: this date appears twice'],
    ['date,A\n2024-01-01,1\n2024-01-02,abc', 'Line 3: A is "abc"'],
    ['date,symbol,close\n2024-01-01,A,1\n2024-01-01,A,2', 'Line 3: A has this date twice'],
  ])('explains what is wrong with %j', (text, message) => {
    expect(() => load(text)).toThrow(message);
  });
});

describe('bundled and simulated data', () => {
  const csv = readFileSync(new URL('../../data/macro/macro.csv', import.meta.url), 'utf8');
  const { panel, issues } = d.loadMacro(csv);
  it('loads the macro dataset', () => {
    expect(panel.assets).toHaveLength(20);
    expect(d.fromDay(panel.days[0]!)).toBe('1999-01-04');
    expect(issues).toContainEqual(
      expect.objectContaining({ asset: 'WTI', kind: 'non-positive', count: 1 }),
    );
  });
  it('prices a bond at par when the coupon equals the yield', () => {
    expect(d.bondPrice(0.04, 0.04, 10)).toBeCloseTo(1, 12);
    expect(d.bondPrice(0.04, 0.05, 10)).toBeCloseTo(0.92205, 4);
  });
  it('repeats exactly for a seed, and includes failures', () => {
    const a = d.simulateEquities({ seed: 5, assets: 30, years: 6 }).panel;
    const b = d.simulateEquities({ seed: 5, assets: 30, years: 6 }).panel;
    expect(d.hashPanel(a)).toBe(d.hashPanel(b));
    const c = d.simulateEquities({ seed: 6, assets: 30, years: 6 }).panel;
    expect(d.hashPanel(a)).not.toBe(d.hashPanel(c));
    expect(a.actions.some((x) => x.kind === 'split')).toBe(true);
    const failed = [1, 2, 3].some((seed) =>
      d.simulateEquities({ seed, years: 6 }).panel.assets.some((x) => x.delisted !== undefined),
    );
    expect(failed).toBe(true);
  });
  it('warns when a stock dataset contains no failures', () => {
    const p = d.simulateEquities({ seed: 5, assets: 30, years: 6 }).panel;
    const alive = d.selectAssets(p, (a) => a.delisted === undefined);
    expect(d.inspect(alive).survivorship.warning).toContain('Failed companies');
  });
});

it('SHA-256 matches Node', () => {
  fc.assert(
    fc.property(fc.uint8Array({ maxLength: 300 }), (bytes) => {
      expect(d.sha256(bytes)).toBe(createHash('sha256').update(bytes).digest('hex'));
    }),
  );
});
