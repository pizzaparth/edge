import { useEffect, useRef, useState } from 'react';
import { extent, Frame, type Key, MARGIN, ticks, useWidth } from './frame.tsx';

export interface Dot {
  x: number;
  y: number;
  colour: string;
  label: string;
  /** Drawn larger, with a ring. */
  strong?: boolean;
}

/** Many points on a canvas, with a tooltip for the nearest one. */
export function Scatter(props: {
  title: string;
  note?: string;
  dots: Dot[];
  xName: string;
  yName: string;
  format: (v: number) => string;
  keys?: Key[];
  height?: number;
  /** Mark the diagonal, on which both values are equal. */
  diagonal?: boolean;
  /** A path through some of the points, such as a frontier. */
  curve?: { x: number; y: number }[];
  onPick?: (index: number) => void;
}) {
  const { title, note, dots, xName, yName, format, keys, height = 340, diagonal, curve } = props;
  const [ref, width] = useWidth();
  const canvas = useRef<HTMLCanvasElement>(null);
  const [at, setAt] = useState<number | null>(null);
  const pad = (range: [number, number]): [number, number] => {
    const d = (range[1] - range[0]) * 0.06 || 0.1;
    return [range[0] - d, range[1] + d];
  };
  const [x0, x1] = pad(extent([...dots.map((d) => d.x), ...(curve ?? []).map((c) => c.x)]));
  const [y0, y1] = pad(extent([...dots.map((d) => d.y), ...(curve ?? []).map((c) => c.y)]));
  const bottom = MARGIN.bottom + 18;
  const x = (v: number) =>
    MARGIN.left + ((v - x0) / (x1 - x0)) * (width - MARGIN.left - MARGIN.right);
  const y = (v: number) => MARGIN.top + ((y1 - v) / (y1 - y0)) * (height - MARGIN.top - bottom);

  // biome-ignore lint/correctness/useExhaustiveDependencies: the scales follow from the points
  useEffect(() => {
    const c = canvas.current!;
    const ratio = window.devicePixelRatio || 1;
    c.width = width * ratio;
    c.height = height * ratio;
    const g = c.getContext('2d')!;
    g.scale(ratio, ratio);
    g.clearRect(0, 0, width, height);
    const small = dots.length > 300 ? 2.4 : 4.5;
    for (const strong of [false, true]) {
      for (const d of dots) {
        if (Boolean(d.strong) !== strong) continue;
        g.beginPath();
        g.arc(x(d.x), y(d.y), strong ? 6 : small, 0, 7);
        g.fillStyle = d.colour;
        g.globalAlpha = strong || dots.length < 60 ? 1 : 0.55;
        g.fill();
        if (strong) {
          g.strokeStyle = '#ffffff';
          g.lineWidth = 2;
          g.stroke();
        }
      }
    }
  }, [dots, width, height]);

  const nearest = (e: React.PointerEvent) => {
    const box = e.currentTarget.getBoundingClientRect();
    const [px, py] = [e.clientX - box.left, e.clientY - box.top];
    let best: number | null = null;
    let distance = 24 ** 2;
    dots.forEach((d, i) => {
      const q = (x(d.x) - px) ** 2 + (y(d.y) - py) ** 2;
      if (q < distance) {
        distance = q;
        best = i;
      }
    });
    return best;
  };
  const chosen = at === null ? undefined : dots[at];
  const low = Math.max(x0, y0);
  const high = Math.min(x1, y1);
  return (
    <div ref={ref}>
      <Frame
        title={title}
        note={note}
        keys={keys}
        width={width}
        tip={
          chosen
            ? {
                x: x(chosen.x),
                body: (
                  <>
                    <div className="tip-label">{chosen.label}</div>
                    {xName}: {format(chosen.x)}
                    <br />
                    {yName}: {format(chosen.y)}
                  </>
                ),
              }
            : null
        }
      >
        <canvas
          ref={canvas}
          style={{ position: 'absolute', inset: 0, width, height, pointerEvents: 'none' }}
        />
        <svg
          height={height}
          viewBox={`0 0 ${width} ${height}`}
          role="img"
          aria-label={title}
          onPointerMove={(e) => setAt(nearest(e))}
          onPointerLeave={() => setAt(null)}
          onClick={() => at !== null && props.onPick?.(at)}
          onKeyDown={() => {}}
        >
          {ticks(y0, y1).map((v) => (
            <g key={v}>
              <line
                className={Math.abs(v) < 1e-9 ? 'zero' : 'grid'}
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
          {ticks(x0, x1, Math.min(6, width / 90)).map((v) => (
            <text key={v} x={x(v)} y={height - bottom + 18} textAnchor="middle">
              {format(v)}
            </text>
          ))}
          <text x={width - MARGIN.right} y={height - 4} textAnchor="end">
            {xName}
          </text>
          <text x={MARGIN.left + 6} y={MARGIN.top + 12}>
            {yName}
          </text>
          {diagonal && high > low && (
            <line className="limit" x1={x(low)} y1={y(low)} x2={x(high)} y2={y(high)} />
          )}
          {curve && (
            <path
              d={curve.map((c, i) => `${i ? 'L' : 'M'}${x(c.x)} ${y(c.y)}`).join('')}
              fill="none"
              stroke="var(--ink)"
              strokeWidth="2"
            />
          )}
          {chosen && (
            <circle
              cx={x(chosen.x)}
              cy={y(chosen.y)}
              r="8"
              fill="none"
              stroke="var(--ink)"
              strokeWidth="2"
            />
          )}
        </svg>
      </Frame>
    </div>
  );
}
