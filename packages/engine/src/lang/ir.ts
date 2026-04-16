/**
 * Intermediate representation: a graph in which each value appears once.
 *
 * The builder folds constants and simplifies as it goes. It also reuses a node when the same
 * operation is asked for twice, which removes common subexpressions without a separate pass.
 */
import { core } from '../core/core.ts';

/** Operations that need only one day of one asset, or a fixed number of days before it. */
export type PointOp =
  | 'const'
  | 'field'
  | 'lag'
  | 'add'
  | 'sub'
  | 'mul'
  | 'div'
  | 'pow'
  | 'min'
  | 'max'
  | 'neg'
  | 'abs'
  | 'sqrt'
  | 'log'
  | 'exp'
  | 'tanh'
  | 'sign'
  | 'lt'
  | 'le'
  | 'eq'
  | 'ne'
  | 'and'
  | 'or'
  | 'not'
  | 'if';

/** Operations over a window of days. */
export type WindowOp =
  | 'ts_mean'
  | 'ts_std'
  | 'ts_sum'
  | 'ts_min'
  | 'ts_max'
  | 'ts_rank'
  | 'ts_median'
  | 'ts_ema'
  | 'ts_slope'
  | 'ts_corr'
  | 'ts_beta';

/** Operations across all assets on one day. */
export type CrossOp = 'cs_mean' | 'cs_std' | 'cs_rank';

export type Op = PointOp | WindowOp | CrossOp;

export interface Node {
  op: Op;
  args: number[];
  /** Constant value. */
  value?: number;
  /** Field name. */
  field?: string;
  /** Window length or lag. */
  n?: number;
}

export const isKernel = (op: Op): op is WindowOp | CrossOp =>
  op.startsWith('ts_') || op.startsWith('cs_');

const COMMUTATIVE = new Set<Op>(['add', 'mul', 'min', 'max', 'eq', 'ne', 'and', 'or']);

/**
 * Pointwise operations on single numbers, used to fold constants. They follow the same rules as
 * the Rust core: a missing input gives a missing result, except that `if` ignores the branch it
 * does not take. The core supplies the functions that machines may round differently.
 */
export const POINT: Record<string, (a: number, b: number, c: number) => number> = {
  add: (a, b) => a + b,
  sub: (a, b) => a - b,
  mul: (a, b) => a * b,
  div: (a, b) => (b === 0 ? Number.NaN : a / b),
  pow: (a, b) => core().exports.edge_pow(a, b),
  min: (a, b) => Math.min(a, b),
  max: (a, b) => Math.max(a, b),
  neg: (a) => -a,
  abs: (a) => Math.abs(a),
  sqrt: (a) => Math.sqrt(a),
  log: (a) => core().exports.edge_log(a),
  exp: (a) => core().exports.edge_exp(a),
  tanh: (a) => core().exports.edge_tanh(a),
  sign: (a) => (a > 0 ? 1 : a < 0 ? -1 : a),
  lt: (a, b) => (a !== a || b !== b ? Number.NaN : a < b ? 1 : 0),
  le: (a, b) => (a !== a || b !== b ? Number.NaN : a <= b ? 1 : 0),
  eq: (a, b) => (a !== a || b !== b ? Number.NaN : a === b ? 1 : 0),
  ne: (a, b) => (a !== a || b !== b ? Number.NaN : a !== b ? 1 : 0),
  and: (a, b) => a * b,
  or: (a, b) => Math.max(a, b),
  not: (a) => 1 - a,
  if: (a, b, c) => (a !== a ? a : a !== 0 ? b : c),
};

export class Graph {
  readonly nodes: Node[] = [];
  private readonly index = new Map<string, number>();
  /** Nodes requested before simplification, to report what the optimiser saved. */
  requested = 0;

  private add(node: Node): number {
    const key = `${node.op}|${node.args.join()}|${node.value ?? ''}|${node.field ?? ''}|${node.n ?? ''}`;
    const known = this.index.get(key);
    if (known !== undefined) return known;
    this.nodes.push(node);
    this.index.set(key, this.nodes.length - 1);
    return this.nodes.length - 1;
  }

