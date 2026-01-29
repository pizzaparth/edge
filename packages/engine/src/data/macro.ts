/** The bundled macro dataset: currencies, energy, and Treasury bonds. */
import { type AssetInput, type BuildResult, buildPanel } from './build.ts';
import { parseCsv } from './csv.ts';
import { type AssetClass, toDay } from './panel.ts';

const ASSETS: Record<string, [string, AssetClass]> = {
  EURUSD: ['Euro', 'fx'],
  JPYUSD: ['Japanese yen', 'fx'],
  GBPUSD: ['British pound', 'fx'],
  CHFUSD: ['Swiss franc', 'fx'],
  AUDUSD: ['Australian dollar', 'fx'],
  CADUSD: ['Canadian dollar', 'fx'],
  NZDUSD: ['New Zealand dollar', 'fx'],
  SEKUSD: ['Swedish krona', 'fx'],
  NOKUSD: ['Norwegian krone', 'fx'],
  ZARUSD: ['South African rand', 'fx'],
  SGDUSD: ['Singapore dollar', 'fx'],
  KRWUSD: ['South Korean won', 'fx'],
  WTI: ['Crude oil, WTI', 'commodity'],
  BRENT: ['Crude oil, Brent', 'commodity'],
  GASOLINE: ['Gasoline, New York', 'commodity'],
  HEATING: ['Heating oil, New York', 'commodity'],
};
const BONDS: Record<string, [string, string, number]> = {
  Y2: ['UST2Y', 'US Treasury, 2 years', 2],
  Y5: ['UST5Y', 'US Treasury, 5 years', 5],
  Y10: ['UST10Y', 'US Treasury, 10 years', 10],
  Y20: ['UST20Y', 'US Treasury, 20 years', 20],
};

/** Price per unit of face value of a bond with semi-annual coupons. */
export function bondPrice(coupon: number, yieldRate: number, years: number): number {
  const n = years * 2;
  const v = (1 + yieldRate / 2) ** -n;
  if (Math.abs(yieldRate) < 1e-12) return 1 + (coupon * n) / 2;
  return (coupon / yieldRate) * (1 - v) + v;
}

/**
 * Index of a constant-maturity bond. Each day it buys a new bond at par, earns one day of the
 * yield above the three-month bill, and is repriced at the new yield.
 */
export function bondIndex(
  yields: { day: number; long: number; bill: number }[],
  years: number,
): { day: number; close: number }[] {
  let level = 100;
  return yields.map((y, i) => {
    if (i) {
      const p = yields[i - 1]!;
      const elapsed = (y.day - p.day) / 365;
      level *= bondPrice(p.long, y.long, years) + (p.long - p.bill) * elapsed;
    }
    return { day: y.day, close: level };
  });
}

export const MACRO_NOTES = [
  'Currency returns are spot moves and leave out the interest earned or paid.',
  'Energy prices are spot prices. A real strategy would trade futures, which also have roll costs.',
  'Treasury returns are estimated from published yields, in excess of the three-month bill.',
  'The three sources record prices at different hours of the day.',
  'The assets were chosen today, so markets that disappeared are not represented.',
];

export function loadMacro(csv: string): BuildResult {
  const rows = parseCsv(csv);
  const header = rows[0]!;
  const days = rows.slice(1).map((r) => toDay(r[0]!));
  const column = (name: string) => {
    const c = header.indexOf(name);
    return rows.slice(1).map((r) => (r[c] ? Number(r[c]) : Number.NaN));
  };
  const inputs: AssetInput[] = Object.entries(ASSETS).map(([symbol, [name, cls]]) => ({
    symbol,
    name,
    class: cls,
    observations: column(symbol).flatMap((close, i) =>
      Number.isNaN(close) ? [] : [{ day: days[i]!, values: { close } }],
    ),
  }));
  const bill = column('Y3M');
  for (const [code, [symbol, name, years]] of Object.entries(BONDS)) {
    const long = column(code);
    const rowsWithYield = days.flatMap((day, i) =>
      long[i] === long[i] && bill[i] === bill[i]
        ? [{ day, long: long[i]! / 100, bill: bill[i]! / 100 }]
        : [],
    );
    inputs.push({
      symbol,
      name,
      class: 'rates',
      observations: bondIndex(rowsWithYield, years).map((o) => ({
        day: o.day,
        values: { close: o.close },
      })),
    });
  }
  return buildPanel(inputs, {
    id: 'macro',
    name: 'Currencies, energy, and bonds',
    source: 'macro',
    minCoverage: 0.5,
    notes: MACRO_NOTES,
  });
}
