/** The shared data format: one array per field, laid out asset by asset. */

export type AssetClass = 'equity' | 'fx' | 'rates' | 'commodity' | 'crypto' | 'other';
export const ASSET_CLASSES: AssetClass[] = [
  'equity',
  'fx',
  'rates',
  'commodity',
  'crypto',
  'other',
];

export interface Asset {
  symbol: string;
  name: string;
  class: AssetClass;
  /** Day index after which the asset stopped trading. */
  delisted?: number;
}

/** What a field measures. The strategy language uses this to catch meaningless arithmetic. */
export type Unit = 'price' | 'volume' | 'number';

export interface CorporateAction {
  asset: number;
  /** Day index of the first day the action applies. */
  day: number;
  kind: 'split' | 'dividend';
  /** New shares per old share, or cash per share. */
  value: number;
}

export interface Panel {
  id: string;
  name: string;
  source: 'macro' | 'simulated' | 'import';
  /** Days since 1970-01-01, increasing. */
  days: Int32Array;
  assets: Asset[];
  /** Adjusted values. Entry `asset * days.length + day`. Missing values are NaN. */
  fields: Record<string, Float64Array>;
  units: Record<string, Unit>;
  /** 1 where a price was really observed. Orders cannot fill on a repeated price. */
  fresh: Uint8Array;
  /** Prices as they traded, when they differ from the adjusted ones. */
  raw?: Record<string, Float64Array>;
  actions: CorporateAction[];
  /** Anything a reader of results should know. */
  notes: string[];
}

export const FIELD_UNITS: Record<string, Unit> = {
  open: 'price',
  high: 'price',
  low: 'price',
  close: 'price',
  volume: 'volume',
};

const DAY = 86_400_000;

export function toDay(iso: string): number {
  const day = Date.parse(`${iso}T00:00:00Z`) / DAY;
  if (!Number.isInteger(day) || fromDay(day) !== iso) throw new Error(`"${iso}" is not a date`);
  return day;
}

export const fromDay = (day: number) => new Date(day * DAY).toISOString().slice(0, 10);
export const yearOf = (day: number) => new Date(day * DAY).getUTCFullYear();
/** 0 is Sunday. 1970-01-01 was a Thursday. */
export const weekday = (day: number) => (((day + 4) % 7) + 7) % 7;

export function series(panel: Panel, asset: number, field = 'close'): Float64Array {
  const t = panel.days.length;
  const data = panel.fields[field];
  if (!data) throw new Error(`this dataset has no ${field}`);
  return data.subarray(asset * t, (asset + 1) * t);
}

/** Simple returns. A gap in prices gives a missing return, never a jump across the gap. */
export function returnsOf(prices: ArrayLike<number>): Float64Array {
  const out = new Float64Array(prices.length).fill(Number.NaN);
  for (let i = 1; i < prices.length; i++) out[i] = prices[i]! / prices[i - 1]! - 1;
  return out;
}

export function assetReturns(panel: Panel): Float64Array[] {
  return panel.assets.map((_, a) => returnsOf(series(panel, a)));
}

export function selectAssets(panel: Panel, keep: (asset: Asset) => boolean): Panel {
  const t = panel.days.length;
  const index = panel.assets.map((a, i) => (keep(a) ? i : -1)).filter((i) => i >= 0);
  if (index.length === panel.assets.length) return panel;
  const cut = (fields: Record<string, Float64Array>) =>
    Object.fromEntries(
      Object.entries(fields).map(([name, data]) => {
        const out = new Float64Array(index.length * t);
        index.forEach((a, i) => {
          out.set(data.subarray(a * t, (a + 1) * t), i * t);
        });
        return [name, out];
      }),
    );
  return {
    ...panel,
    assets: index.map((i) => panel.assets[i]!),
    fields: cut(panel.fields),
    fresh: Uint8Array.from(
      { length: index.length * t },
      (_, i) => panel.fresh[index[Math.floor(i / t)]! * t + (i % t)]!,
    ),
    ...(panel.raw && { raw: cut(panel.raw) }),
    actions: panel.actions
      .filter((a) => index.includes(a.asset))
      .map((a) => ({ ...a, asset: index.indexOf(a.asset) })),
  };
}

/** Keep days in [from, to). Used to hide the locked part of the data from the search. */
export function slicePanel(panel: Panel, from: number, to: number): Panel {
  const t = panel.days.length;
  if (from === 0 && to === t) return panel;
  const length = to - from;
  const cut = (fields: Record<string, Float64Array>) =>
    Object.fromEntries(
      Object.entries(fields).map(([name, data]) => {
        const out = new Float64Array(panel.assets.length * length);
        for (let a = 0; a < panel.assets.length; a++) {
          out.set(data.subarray(a * t + from, a * t + to), a * length);
        }
        return [name, out];
      }),
    );
  return {
    ...panel,
    days: panel.days.slice(from, to),
    assets: panel.assets.map(({ delisted, ...a }) =>
      delisted !== undefined && delisted < to ? { ...a, delisted: delisted - from } : a,
    ),
    fields: cut(panel.fields),
    fresh: Uint8Array.from(
      { length: panel.assets.length * length },
      (_, i) => panel.fresh[Math.floor(i / length) * t + from + (i % length)]!,
    ),
    ...(panel.raw && { raw: cut(panel.raw) }),
    actions: panel.actions
      .filter((a) => a.day >= from && a.day < to)
      .map((a) => ({ ...a, day: a.day - from })),
  };
}
