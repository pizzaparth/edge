import { useState } from 'react';
import type { Histogram as Data } from '../engine/types.ts';
import { extent, Frame, GAIN, LOSS, MARGIN, ticks, useWidth } from './frame.tsx';

/** Named values as horizontal bars. Values below zero go the other way, in another colour. */
export function Bars(props: {
  title: string;
  note?: string;
  rows: { name: string; value: number; more?: string }[];
  format: (v: number) => string;
  limit?: { value: number; name: string };
  /** One colour for all, when below zero is not a loss. */
  neutral?: boolean;
}) {
  const { title, note, rows, format, limit, neutral } = props;
  const [ref, width] = useWidth();
  const ROW = 30;
  const longest = Math.max(...rows.map((r) => r.name.length), 4);
  const names = Math.min(width * 0.42, longest * 7.4 + 14);
  const top = limit ? 20 : 4;
  const height = rows.length * ROW + top + 4;
  const [lo, hi] = extent([0, ...rows.map((r) => r.value), ...(limit ? [limit.value] : [])]);
  const space = 62;
  const from = names + (lo < 0 ? space : 0);
  const x = (v: number) => from + ((v - lo) / (hi - lo || 1)) * (width - from - space);
  return (
    <div ref={ref}>
      <Frame title={title} note={note} width={width}>
        <svg height={height} viewBox={`0 0 ${width} ${height}`} role="img" aria-label={title}>
          <line className="zero" x1={x(0)} x2={x(0)} y1={top} y2={height} />
          {limit && (
            <>
              <line
                className="limit"
                x1={x(limit.value)}
                x2={x(limit.value)}
                y1={top}
                y2={height}
              />
              <text x={x(limit.value)} y={13} textAnchor="middle">
                {limit.name}
              </text>
            </>
          )}
          {rows.map((r, i) => {
            const y = top + i * ROW;
            const w = Math.max(1, Math.abs(x(r.value) - x(0)));
            const down = r.value < 0;
            return (
              <g key={r.name}>
                <title>{r.more ?? `${r.name}: ${format(r.value)}`}</title>
                <rect x={0} y={y} width={width} height={ROW} fill="transparent" />
                <text x={names - 10} y={y + 19} textAnchor="end">
                  {r.name.length * 7.4 > names ? `${r.name.slice(0, names / 7.4 - 2)}…` : r.name}
                </text>
                <rect
                  x={Math.min(x(0), x(r.value))}
                  y={y + 6}
                  width={w}
                  height={ROW - 12}
                  rx={Math.min(2, w / 2)}
                  fill={down && !neutral ? LOSS : GAIN}
                />
                <text
                  x={down ? x(r.value) - 7 : x(r.value) + 7}
                  y={y + 19}
                  textAnchor={down ? 'end' : 'start'}
                >
                  {format(r.value)}
                </text>
              </g>
            );
          })}
        </svg>
      </Frame>
    </div>
  );
}

/** Values in order, such as years, as upright columns. */
export function Columns(props: {
  title: string;
  note?: string;
  rows: { name: string; value: number }[];
  format: (v: number) => string;
  height?: number;
}) {
  const { title, note, rows, format, height = 200 } = props;
  const [ref, width] = useWidth();
  const [at, setAt] = useState<number | null>(null);
  const [lo, hi] = extent([0, ...rows.map((r) => r.value)]);
  const h = height - MARGIN.top - MARGIN.bottom;
  const y = (v: number) => MARGIN.top + ((hi - v) / (hi - lo || 1)) * h;
  const slot = (width - MARGIN.left - MARGIN.right) / rows.length;
  const bar = Math.min(24, Math.max(2, slot - 2));
  const every = Math.ceil(44 / slot);
  const middle = (i: number) => MARGIN.left + slot * (i + 0.5);
  return (
    <div ref={ref}>
      <Frame
        title={title}
        note={note}
        width={width}
        tip={
          at === null
            ? null
            : { x: middle(at), body: `${rows[at]!.name}: ${format(rows[at]!.value)}` }
        }
        table={{ head: ['Period', 'Value'], rows: rows.map((r) => [r.name, format(r.value)]) }}
      >
        <svg
          height={height}
          viewBox={`0 0 ${width} ${height}`}
          role="img"
          aria-label={title}
          onPointerLeave={() => setAt(null)}
        >
          {ticks(lo, hi).map((v) => (
            <g key={v}>
              <line
                className={Math.abs(v) < 1e-12 ? 'zero' : 'grid'}
                x1={MARGIN.left}
                x2={width - MARGIN.right}
                y1={y(v)}
                y2={y(v)}
              />
              <text x={MARGIN.left - 8} y={y(v) + 4} textAnchor="end">
                {format(v)}
              </text>
            </g>
          ))}
          {rows.map((r, i) => (
            <g key={r.name} onPointerEnter={() => setAt(i)}>
              <rect
                x={middle(i) - slot / 2}
                y={0}
                width={slot}
                height={height}
                fill="transparent"
              />
              <rect
                x={middle(i) - bar / 2}
                y={Math.min(y(0), y(r.value))}
                width={bar}
                height={Math.max(1, Math.abs(y(r.value) - y(0)))}
                rx={Math.min(2, bar / 3)}
                fill={r.value < 0 ? LOSS : GAIN}
                opacity={at === null || at === i ? 1 : 0.55}
              />
              {i % every === 0 && (
                <text x={middle(i)} y={height - 6} textAnchor="middle">
                  {r.name}
                </text>
              )}
            </g>
          ))}
        </svg>
      </Frame>
    </div>
  );
}

