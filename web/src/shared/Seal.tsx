/**
 * A rosette drawn from the fingerprint of an experiment, like the ones that protect banknotes.
 * The same experiment always gives the same seal, and any change gives another one.
 */
import { useMemo } from 'react';

const SIZE = 200;

/** Four numbers between 0 and 1 for each layer, read from the hexadecimal digits. */
function numbers(hash: string, layer: number): number[] {
  return [0, 1, 2, 3].map((i) => {
    const at = (layer * 8 + i * 2) % Math.max(2, hash.length - 1);
    return Number.parseInt(hash.slice(at, at + 2), 16) / 255 || 0;
  });
}

function layer(hash: string, index: number): string {
  const [a, b, c, d] = numbers(hash, index) as [number, number, number, number];
  const petals = 5 + Math.floor(a * 9);
  const waves = petals * (2 + Math.floor(b * 3)) + 1;
  const outer = 94 - index * 23;
  const depth = 10 + c * 8;
  const turns = 11;
  const points = 1500;
  let path = '';
  for (let i = 0; i <= points; i++) {
    const t = (i / points) * Math.PI * 2 * turns;
    const r =
      outer -
      depth * (1 + Math.cos((petals + 1 / turns) * t + d * 6)) * 0.5 -
      depth * 0.35 * Math.sin((waves / turns) * t);
    const x = SIZE / 2 + r * Math.cos(t);
    const y = SIZE / 2 + r * Math.sin(t);
    path += `${i ? 'L' : 'M'}${x.toFixed(1)} ${y.toFixed(1)}`;
  }
  return path;
}

export function Seal({ hash, size = 120 }: { hash: string; size?: number }) {
  const layers = useMemo(() => [0, 1, 2].map((i) => layer(hash, i)), [hash]);
  return (
    <svg
      className="seal"
      viewBox={`0 0 ${SIZE} ${SIZE}`}
      width={size}
      height={size}
      aria-hidden="true"
    >
      {layers.map((d) => (
        <path key={d.slice(0, 40)} d={d} fill="none" stroke="currentColor" strokeWidth="0.55" />
      ))}
    </svg>
  );
}
