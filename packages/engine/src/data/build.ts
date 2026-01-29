/** Turn loose observations into a clean panel: align, check, adjust, and fill short gaps. */
import { type Asset, type CorporateAction, FIELD_UNITS, type Panel, type Unit } from './panel.ts';

export interface Observation {
  day: number;
  values: Record<string, number>;
}

export interface AssetInput {
  symbol: string;
  name?: string;
  class?: Asset['class'];
  observations: Observation[];
  /** Splits and dividends by calendar day. */
  actions?: { day: number; kind: 'split' | 'dividend'; value: number }[];
  delistedOn?: number;
}

export interface Issue {
  asset: string;
  kind: 'non-positive' | 'inconsistent' | 'jump' | 'filled' | 'gap' | 'stale';
  count: number;
  detail: string;
}

export interface BuildResult {
  panel: Panel;
  issues: Issue[];
}

export interface BuildOptions {
  id: string;
  name: string;
  source: Panel['source'];
  /** Longest gap, in days of data, that is filled with the last known value. */
  maxFill?: number;
  /** Leave out days on which fewer than this share of assets have a price. */
  minCoverage?: number;
  units?: Record<string, Unit>;
  notes?: string[];
}

export function buildPanel(inputs: AssetInput[], options: BuildOptions): BuildResult {
  if (!inputs.length) throw new Error('no assets to load');
  const { maxFill = 5, minCoverage = 0.25 } = options;
  const issues: Issue[] = [];

  const count = new Map<number, number>();
  for (const a of inputs) {
    for (const o of a.observations) count.set(o.day, (count.get(o.day) ?? 0) + 1);
  }
  const days = Int32Array.from(
    [...count]
      .filter(([, c]) => c >= inputs.length * minCoverage)
      .map(([d]) => d)
      .sort((a, b) => a - b),
  );
  if (days.length < 2) throw new Error('fewer than two usable days of data');
  const position = new Map(Array.from(days, (d, i) => [d, i]));
  const t = days.length;

  const names = new Set<string>();
  for (const a of inputs) {
    for (const o of a.observations) for (const f of Object.keys(o.values)) names.add(f);
  }
  if (!names.has('close')) throw new Error('every dataset needs a close price');
  const units: Record<string, Unit> = {};
  const raw: Record<string, Float64Array> = {};
  for (const f of names) {
    units[f] = options.units?.[f] ?? FIELD_UNITS[f] ?? 'number';
    raw[f] = new Float64Array(inputs.length * t).fill(Number.NaN);
  }

  const fresh = new Uint8Array(inputs.length * t);
  const assets: Asset[] = [];
  const actions: CorporateAction[] = [];
  inputs.forEach((input, a) => {
    for (const o of input.observations) {
      const d = position.get(o.day);
      if (d === undefined) continue;
      for (const [f, v] of Object.entries(o.values)) raw[f]![a * t + d] = v;
    }
    checkPrices(raw, units, a, t, input.symbol, issues);
    const nextDay = (day: number) => {
      let lo = 0;
      let hi = t;
      while (lo < hi) {
        const mid = (lo + hi) >> 1;
        if (days[mid]! < day) lo = mid + 1;
        else hi = mid;
      }
      return lo;
    };
    for (const act of input.actions ?? []) {
      const day = nextDay(act.day);
      if (day < t && act.value > 0 && !(act.kind === 'split' && act.value === 1)) {
        actions.push({ asset: a, day, kind: act.kind, value: act.value });
      }
    }
    const asset: Asset = {
      symbol: input.symbol,
      name: input.name ?? input.symbol,
      class: input.class ?? 'other',
    };
    if (input.delistedOn !== undefined)
      asset.delisted = Math.max(0, nextDay(input.delistedOn + 1) - 1);
    assets.push(asset);
    for (let i = a * t; i < (a + 1) * t; i++) fresh[i] = Number.isNaN(raw.close![i]!) ? 0 : 1;
    fillGaps(raw, units, a, t, asset, maxFill, issues);
    flagJumps(raw.close!.subarray(a * t, (a + 1) * t), actions, a, input.symbol, issues);
  });

  actions.sort((x, y) => x.day - y.day || x.asset - y.asset);
  const fields = actions.length ? adjustForward(raw, units, actions, assets.length, t) : raw;
  return {
    issues,
    panel: {
      id: options.id,
      name: options.name,
      source: options.source,
      days,
      assets,
      fields,
      units,
      fresh,
      ...(actions.length && { raw }),
      actions,
      notes: options.notes ?? [],
    },
  };
}

