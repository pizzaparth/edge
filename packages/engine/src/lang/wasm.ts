/**
 * WebAssembly backend.
 *
 * The graph is cut into stages. Every pointwise operation and lag in a stage runs inside one
 * loop, so "close / lag(close, 252) - 1" reads memory once per day and never stores its
 * intermediate results. Between the loops, the program calls the window kernels of the Rust
 * core. Both work on the memory of the core, so nothing crosses into JavaScript until the
 * signal is finished. The module is written byte by byte; there is no toolchain behind it.
 */
import { core } from '../core/core.ts';
import type { Panel } from '../data/panel.ts';
import { isKernel, type Node } from './ir.ts';
import { KERNELS } from './kernels.ts';

const I32 = 0x7f;
const F64 = 0x7c;
const IMPORTS = ['log', 'exp', 'tanh', 'pow', 'kernel'] as const;

const op = {
  block: [0x02, 0x40],
  loop: [0x03, 0x40],
  if: [0x04, F64],
  else: 0x05,
  end: 0x0b,
  brIf: 0x0d,
  call: 0x10,
  select: 0x1b,
  get: 0x20,
  set: 0x21,
  tee: 0x22,
  load: 0x2b,
  store: 0x39,
  i32: 0x41,
  f64: 0x44,
  i32LtU: 0x49,
  i32GeU: 0x4f,
  i32Add: 0x6a,
  i32And: 0x71,
  eq: 0x61,
  ne: 0x62,
  lt: 0x63,
  gt: 0x64,
  le: 0x65,
  abs: 0x99,
  neg: 0x9a,
  sqrt: 0x9f,
  add: 0xa0,
  sub: 0xa1,
  mul: 0xa2,
  div: 0xa3,
  min: 0xa4,
  max: 0xa5,
} as const;

function unsigned(value: number): number[] {
  const out: number[] = [];
  do {
    const byte = value & 0x7f;
    value >>>= 7;
    out.push(value ? byte | 0x80 : byte);
  } while (value);
  return out;
}

function signed(value: number): number[] {
  const out: number[] = [];
  for (;;) {
    const byte = value & 0x7f;
    value >>= 7;
    if ((value === 0 && !(byte & 0x40)) || (value === -1 && byte & 0x40)) {
      out.push(byte);
      return out;
    }
    out.push(byte | 0x80);
  }
}

const float = (value: number) => [...new Uint8Array(new Float64Array([value]).buffer)];
const text = (s: string) => [...unsigned(s.length), ...new TextEncoder().encode(s)];
const vector = (items: number[][]) => [...unsigned(items.length), ...items.flat()];
const sized = (body: number[]) => [...unsigned(body.length), ...body];
const section = (id: number, body: number[]) => [id, ...unsigned(body.length), ...body];

interface Plan {
  /** Stage of each node: the loop it runs in, or the loop it runs after. */
  stage: number[];
  stages: number;
  /** Memory slot of each node that is kept in memory, or -1. */
  slot: number[];
  slots: number;
}

function plan(nodes: Node[], output: number): Plan {
  const stage: number[] = [];
  for (const node of nodes) {
    let s = 0;
    for (const a of node.args) s = Math.max(s, stage[a]! + (isKernel(nodes[a]!.op) ? 1 : 0));
    stage.push(s);
  }
  const stages = stage[output]! + 1;
  const last = new Array<number>(nodes.length).fill(-1);
  const keep = new Array<boolean>(nodes.length).fill(false);
  nodes.forEach((node, i) => {
    if (node.op === 'field' || isKernel(node.op)) keep[i] = true;
    for (const a of node.args) {
      last[a] = Math.max(last[a]!, stage[i]!);
      if (nodes[a]!.op === 'const') {
        if (isKernel(node.op)) keep[a] = true;
      } else if (isKernel(node.op) || node.op === 'lag' || stage[a] !== stage[i]) keep[a] = true;
    }
  });
  keep[output] = true;
  last[output] = stages;

  // Reuse the memory of values that no later stage reads.
  const slot = new Array<number>(nodes.length).fill(-1);
  const free: number[] = [];
  const busy: { slot: number; until: number }[] = [];
  let slots = 0;
  for (let s = 0; s < stages; s++) {
    for (let i = busy.length - 1; i >= 0; i--) {
      if (busy[i]!.until < s) free.push(busy.splice(i, 1)[0]!.slot);
    }
    nodes.forEach((_, i) => {
      if (stage[i] !== s || !keep[i]) return;
      slot[i] = free.pop() ?? slots++;
      busy.push({ slot: slot[i]!, until: last[i]! });
    });
  }
  return { stage, stages, slot, slots };
}

export interface CompiledStats {
  bytes: number;
  loops: number;
  fused: number;
  slots: number;
}

