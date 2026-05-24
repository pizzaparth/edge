/** What all charts share: width, scales, title, legend, tooltip, and a table for the values. */
import { type ReactNode, useLayoutEffect, useRef, useState } from 'react';

export const COLOURS = ['#dc1c4b', '#0a8f78', '#e07a10', '#5a55d6', '#7d9a12', '#c24ba8'];
/** Green for gains and red for losses, in every chart. */
export const GAIN = COLOURS[1]!;
export const LOSS = COLOURS[0]!;
export const MARGIN = { left: 50, right: 12, top: 10, bottom: 26 };

export interface Key {
  name: string;
  colour: string;
}

export function useWidth(): [React.RefObject<HTMLDivElement | null>, number] {
  const ref = useRef<HTMLDivElement>(null);
  const [width, set] = useState(640);
  useLayoutEffect(() => {
    const node = ref.current!;
    const measure = () => set(Math.max(240, node.clientWidth));
    measure();
    const watch = new ResizeObserver(measure);
    watch.observe(node);
    return () => watch.disconnect();
  }, []);
  return [ref, width];
}

/** Round values that cut a range into about `count` steps. */
export function ticks(lo: number, hi: number, count = 4): number[] {
  if (!(hi > lo)) return [lo];
  const raw = (hi - lo) / count;
  const power = 10 ** Math.floor(Math.log10(raw));
  const step = [1, 2, 2.5, 5, 10].map((m) => m * power).find((s) => s >= raw * 0.999)!;
  const out: number[] = [];
  for (let i = Math.ceil(lo / step - 1e-9); i * step <= hi + step * 1e-9; i++) out.push(i * step);
  return out;
}

export function extent(values: Iterable<number | null>): [number, number] {
  let lo = Number.POSITIVE_INFINITY;
  let hi = Number.NEGATIVE_INFINITY;
  for (const v of values) {
    if (v === null || !Number.isFinite(v)) continue;
    if (v < lo) lo = v;
    if (v > hi) hi = v;
  }
  return lo <= hi ? [lo, hi] : [0, 1];
}

export function Keys({ keys }: { keys: Key[] }) {
  return keys.map((k) => (
    <span className="key" key={k.name}>
      <i style={{ background: k.colour }} />
      {k.name}
    </span>
  ));
}

export function Frame(props: {
  title: string;
  note?: string | undefined;
  keys?: Key[] | undefined;
  /** Header and rows, for people who prefer numbers or cannot see the picture. */
  table?: { head: string[]; rows: (string | number)[][] } | undefined;
  tip?: { x: number; body: ReactNode } | null;
  width: number;
  children: ReactNode;
}) {
  const { title, note, keys, table, tip, width, children } = props;
  const left = tip && tip.x > width / 2;
  return (
    <figure className="chart">
      <figcaption>
        <strong>{title}</strong>
        {keys && keys.length > 1 && <Keys keys={keys} />}
        {note && <span>{note}</span>}
      </figcaption>
      <div style={{ position: 'relative' }}>
        {children}
        {tip && (
          <div className="tip" style={left ? { right: width - tip.x + 12 } : { left: tip.x + 12 }}>
            {tip.body}
          </div>
        )}
      </div>
      {table && (
        <details>
          <summary>Show the numbers</summary>
          <div>
            <table>
              <thead>
                <tr>
                  {table.head.map((h, i) => (
                    <th key={h} scope="col" className={i ? 'n' : ''}>
                      {h}
                    </th>
                  ))}
                </tr>
              </thead>
              <tbody>
                {table.rows.map((r) => (
                  <tr key={r.join('|')}>
                    {r.map((c, i) => (
                      <td key={table.head[i]} className={i ? 'n' : ''}>
                        {c}
                      </td>
                    ))}
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
        </details>
      )}
    </figure>
  );
}