export function Histogram(props: {
  title: string;
  note?: string;
  data: Data;
  format: (v: number) => string;
}) {
  const { title, note, data, format } = props;
  const [ref, width] = useWidth();
  const [at, setAt] = useState<number | null>(null);
  const { edges, counts } = data;
  const height = 200;
  const top = Math.max(...counts);
  const lo = edges[0]!;
  const hi = edges.at(-1)!;
  const x = (v: number) =>
    MARGIN.left + ((v - lo) / (hi - lo || 1)) * (width - MARGIN.left - MARGIN.right);
  // A square root keeps the rare days in the tails visible.
  const y = (c: number) =>
    height - MARGIN.bottom - Math.sqrt(c / top) * (height - MARGIN.top - MARGIN.bottom);
  const range = (i: number) => `${format(edges[i]!)} to ${format(edges[i + 1]!)}`;
  return (
    <div ref={ref}>
      <Frame
        title={title}
        note={note}
        width={width}
        tip={
          at === null
            ? null
            : {
                x: x((edges[at]! + edges[at + 1]!) / 2),
                body: (
                  <>
                    {range(at)}
                    <div>{counts[at]} days</div>
                  </>
                ),
              }
        }
        table={{ head: ['Return', 'Days'], rows: counts.map((c, i) => [range(i), c]) }}
      >
        <svg
          height={height}
          viewBox={`0 0 ${width} ${height}`}
          role="img"
          aria-label={title}
          onPointerLeave={() => setAt(null)}
        >
          {[1, 10, 100, 1000]
            .filter((c) => c <= top)
            .map((c) => (
              <g key={c}>
                <line
                  className="grid"
                  x1={MARGIN.left}
                  x2={width - MARGIN.right}
                  y1={y(c)}
                  y2={y(c)}
                />
                <text x={MARGIN.left - 8} y={y(c) + 4} textAnchor="end">
                  {c}
                </text>
              </g>
            ))}
          {counts.map((c, i) => (
            <g key={edges[i]} onPointerEnter={() => setAt(i)}>
              <rect
                x={x(edges[i]!)}
                y={0}
                width={x(edges[i + 1]!) - x(edges[i]!)}
                height={height}
                fill="transparent"
              />
              {c > 0 && (
                <rect
                  x={x(edges[i]!) + 1}
                  y={y(c)}
                  width={Math.max(1, x(edges[i + 1]!) - x(edges[i]!) - 2)}
                  height={height - MARGIN.bottom - y(c)}
                  fill={(edges[i]! + edges[i + 1]!) / 2 < 0 ? LOSS : GAIN}
                  opacity={at === null || at === i ? 1 : 0.55}
                />
              )}
            </g>
          ))}
          <line className="zero" x1={MARGIN.left} x2={width - MARGIN.right} y1={y(0)} y2={y(0)} />
          {ticks(lo, hi, Math.floor(width / 110)).map((v) => (
            <text key={v} x={x(v)} y={height - 6} textAnchor="middle">
              {format(v)}
            </text>
          ))}
        </svg>
      </Frame>
    </div>
  );
}