function checkPrices(
  raw: Record<string, Float64Array>,
  units: Record<string, Unit>,
  a: number,
  t: number,
  symbol: string,
  issues: Issue[],
) {
  let bad = 0;
  let mixed = 0;
  const priced = Object.keys(raw).filter((f) => units[f] === 'price');
  for (let i = a * t; i < (a + 1) * t; i++) {
    for (const f of priced) {
      if (raw[f]![i]! <= 0) {
        raw[f]![i] = Number.NaN;
        bad++;
      }
    }
    const [o, h, l, c] = [raw.open?.[i], raw.high?.[i], raw.low?.[i], raw.close![i]!];
    const slack = 1e-9 * Math.abs(c);
    if (h !== undefined && (h < c - slack || h < (o ?? c) - slack)) {
      raw.high![i] = Math.max(h, c, o ?? c);
      mixed++;
    }
    if (l !== undefined && (l > c + slack || l > (o ?? c) + slack)) {
      raw.low![i] = Math.min(l, c, o ?? c);
      mixed++;
    }
  }
  if (bad) {
    issues.push({
      asset: symbol,
      kind: 'non-positive',
      count: bad,
      detail: 'Zero or negative prices were treated as missing, because returns are undefined.',
    });
  }
  if (mixed) {
    issues.push({
      asset: symbol,
      kind: 'inconsistent',
      count: mixed,
      detail: 'The high or low did not contain the open and close, so it was widened.',
    });
  }
}

function fillGaps(
  raw: Record<string, Float64Array>,
  units: Record<string, Unit>,
  a: number,
  t: number,
  asset: Asset,
  maxFill: number,
  issues: Issue[],
) {
  const base = a * t;
  const close = raw.close!;
  let filled = 0;
  let long = 0;
  let previous = -1;
  // Whether a gap is short is only known in hindsight, so filling never looks ahead: each
  // missing day repeats the last value, up to the limit, whether or not a price returns.
  const end = Math.min(t - 1, asset.delisted ?? t - 1);
  for (let d = 0; d <= end; d++) {
    if (!Number.isNaN(close[base + d]!)) {
      previous = d;
      continue;
    }
    if (previous < 0) continue;
    if (d - previous <= maxFill) {
      for (const f of Object.keys(raw)) {
        if (units[f] === 'price') raw[f]![base + d] = close[base + previous]!;
        else if (units[f] === 'volume') raw[f]![base + d] = 0;
        else raw[f]![base + d] = raw[f]![base + d - 1]!;
      }
      filled++;
    } else {
      long++;
    }
  }
  if (filled) {
    issues.push({
      asset: asset.symbol,
      kind: 'filled',
      count: filled,
      detail: `Missing days repeat the last price for up to ${maxFill} days.`,
    });
  }
  if (long) {
    issues.push({
      asset: asset.symbol,
      kind: 'gap',
      count: long,
      detail: 'These days stay empty, and the asset is not traded on them.',
    });
  }
}

function flagJumps(
  close: Float64Array,
  actions: CorporateAction[],
  a: number,
  symbol: string,
  issues: Issue[],
) {
  const explained = new Set(actions.filter((x) => x.asset === a).map((x) => x.day));
  const size: number[] = [];
  for (let d = 1; d < close.length; d++) {
    const r = Math.abs(Math.log(close[d]! / close[d - 1]!));
    if (r > 0) size.push(r);
  }
  size.sort((x, y) => x - y);
  const typical = size[size.length >> 1] ?? 0;
  let jumps = 0;
  let stale = 0;
  let run = 0;
  for (let d = 1; d < close.length; d++) {
    const r = Math.abs(Math.log(close[d]! / close[d - 1]!));
    if (r > 25 * typical && r > 0.1 && !explained.has(d)) jumps++;
    run = r === 0 ? run + 1 : 0;
    if (run >= 10) stale++;
  }
  if (jumps) {
    issues.push({
      asset: symbol,
      kind: 'jump',
      count: jumps,
      detail: 'Very large moves with no recorded split. They were kept, so check them.',
    });
  }
  if (stale) {
    issues.push({
      asset: symbol,
      kind: 'stale',
      count: stale,
      detail: 'The price did not move for ten days or more.',
    });
  }
}

/**
 * Adjust prices for splits and dividends going forward from the first day.
 *
 * The usual method scales old prices down after each split, which rewrites history: a price
 * from 2010 then depends on a split in 2020. Scaling later prices up keeps every value on day
 * t a function of what was known on day t, and gives the same returns.
 */
export function adjustForward(
  raw: Record<string, Float64Array>,
  units: Record<string, Unit>,
  actions: CorporateAction[],
  assets: number,
  t: number,
): Record<string, Float64Array> {
  const out: Record<string, Float64Array> = {};
  for (const [f, data] of Object.entries(raw)) out[f] = data.slice();
  for (let a = 0; a < assets; a++) {
    const own = actions.filter((x) => x.asset === a);
    if (!own.length) continue;
    let price = 1;
    let shares = 1;
    let next = 0;
    for (let d = 0; d < t; d++) {
      while (next < own.length && own[next]!.day === d) {
        const act = own[next++]!;
        if (act.kind === 'split') {
          price *= act.value;
          shares *= act.value;
        } else {
          const before = d ? raw.close![a * t + d - 1]! : Number.NaN;
          if (before > act.value) price *= before / (before - act.value);
        }
      }
      for (const f of Object.keys(raw)) {
        if (units[f] === 'price') out[f]![a * t + d]! *= price;
        else if (units[f] === 'volume') out[f]![a * t + d]! /= shares;
      }
    }
  }
  return out;
}
