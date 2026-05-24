import { useState } from 'react';
import { date, month, year } from '../format.ts';
import { COLOURS, extent, Frame, Keys, MARGIN, ticks, useWidth } from './frame.tsx';

export interface Line {
  name: string;
  values: (number | null)[];
  colour?: string;
}

/** Lines over time. Pass the calendar day of each value. */
export function LineChart(props: {
  title: string;
  note?: string;
  days: number[];
  lines: Line[];
  format: (v: number) => string;
  height?: number;
  /** First locked day. The rest of the chart is shaded. */
  locked?: number | undefined;
  /** Shade between the line and zero. Meant for a single line. */
  area?: boolean;
  /** Lighter region between two edges, for ranges. */
  bands?: { low: number[]; high: number[]; opacity: number }[];
  /** A horizontal line with a name, such as zero or a limit. */
  limit?: { value: number; name: string };
  /** Show the horizontal axis as a count, and not as dates. */
  plain?: (v: number) => string;
  /** Leave out the table of numbers, when the page has another way to read them. */
  plainTable?: boolean;
  /** Equal distances for equal percentage changes. */
  log?: boolean;
}) {
  const {
    title,
    note,
    days,
    lines,
    format,
    height = 240,
    locked,
    area,
    bands,
    limit,
    plain,
  } = props;
  const [ref, width] = useWidth();
  const [at, setAt] = useState<number | null>(null);
  const scale = (v: number) => (props.log ? Math.log(Math.max(1e-6, v)) : v);

  const all = [
    ...lines.flatMap((l) => l.values),
    ...(bands ?? []).flatMap((b) => [...b.low, ...b.high]),
    ...(limit ? [limit.value] : []),
    ...(area ? [0] : []),
  ];
  const [min, max] = extent(all);
  const pad = area ? 0 : (max - min) * 0.05 || 0.01;
  const lo = props.log ? min * 0.96 : min - (area && min < 0 ? (max - min) * 0.05 : pad);
  const hi = props.log ? max * 1.04 : max + pad;
  const inner = { w: width - MARGIN.left - MARGIN.right, h: height - MARGIN.top - MARGIN.bottom };
  const first = days[0] ?? 0;
  const last = days.at(-1) ?? 1;
  const x = (day: number) => MARGIN.left + ((day - first) / (last - first || 1)) * inner.w;
  const y = (v: number) =>
    MARGIN.top + ((scale(hi) - scale(v)) / (scale(hi) - scale(lo) || 1)) * inner.h;

  const path = (values: (number | null)[]) => {
    let out = '';
    let pen = false;
    values.forEach((v, i) => {
      if (v === null || !Number.isFinite(v)) {
        pen = false;
        return;
      }
      out += `${pen ? 'L' : 'M'}${x(days[i]!).toFixed(1)} ${y(v).toFixed(1)}`;
      pen = true;
    });
    return out;
  };
  const region = (low: number[], high: number[]) =>
    `${path(high)}${low
      .map((_, i) => low.length - 1 - i)
      .map((i) => `L${x(days[i]!).toFixed(1)} ${y(low[i]!).toFixed(1)}`)
      .join('')}Z`;

  const keys = lines.map((l, i) => ({ name: l.name, colour: l.colour ?? COLOURS[i]! }));
  const label = plain ?? (last - first > 2200 ? (d: number) => String(year(d)) : month);
  const count = Math.max(2, Math.min(6, Math.floor(inner.w / 110)));
  const marks = Array.from({ length: count }, (_, i) => first + ((last - first) * i) / (count - 1));

  const move = (clientX: number, box: DOMRect) => {
    const day = first + ((clientX - box.left - MARGIN.left) / inner.w) * (last - first);
    let best = 0;
    let low = 0;
    let high = days.length - 1;
    while (low <= high) {
      const mid = (low + high) >> 1;
      if (Math.abs(days[mid]! - day) < Math.abs(days[best]! - day)) best = mid;
      if (days[mid]! < day) low = mid + 1;
      else high = mid - 1;
    }
    setAt(best);
  };
  const name = plain ?? date;
  const step = Math.max(1, Math.floor(days.length / 40));
  return (
    <div ref={ref}>
      <Frame
        title={title}
        note={note}
        keys={keys}
        width={width}
        tip={
          at === null
            ? null
            : {
                x: x(days[at]!),
                body: (
                  <>
                    {name(days[at]!)}
                    {lines.map((l, i) => (
                      <div key={l.name}>
                        {lines.length > 1 && <Keys keys={[keys[i]!]} />}{' '}
                        {l.values[at] == null ? 'none' : format(l.values[at]!)}
                      </div>
                    ))}
                  </>
                ),
              }
        }
        table={
          props.plainTable === false
            ? undefined
            : {
                head: [plain ? 'Day' : 'Date', ...lines.map((l) => l.name)],
                rows: days
                  .map((d, i) => [
                    name(d),
                    ...lines.map((l) => (l.values[i] == null ? '' : format(l.values[i]!))),
                  ])
                  .filter((_, i) => i % step === 0),
              }
        }
      >
        <svg
          height={height}
          viewBox={`0 0 ${width} ${height}`}
          role="img"
          aria-label={title}
          onPointerMove={(e) => move(e.clientX, e.currentTarget.getBoundingClientRect())}
          onPointerLeave={() => setAt(null)}
        >
          {locked !== undefined && locked < last && (
            <>
              <rect
                className="locked"
                x={x(locked)}
                y={MARGIN.top}
                width={x(last) - x(locked)}
                height={inner.h}
              />
              <text x={x(locked) + 7} y={MARGIN.top + inner.h - 8}>
                Locked
              </text>
            </>
          )}
          {ticks(lo, hi).map((v) => (
            <g key={v}>
              <line
                className="grid"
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
          {marks.map((d, i) => (
            <text
              key={d}
              x={x(d)}
              y={height - 6}
              textAnchor={i === 0 ? 'start' : i === count - 1 ? 'end' : 'middle'}
            >
              {label(d)}
            </text>
          ))}
          {bands?.map((b) => (
            <path key={b.opacity} d={region(b.low, b.high)} fill={COLOURS[0]} opacity={b.opacity} />
          ))}
          {limit && (
            <>
              <line
                className="limit"
                x1={MARGIN.left}
                x2={width - MARGIN.right}
                y1={y(limit.value)}
                y2={y(limit.value)}
              />
              <text x={width - MARGIN.right} y={y(limit.value) - 6} textAnchor="end">
                {limit.name}
              </text>
            </>
          )}
          {area && (
            <path
              d={region(
                lines[0]!.values.map(() => 0),
                lines[0]!.values.map((v) => v ?? 0),
              )}
              fill={keys[0]!.colour}
              opacity="0.12"
            />
          )}
          {lines.map((l, i) => (
            <path
              key={l.name}
              d={path(l.values)}
              fill="none"
              stroke={keys[i]!.colour}
              strokeWidth={lines.length > 3 ? 1.6 : 2}
              strokeLinejoin="round"
            />
          ))}
          {at !== null && (
            <>
              <line
                className="cursor"
                x1={x(days[at]!)}
                x2={x(days[at]!)}
                y1={MARGIN.top}
                y2={MARGIN.top + inner.h}
              />
              {lines.map(
                (l, i) =>
                  l.values[at] != null && (
                    <circle
                      key={l.name}
                      cx={x(days[at]!)}
                      cy={y(l.values[at]!)}
                      r="4.5"
                      fill={keys[i]!.colour}
                      stroke="var(--card)"
                      strokeWidth="2"
                    />
                  ),
              )}
            </>
          )}
        </svg>
      </Frame>
    </div>
  );
}
