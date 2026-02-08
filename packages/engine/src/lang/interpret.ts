/** Runs the graph one operation at a time. The search uses it because it can reuse results. */
import type { Panel } from '../data/panel.ts';
import { isKernel, type Node, POINT } from './ir.ts';
import { CROSS, WINDOW } from './kernels.ts';

/** Remembers results between runs on the same panel, dropping the least recently used. */
export class ResultCache {
  private readonly map = new Map<string, Float64Array>();
  private readonly limit: number;
  constructor(limit = 256) {
    this.limit = limit;
  }
  get(key: string): Float64Array | undefined {
    const hit = this.map.get(key);
    if (hit) {
      this.map.delete(key);
      this.map.set(key, hit);
    }
    return hit;
  }
  set(key: string, value: Float64Array) {
    this.map.set(key, value);
    if (this.map.size > this.limit) this.map.delete(this.map.keys().next().value!);
  }
}

export function interpret(
  nodes: Node[],
  output: number,
  panel: Panel,
  cache?: ResultCache,
): Float64Array {
  const assets = panel.assets.length;
  const t = panel.days.length;
  const size = assets * t;
  const keys: string[] = [];
  const values: (Float64Array | number)[] = [];
  const read = (id: number): Float64Array => {
    const v = values[id]!;
    return typeof v === 'number' ? new Float64Array(size).fill(v) : v;
  };
  nodes.forEach((node, id) => {
    const key = `${node.op}(${node.args.map((a) => keys[a]).join()}${node.value ?? ''}${node.field ?? ''};${node.n ?? ''})`;
    keys.push(key);
    if (node.op === 'const') {
      values.push(node.value!);
      return;
    }
    if (node.op === 'field') {
      values.push(panel.fields[node.field!]!);
      return;
    }
    const known = cache?.get(key);
    if (known) {
      values.push(known);
      return;
    }
    const out = new Float64Array(size);
    if (isKernel(node.op)) {
      const x = read(node.args[0]!);
      if (node.op in CROSS) CROSS[node.op as keyof typeof CROSS](out, x, assets, t);
      else {
        const y = node.args.length > 1 ? read(node.args[1]!) : x;
        WINDOW[node.op as keyof typeof WINDOW](out, x, y, assets, t, node.n!);
      }
    } else if (node.op === 'lag') {
      const x = read(node.args[0]!);
      const n = Math.min(node.n!, t);
      for (let a = 0; a < assets; a++) {
        out.fill(Number.NaN, a * t, a * t + n);
        out.set(x.subarray(a * t, (a + 1) * t - n), a * t + n);
      }
    } else {
      pointwise(node, out, values);
    }
    cache?.set(key, out);
    values.push(out);
    if (values.length !== id + 1) throw new Error('graph is out of order');
  });
  return read(output).slice();
}

function pointwise(node: Node, out: Float64Array, values: (Float64Array | number)[]) {
  const args = node.args.map((a) => values[a]!);
  const n = out.length;
  const [a, b] = args;
  // The common cases get their own loops so that the engine can compile them well.
  if (typeof a !== 'number' && typeof b !== 'number' && a && b && args.length === 2) {
    switch (node.op) {
      case 'add':
        for (let i = 0; i < n; i++) out[i] = a[i]! + b[i]!;
        return;
      case 'sub':
        for (let i = 0; i < n; i++) out[i] = a[i]! - b[i]!;
        return;
      case 'mul':
        for (let i = 0; i < n; i++) out[i] = a[i]! * b[i]!;
        return;
      case 'div':
        for (let i = 0; i < n; i++) out[i] = b[i] === 0 ? Number.NaN : a[i]! / b[i]!;
        return;
    }
  }
  const f = POINT[node.op]!;
  const at = (v: Float64Array | number | undefined, i: number) =>
    typeof v === 'number' ? v : v ? v[i]! : 0;
  for (let i = 0; i < n; i++) out[i] = f(at(args[0], i), at(args[1], i), at(args[2], i));
}
