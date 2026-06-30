import { useState } from 'react';
import { fixed } from '../format.ts';
import { Frame, useWidth } from './frame.tsx';

/** Two hues that read as opposite, with a neutral middle. */
export function shade(v: number): string {
  const t = Math.min(1, Math.abs(v)) ** 0.8;
  const [r, g, b] = v < 0 ? [240, 116, 74] : [72, 196, 166];
  const mix = (c: number, base: number) => Math.round(base + (c - base) * t);
  return `rgb(${mix(r!, 244)} ${mix(g!, 240)} ${mix(b!, 243)})`;
}

/** Correlations between all pairs. */
export function Heatmap({
  title,
  note,
  names,
  values,
}: {
  title: string;
  note?: string;
  names: string[];
  values: number[][];
}) {
  const [ref, width] = useWidth();
  const [at, setAt] = useState<[number, number] | null>(null);
  const n = names.length;
  const label = Math.min(96, Math.max(...names.map((s) => s.length)) * 8 + 10);
  const cell = Math.min(46, (width - label) / n);
  const size = cell * n;
  return (
    <div ref={ref}>
      <Frame
        title={title}
        note={note}
        width={width}
        tip={
          at
            ? {
                x: label + (at[1] + 0.5) * cell,
                body: `${names[at[0]]} and ${names[at[1]]}: ${fixed(values[at[0]]![at[1]]!)}`,
              }
            : null
        }
        table={{
          head: ['', ...names],
          rows: values.map((r, i) => [names[i]!, ...r.map((v) => fixed(v))]),
        }}
      >
        <svg
          height={size + 4}
          viewBox={`0 0 ${width} ${size + 4}`}
          role="img"
          aria-label={title}
          onPointerLeave={() => setAt(null)}
        >
          {values.map((row, i) => (
            <g key={names[i]}>
              <text x={label - 8} y={(i + 0.5) * cell + 4} textAnchor="end">
                {names[i]}
              </text>
              {row.map((v, j) => (
                <rect
                  key={names[j]}
                  x={label + j * cell + 1}
                  y={i * cell + 1}
                  width={cell - 2}
                  height={cell - 2}
                  fill={shade(v)}
                  onPointerEnter={() => setAt([i, j])}
                />
              ))}
            </g>
          ))}
        </svg>
      </Frame>
    </div>
  );
}