export interface WasmProgram {
  run(panel: Panel): Float64Array;
  stats: CompiledStats;
  bytes: Uint8Array;
}

export function compileWasm(nodes: Node[], output: number, assets: number, t: number): WasmProgram {
  const { stage, stages, slot, slots } = plan(nodes, output);
  const size = assets * t;
  // Lags read before the current address. Leading space keeps every offset positive.
  const pad = 8 * Math.max(0, ...nodes.map((n) => (n.op === 'lag' ? n.n! : 0)));
  const base = (id: number) => pad + slot[id]! * size * 8;
  const total = pad + slots * size * 8;

  let fused = 0;
  const bodies: number[][] = [];
  const loopOf: number[] = [];
  for (let s = 0; s < stages; s++) {
    const own = nodes.map((_, i) => i).filter((i) => stage[i] === s && !isKernel(nodes[i]!.op));
    const work = own.filter(
      (i) =>
        !['const', 'field'].includes(nodes[i]!.op) || (nodes[i]!.op === 'const' && slot[i]! >= 0),
    );
    if (!work.length) {
      loopOf.push(-1);
      continue;
    }
    fused += work.length;
    loopOf.push(bodies.length);
    bodies.push(loop(work));
  }

  function loop(work: number[]): number[] {
    // Input 0 is the start of the block. Locals: 1 = day, 2 = address, 3 = end of asset,
    // 4 = end of data, then one f64 per value.
    const local = new Map<number, number>();
    const loads = new Set<number>();
    for (const i of work) {
      for (const a of nodes[i]!.args) {
        if (nodes[a]!.op !== 'const' && nodes[i]!.op !== 'lag' && !work.includes(a)) loads.add(a);
      }
    }
    for (const i of [...loads, ...work]) local.set(i, 5 + local.size);
    const code: number[] = [];
    const get = (id: number) => {
      if (nodes[id]!.op === 'const') return [op.f64, ...float(nodes[id]!.value!)];
      return [op.get, ...unsigned(local.get(id)!)];
    };
    const load = (offset: number) => [op.get, 2, op.load, 3, ...unsigned(offset)];
    for (const i of loads) code.push(...load(base(i)), op.set, ...unsigned(local.get(i)!));
    for (const i of work) {
      code.push(...emit(nodes[i]!, get, load), op.set, ...unsigned(local.get(i)!));
      if (slot[i]! >= 0) {
        code.push(op.get, 2, op.get, ...unsigned(local.get(i)!), op.store, 3, ...unsigned(base(i)));
      }
    }
    // biome-ignore format: one instruction group per line
    const body = [
      op.get, 0, op.set, 2,
      op.get, 0, op.i32, ...signed(size * 8), op.i32Add, op.set, 4,
      ...op.loop,
      op.get, 2, op.i32, ...signed(t * 8), op.i32Add, op.set, 3,
      op.i32, 0, op.set, 1,
      ...op.loop,
      ...code,
      op.get, 1, op.i32, 1, op.i32Add, op.set, 1,
      op.get, 2, op.i32, 8, op.i32Add, op.tee, 2,
      op.get, 3, op.i32LtU, op.brIf, 0,
      op.end,
      op.get, 2, op.get, 4, op.i32LtU, op.brIf, 0,
      op.end,
      op.end,
    ];
    return sized([2, ...unsigned(4), I32, ...unsigned(local.size), F64, ...body]);
  }

  /** Runs each loop, then the kernels that depend on it. */
  function main(): number[] {
    const code: number[] = [];
    const address = (id: number) => [op.get, 0, op.i32, ...signed(base(id)), op.i32Add];
    const constant = (n: number) => [op.i32, ...signed(n)];
    for (let s = 0; s < stages; s++) {
      if (loopOf[s]! >= 0) code.push(op.get, 0, op.call, ...unsigned(IMPORTS.length + loopOf[s]!));
      nodes.forEach((node, i) => {
        if (stage[i] !== s || !isKernel(node.op)) return;
        const [x, y = x] = node.args as [number, number?];
        code.push(...constant(KERNELS[node.op]), ...address(i), ...address(x), ...address(y));
        code.push(...constant(assets), ...constant(t), ...constant(node.n ?? 0));
        code.push(op.call, IMPORTS.indexOf('kernel'));
      });
    }
    return sized([0, ...code, op.end]);
  }

  function emit(
    node: Node,
    get: (id: number) => number[],
    load: (offset: number) => number[],
  ): number[] {
    const [a, b, c] = node.args as [number, number, number];
    const missing = [op.f64, ...float(Number.NaN)];
    /** `value` when both inputs exist, otherwise missing. Adding is a cheap test for that. */
    const compare = (code: number) => [
      op.f64,
      ...float(1),
      op.f64,
      ...float(0),
      ...get(a),
      ...get(b),
      code,
      op.select,
      ...missing,
      ...get(a),
      ...get(a),
      op.eq,
      ...get(b),
      ...get(b),
      op.eq,
      op.i32And,
      op.select,
    ];
    switch (node.op) {
      case 'const':
        return [op.f64, ...float(node.value!)];
      case 'lag':
        return [
          op.get,
          1,
          op.i32,
          ...signed(node.n!),
          op.i32GeU,
          ...op.if,
          ...load(base(a) - node.n! * 8),
          op.else,
          ...missing,
          op.end,
        ];
      case 'add':
      case 'sub':
      case 'mul':
      case 'min':
      case 'max':
        return [...get(a), ...get(b), op[node.op]];
      case 'div':
        return [
          ...missing,
          ...get(a),
          ...get(b),
          op.div,
          ...get(b),
          op.f64,
          ...float(0),
          op.eq,
          op.select,
        ];
      case 'and':
        return [...get(a), ...get(b), op.mul];
      case 'or':
        return [...get(a), ...get(b), op.max];
      case 'not':
        return [op.f64, ...float(1), ...get(a), op.sub];
      case 'neg':
      case 'abs':
      case 'sqrt':
        return [...get(a), op[node.op]];
      case 'exp':
      case 'tanh':
        return [...get(a), op.call, IMPORTS.indexOf(node.op)];
      case 'log':
        return [
          ...get(a),
          op.f64,
          ...float(0),
          op.gt,
          ...op.if,
          ...get(a),
          op.call,
          IMPORTS.indexOf('log'),
          op.else,
          ...missing,
          op.end,
        ];
      case 'pow':
        return [
          ...get(a),
          ...get(a),
          op.eq,
          ...get(b),
          ...get(b),
          op.eq,
          op.i32And,
          ...op.if,
          ...get(a),
          ...get(b),
          op.call,
          IMPORTS.indexOf('pow'),
          op.else,
          ...missing,
          op.end,
        ];
      case 'sign':
        return [
          op.f64,
          ...float(1),
          op.f64,
          ...float(-1),
          ...get(a),
          ...get(a),
          op.f64,
          ...float(0),
          op.lt,
          op.select,
          ...get(a),
          op.f64,
          ...float(0),
          op.gt,
          op.select,
        ];
      case 'lt':
        return compare(op.lt);
      case 'le':
        return compare(op.le);
      case 'eq':
        return compare(op.eq);
      case 'ne':
        return compare(op.ne);
      case 'if':
        return [
          ...get(b),
          ...get(c),
          ...get(a),
          op.f64,
          ...float(0),
          op.ne,
          op.select,
          ...get(a),
          ...get(a),
          ...get(a),
          op.eq,
          op.select,
        ];
      default:
        throw new Error(`cannot compile ${node.op}`);
    }
  }

  bodies.push(main());
  // biome-ignore format: one entry per line
  const bytes = Uint8Array.from([
    0x00, 0x61, 0x73, 0x6d, 0x01, 0x00, 0x00, 0x00,
    ...section(1, vector([
      [0x60, 1, F64, 1, F64],
      [0x60, 2, F64, F64, 1, F64],
      [0x60, 7, I32, I32, I32, I32, I32, I32, I32, 0],
      [0x60, 1, I32, 0],
    ])),
    ...section(2, vector([
      ...IMPORTS.map((f) => [...text('core'), ...text(f), 0x00, f === 'kernel' ? 2 : f === 'pow' ? 1 : 0]),
      [...text('core'), ...text('memory'), 0x02, 0x00, 1],
    ])),
    ...section(3, vector(bodies.map(() => [3]))),
    ...section(7, vector([[...text('run'), 0x00, ...unsigned(IMPORTS.length + bodies.length - 1)]])),
    ...section(10, vector(bodies)),
  ]);

  const module = new WebAssembly.Module(bytes);
  return {
    bytes,
    stats: { bytes: bytes.length, loops: bodies.length - 1, fused, slots },
    run(panel) {
      if (panel.assets.length !== assets || panel.days.length !== t) {
        throw new Error('this program was compiled for a panel of another size');
      }
      const c = core();
      const e = c.exports;
      const instance = new WebAssembly.Instance(module, {
        core: {
          memory: e.memory,
          log: e.edge_log,
          exp: e.edge_exp,
          tanh: e.edge_tanh,
          pow: e.edge_pow,
          kernel: e.edge_kernel,
        },
      });
      return c.scope((scope) => {
        const block = scope.space(total / 8);
        nodes.forEach((node, i) => {
          if (node.op === 'field') c.write(block + base(i), panel.fields[node.field!]!);
        });
        (instance.exports.run as (at: number) => void)(block);
        return c.view(block + base(output), size).slice();
      });
    },
  };
}
