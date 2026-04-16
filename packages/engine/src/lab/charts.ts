/** Small SVG charts for reports. Plain strings, so they work without a browser. */
import { fromDay } from '../data/panel.ts';

const W = 720;
const M = { left: 52, right: 14, top: 10, bottom: 24 };

export const escapeHtml = (s: string) => s.replace(/[&<>"']/g, (c) => `&#${c.charCodeAt(0)};`);

function ticks(lo: number, hi: number, count = 4): number[] {
  const raw = (hi - lo) / count || 1;
  const power = 10 ** Math.floor(Math.log10(raw));
  const step = [1, 2, 2.5, 5, 10].map((m) => m * power).find((s) => s >= raw)!;
  const out: number[] = [];
  for (let v = Math.ceil(lo / step) * step; v <= hi + step * 1e-9; v += step) out.push(v);
  return out;
}

export function lineChart(
  values: ArrayLike<number>,
  days: ArrayLike<number>,
  o: {
    label: string;
    format: (v: number) => string;
    height?: number;
    area?: boolean;
    mark?: number;
    markLabel?: string;
  },
): string {
  const H = o.height ?? 220;
  const n = values.length;
  let lo = Number.POSITIVE_INFINITY;
  let hi = Number.NEGATIVE_INFINITY;
  for (let i = 0; i < n; i++) {
    const v = values[i]!;
    if (v < lo) lo = v;
    if (v > hi) hi = v;
  }
  if (o.area) hi = Math.max(hi, 0);
  const pad = (hi - lo) * 0.04 || 0.01;
  lo -= pad;
  hi += o.area ? 0 : pad;
  const x = (i: number) => M.left + (i / Math.max(1, n - 1)) * (W - M.left - M.right);
  const y = (v: number) => M.top + ((hi - v) / (hi - lo)) * (H - M.top - M.bottom);
  const step = Math.max(1, Math.floor(n / 700));
  let path = '';
  for (let i = 0; i < n; i += step) {
    const v = values[i]!;
    if (v === v) path += `${path ? 'L' : 'M'}${x(i).toFixed(1)} ${y(v).toFixed(1)}`;
  }
  const grid = ticks(lo, hi)
    .map(
      (v) =>
        `<line class="grid" x1="${M.left}" x2="${W - M.right}" y1="${y(v)}" y2="${y(v)}"/><text x="${M.left - 8}" y="${y(v) + 4}" text-anchor="end">${escapeHtml(o.format(v))}</text>`,
    )
    .join('');
  const labels = [0, 0.25, 0.5, 0.75, 1]
    .map((f) => {
      const i = Math.round(f * (n - 1));
      const anchor = f === 0 ? 'start' : f === 1 ? 'end' : 'middle';
      return `<text x="${x(i)}" y="${H - 6}" text-anchor="${anchor}">${fromDay(days[i]!).slice(0, 7)}</text>`;
    })
    .join('');
  const mark =
    o.mark !== undefined && o.mark > 0 && o.mark < n
      ? `<rect class="locked" x="${x(o.mark)}" y="${M.top}" width="${x(n - 1) - x(o.mark)}" height="${H - M.top - M.bottom}"/><text x="${x(o.mark) + 6}" y="${M.top + 14}">${escapeHtml(o.markLabel ?? '')}</text>`
      : '';
  const fill = o.area
    ? `<path class="area" d="${path}L${x(n - 1)} ${y(0)}L${x(0)} ${y(0)}Z"/>`
    : '';
  return `<svg viewBox="0 0 ${W} ${H}" role="img" aria-label="${escapeHtml(o.label)}">${mark}${grid}${labels}${fill}<path class="line${o.area ? ' down' : ''}" d="${path}"/></svg>`;
}

export function barChart(
  rows: { name: string; value: number }[],
  o: { label: string; format: (v: number) => string },
): string {
  const row = 26;
  const H = rows.length * row + 8;
  const left = 190;
  const right = 60;
  const top = Math.max(0, ...rows.map((r) => r.value));
  const low = Math.min(0, ...rows.map((r) => r.value));
  const x = (v: number) => left + ((v - low) / (top - low || 1)) * (W - left - right);
  const bars = rows
    .map((r, i) => {
      const y = i * row + 6;
      const a = Math.min(x(0), x(r.value));
      const w = Math.max(1, Math.abs(x(r.value) - x(0)));
      const end = r.value >= 0 ? x(r.value) + 6 : x(0) + 6;
      return `<text x="${left - 10}" y="${y + 13}" text-anchor="end">${escapeHtml(r.name)}</text><rect class="bar${r.value < 0 ? ' down' : ''}" x="${a.toFixed(1)}" y="${y}" width="${w.toFixed(1)}" height="16" rx="2"/><text x="${end.toFixed(1)}" y="${y + 13}">${escapeHtml(o.format(r.value))}</text>`;
    })
    .join('');
  return `<svg viewBox="0 0 ${W} ${H}" role="img" aria-label="${escapeHtml(o.label)}"><line class="grid" x1="${x(0)}" x2="${x(0)}" y1="0" y2="${H}"/>${bars}</svg>`;
}