  constant(value: number): number {
    return this.add({ op: 'const', args: [], value: Object.is(value, -0) ? 0 : value });
  }

  field(name: string): number {
    this.requested++;
    return this.add({ op: 'field', args: [], field: name });
  }

  valueOf(id: number): number | undefined {
    return this.nodes[id]!.value;
  }

  point(op: PointOp, ...args: number[]): number {
    this.requested++;
    const values = args.map((a) => this.valueOf(a));
    if (values.every((v) => v !== undefined)) {
      return this.constant(POINT[op]!(values[0]!, values[1]!, values[2]!));
    }
    const [a, b] = args as [number, number];
    const [va, vb] = values;
    if (op === 'add' && va === 0) return b;
    if ((op === 'add' || op === 'sub') && vb === 0) return a;
    if (op === 'mul' && va === 1) return b;
    if ((op === 'mul' || op === 'div' || op === 'pow') && vb === 1) return a;
    if (op === 'mul' && va === -1) return this.point('neg', b);
    if ((op === 'mul' || op === 'div') && vb === -1) return this.point('neg', a);
    if (op === 'pow' && vb === 2) return this.point('mul', a, a);
    if (op === 'neg' && this.nodes[a]!.op === 'neg') return this.nodes[a]!.args[0]!;
    if (op === 'abs' && ['abs', 'neg'].includes(this.nodes[a]!.op)) {
      return this.point('abs', this.nodes[a]!.args[0]!);
    }
    if (op === 'if' && va !== undefined) return va !== 0 ? args[1]! : args[2]!;
    return this.add({ op, args: COMMUTATIVE.has(op) ? args.slice().sort((x, y) => x - y) : args });
  }

  lag(x: number, n: number): number {
    this.requested++;
    const node = this.nodes[x]!;
    if (n === 0 || node.op === 'const') return x;
    if (node.op === 'lag') return this.lag(node.args[0]!, n + node.n!);
    return this.add({ op: 'lag', args: [x], n });
  }

  window(op: WindowOp, n: number, ...args: number[]): number {
    this.requested++;
    if (n === 1 && ['ts_mean', 'ts_sum', 'ts_min', 'ts_max', 'ts_median', 'ts_ema'].includes(op)) {
      return args[0]!;
    }
    return this.add({ op, args, n });
  }

  cross(op: CrossOp, x: number): number {
    this.requested++;
    return this.add({ op, args: [x] });
  }

  /** Drop everything that the output does not need, and number what is left in order. */
  prune(output: number): { nodes: Node[]; output: number } {
    const map = new Map<number, number>();
    const nodes: Node[] = [];
    const visit = (id: number): number => {
      const known = map.get(id);
      if (known !== undefined) return known;
      const node = this.nodes[id]!;
      const args = node.args.map(visit);
      nodes.push({ ...node, args });
      map.set(id, nodes.length - 1);
      return nodes.length - 1;
    };
    return { output: visit(output), nodes };
  }
}

/** Days of history each value needs before it is complete. */
export function warmup(nodes: Node[]): number[] {
  const out: number[] = [];
  for (const node of nodes) {
    const need = Math.max(0, ...node.args.map((a) => out[a]!));
    if (node.op === 'lag') out.push(need + node.n!);
    else if (node.op.startsWith('ts_')) out.push(need + node.n! - 1);
    else out.push(need);
  }
  return out;
}

/** A readable listing of the graph. */
export function listing(nodes: Node[]): string[] {
  return nodes.map((node, i) => {
    const args = node.args.map((a) => `%${a}`);
    if (node.op === 'const') args.push(String(Number(node.value!.toPrecision(6))));
    if (node.op === 'field') args.push(node.field!);
    if (node.n !== undefined) args.push(String(node.n));
    return `%${i} = ${node.op} ${args.join(', ')}`;
  });
}
