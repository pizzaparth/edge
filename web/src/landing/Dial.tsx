import { type KeyboardEvent, type PointerEvent, useRef } from 'react';
import type { Dial as Shape } from './ideas.ts';

/** A number in a sentence. Drag it sideways, or use the arrow keys. */
export function Dial(props: { dial: Shape; value: number; onChange: (value: number) => void }) {
  const { dial, value, onChange } = props;
  const from = useRef<{ x: number; value: number } | null>(null);
  const set = (v: number) => {
    const round = Math.round((v - dial.min) / dial.step) * dial.step + dial.min;
    const next = Math.min(dial.max, Math.max(dial.min, round));
    if (next !== value) onChange(next);
  };
  const down = (e: PointerEvent<HTMLSpanElement>) => {
    e.currentTarget.setPointerCapture(e.pointerId);
    from.current = { x: e.clientX, value };
  };
  const move = (e: PointerEvent) => {
    if (!from.current) return;
    set(from.current.value + ((e.clientX - from.current.x) / 260) * (dial.max - dial.min));
  };
  const key = (e: KeyboardEvent) => {
    const by = {
      ArrowRight: 1,
      ArrowUp: 1,
      ArrowLeft: -1,
      ArrowDown: -1,
      PageUp: 10,
      PageDown: -10,
    }[e.key];
    if (by) set(value + by * dial.step);
    else if (e.key === 'Home') set(dial.min);
    else if (e.key === 'End') set(dial.max);
    else return;
    e.preventDefault();
  };
  return (
    <span
      className="dial"
      role="slider"
      tabIndex={0}
      aria-label={dial.name}
      aria-valuemin={dial.min}
      aria-valuemax={dial.max}
      aria-valuenow={value}
      onPointerDown={down}
      onPointerMove={move}
      onPointerUp={() => {
        from.current = null;
      }}
      onPointerCancel={() => {
        from.current = null;
      }}
      onKeyDown={key}
    >
      {value}
      <i style={{ width: `${((value - dial.min) / (dial.max - dial.min)) * 100}%` }} />
    </span>
  );
}
