/** SHA-256, and a stable hash for a panel. Synchronous, so it works in any page or worker. */
import type { Panel } from './panel.ts';

const K = new Uint32Array(64);
const INITIAL = new Uint32Array(8);
{
  let found = 0;
  const root = (x: number) => ((x - Math.floor(x)) * 4294967296) >>> 0;
  for (let n = 2; found < 64; n++) {
    let prime = true;
    for (let d = 2; d * d <= n; d++) if (n % d === 0) prime = false;
    if (!prime) continue;
    if (found < 8) INITIAL[found] = root(Math.sqrt(n));
    K[found++] = root(Math.cbrt(n));
  }
}

export function sha256(input: string | Uint8Array): string {
  const bytes = typeof input === 'string' ? new TextEncoder().encode(input) : input;
  const length = bytes.length;
  const padded = new Uint8Array(((length + 8) >> 6) * 64 + 64);
  padded.set(bytes);
  padded[length] = 0x80;
  const view = new DataView(padded.buffer);
  view.setUint32(padded.length - 8, Math.floor(length / 536870912));
  view.setUint32(padded.length - 4, (length << 3) >>> 0);
  const h = INITIAL.slice();
  const w = new Uint32Array(64);
  const rotate = (x: number, n: number) => (x >>> n) | (x << (32 - n));
  for (let block = 0; block < padded.length; block += 64) {
    for (let i = 0; i < 16; i++) w[i] = view.getUint32(block + i * 4);
    for (let i = 16; i < 64; i++) {
      const a = w[i - 15]!;
      const b = w[i - 2]!;
      const s0 = rotate(a, 7) ^ rotate(a, 18) ^ (a >>> 3);
      const s1 = rotate(b, 17) ^ rotate(b, 19) ^ (b >>> 10);
      w[i] = w[i - 16]! + s0 + w[i - 7]! + s1;
    }
    let [a, b, c, d, e, f, g, z] = h as unknown as number[] as [
      number,
      number,
      number,
      number,
      number,
      number,
      number,
      number,
    ];
    for (let i = 0; i < 64; i++) {
      const s1 = rotate(e, 6) ^ rotate(e, 11) ^ rotate(e, 25);
      const t1 = (z + s1 + ((e & f) ^ (~e & g)) + K[i]! + w[i]!) >>> 0;
      const s0 = rotate(a, 2) ^ rotate(a, 13) ^ rotate(a, 22);
      const t2 = (s0 + ((a & b) ^ (a & c) ^ (b & c))) >>> 0;
      z = g;
      g = f;
      f = e;
      e = (d + t1) >>> 0;
      d = c;
      c = b;
      b = a;
      a = (t1 + t2) >>> 0;
    }
    [a, b, c, d, e, f, g, z].forEach((v, i) => {
      h[i]! += v;
    });
  }
  return Array.from(h, (v) => v.toString(16).padStart(8, '0')).join('');
}

export function hashPanel(panel: Panel): string {
  const parts = [
    JSON.stringify([panel.assets, Object.keys(panel.fields).sort(), panel.actions]),
    sha256(new Uint8Array(panel.days.buffer, panel.days.byteOffset, panel.days.byteLength)),
  ];
  for (const f of Object.keys(panel.fields).sort()) {
    const data = panel.fields[f]!.map((v) => (v === v ? v : Number.NaN));
    parts.push(sha256(new Uint8Array(data.buffer)));
  }
  return sha256(parts.join('\n'));
}
