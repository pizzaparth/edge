/** Runs the graph one operation at a time. The search uses it because it can reuse results. */
import { core } from '../core/core.ts';
import type { Panel } from '../data/panel.ts';
import { isKernel, type Node } from './ir.ts';
import { KERNELS, POINTS } from './kernels.ts';

/**
 * Remembers results between runs on the same panel, dropping the least recently used. The
 * results stay in the memory of the Rust core, so call `dispose` when the cache is finished.
 */
export class ResultCache {
  private readonly map = new Map<string, { at: number; bytes: number }>();
  private readonly limit: number;
  constructor(limit = 256) {
    this.limit = limit;
  }
  get(key: string): number | undefined {
    const hit = this.map.get(key);
    if (hit) {
      this.map.delete(key);
      this.map.set(key, hit);
    }
    return hit?.at;
  }
  set(key: string, at: number, bytes: number) {
    this.map.set(key, { at, bytes });
  }
  /** Called between runs, so that nothing in use is released. */
  trim(limit = this.limit) {
    for (const [key, { at, bytes }] of this.map) {
      if (this.map.size <= limit) break;
      core().free(at, bytes);
      this.map.delete(key);
    }
  }
  dispose() {
    this.trim(0);
  }
}

export function interpret(
  nodes: Node[],
  output: number,
  panel: Panel,
  cache?: ResultCache,
): Float64Array {
  const c = core();
  const assets = panel.assets.length;
  const t = panel.days.length;
  const size = assets * t;
  const keys: string[] = [];
  /** Address of each array. Constants have no array and keep address zero. */
  const at: number[] = [];
  return c.scope((scope) => {
    const array = (id: number) => {
      if (at[id]) return at[id];
      at[id] = scope.space(size);
      c.view(at[id], size).fill(nodes[id]!.value!);
      return at[id];
    };
    nodes.forEach((node, id) => {
      const inputs = node.args.map((a) => keys[a]).join();
      keys.push(`${node.op}(${inputs}${node.value ?? ''}${node.field ?? ''};${node.n ?? ''})`);
      if (node.op === 'const') {
        at.push(0);
        return;
      }
      if (node.op === 'field') {
        at.push(c.pin(panel.fields[node.field!]!));
        return;
      }
      const known = cache?.get(keys[id]!);
      if (known !== undefined) {
        at.push(known);
        return;
      }
      const out = cache ? c.alloc(size * 8) : scope.space(size);
      cache?.set(keys[id]!, out, size * 8);
      if (isKernel(node.op)) {
        const x = array(node.args[0]!);
        const y = node.args.length > 1 ? array(node.args[1]!) : x;
        c.exports.edge_kernel(KERNELS[node.op], out, x, y, assets, t, node.n ?? 0);
      } else if (node.op === 'lag') {
        c.exports.edge_lag(out, array(node.args[0]!), assets, t, node.n!);
      } else {
        const [a, b, d] = [0, 1, 2].map((i) => {
          const arg = node.args[i];
          return arg === undefined ? [0, 0] : [at[arg]!, nodes[arg]!.value ?? 0];
        }) as [number, number][] as [[number, number], [number, number], [number, number]];
        c.exports.edge_point(POINTS[node.op], out, size, ...a, ...b, ...d);
      }
      at.push(out);
    });
    const result = c.view(array(output), size).slice();
    cache?.trim();
    return result;
  });
}
