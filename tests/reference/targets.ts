// The first version of this code, kept to check the Rust core against. Not used by the app.
/** Turns signal values into target weights. Each target uses data up to the close of its own day. */
import type { Panel } from '../../packages/engine/src/data/panel.ts';
import type { PortfolioSpec } from '../../packages/engine/src/lang/ast.ts';

/** Days of returns used to estimate portfolio volatility. */
export const RISK_WINDOW = 63;

export interface Targets {
  /** Weight per asset and day. Only rows on rebalance days have meaning. */
  weights: Float64Array;
  /** 1 on days when new targets are set. */
  rebalance: Uint8Array;
  /** First day with a target, or the number of days if there is none. */
  first: number;
}

/** The first trading day of each week or month, which is known without looking ahead. */
export function rebalanceDays(days: Int32Array, rule: PortfolioSpec['rebalance']): Uint8Array {
  const period = (day: number) => {
    if (rule === 'daily') return day;
    if (rule === 'weekly') return Math.floor((day + 3) / 7);
    const date = new Date(day * 86_400_000);
    return date.getUTCFullYear() * 12 + date.getUTCMonth();
  };
  const out = new Uint8Array(days.length);
  let last = Number.NaN;
  for (let d = 0; d < days.length; d++) {
    const p = period(days[d]!);
    if (p !== last) out[d] = 1;
    last = p;
  }
  return out;
}

export function buildTargets(
  signal: Float64Array,
  panel: Panel,
  spec: PortfolioSpec,
  returns = dailyReturns(panel),
): Targets {
  const assets = panel.assets.length;
  const t = panel.days.length;
  const close = panel.fields.close!;
  const weights = new Float64Array(assets * t);
  const rebalance = rebalanceDays(panel.days, spec.rebalance);
  const row = new Float64Array(assets);
  let first = t;
  for (let d = 0; d < t; d++) {
    if (!rebalance[d]) continue;
    let live = 0;
    for (let a = 0; a < assets; a++) {
      const i = a * t + d;
      const s = signal[i]!;
      row[a] = Number.isFinite(s) && close[i] === close[i] ? s : Number.NaN;
      if (row[a] === row[a]) live++;
    }
    if (!live) {
      // Before the first signal there is nothing to hold. Later on, no signal means no position.
      if (first === t) rebalance[d] = 0;
      continue;
    }
    shape(row, live, spec);
    if (spec.volatility !== null) {
      if (d < RISK_WINDOW) {
        if (first === t) rebalance[d] = 0;
        continue;
      }
      const risk = portfolioRisk(row, returns, t, d);
      const scale = risk > 0 ? spec.volatility / risk : 0;
      for (let a = 0; a < assets; a++) row[a]! *= scale;
    }
    let gross = 0;
    for (let a = 0; a < assets; a++) {
      row[a] = Math.max(-spec.maxWeight, Math.min(spec.maxWeight, row[a]!));
      gross += Math.abs(row[a]!);
    }
    const shrink = gross > spec.leverage ? spec.leverage / gross : 1;
    for (let a = 0; a < assets; a++) weights[a * t + d] = row[a]! * shrink;
    if (gross > 0 && first === t) first = d;
  }
  return { weights, rebalance, first };
}

/** Replace raw signal values with weights whose absolute values sum to the leverage limit. */
function shape(row: Float64Array, live: number, spec: PortfolioSpec) {
  const n = row.length;
  if (spec.weights === 'rank') {
    const order: number[] = [];
    for (let a = 0; a < n; a++) if (row[a] === row[a]) order.push(a);
    const value = row.slice();
    order.sort((a, b) => value[a]! - value[b]!);
    for (let i = 0; i < order.length; ) {
      let j = i;
      while (j + 1 < order.length && value[order[j + 1]!] === value[order[i]!]) j++;
      for (let k = i; k <= j; k++) row[order[k]!] = live > 1 ? (i + j) / (live - 1) - 1 : 0;
      i = j + 1;
    }
  } else if (spec.weights === 'equal') {
    for (let a = 0; a < n; a++) row[a] = Math.sign(row[a]!);
  }
  if (spec.neutral) {
    let sum = 0;
    for (let a = 0; a < n; a++) if (row[a] === row[a]) sum += row[a]!;
    for (let a = 0; a < n; a++) row[a]! -= sum / live;
  }
  let gross = 0;
  for (let a = 0; a < n; a++) {
    const v = row[a]!;
    row[a] = v !== v || (spec.longOnly && v < 0) ? 0 : v;
    gross += Math.abs(row[a]!);
  }
  if (gross > 0) for (let a = 0; a < n; a++) row[a] = (row[a]! / gross) * spec.leverage;
}

/** Yearly volatility that these weights would have had over the last quarter. */
function portfolioRisk(row: Float64Array, returns: Float64Array, t: number, d: number): number {
  let sum = 0;
  let square = 0;
  const held: number[] = [];
  for (let a = 0; a < row.length; a++) if (row[a] !== 0) held.push(a);
  for (let k = d - RISK_WINDOW + 1; k <= d; k++) {
    let r = 0;
    for (const a of held) r += row[a]! * returns[a * t + k]!;
    sum += r;
    square += r * r;
  }
  const m = sum / RISK_WINDOW;
  return Math.sqrt(Math.max(0, square / RISK_WINDOW - m * m) * 252);
}

/** Close-to-close returns for all assets, with zero where a price is missing. */
export function dailyReturns(panel: Panel): Float64Array {
  const t = panel.days.length;
  const close = panel.fields.close!;
  const out = new Float64Array(close.length);
  for (let i = 0; i < close.length; i++) {
    if (i % t === 0) continue;
    const r = close[i]! / close[i - 1]! - 1;
    out[i] = r === r ? r : 0;
  }
  return out;
}
