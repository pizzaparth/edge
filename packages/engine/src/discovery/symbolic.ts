/** Symbolic regression: search for a short formula that predicts one column from others. */
import type { Expr } from '../lang/ast.ts';
import { printExpression } from '../lang/print.ts';
import { minimize } from '../math/optimize.ts';
import { Random } from '../math/random.ts';
import { correlation, mean } from '../math/stats.ts';
import { binary, call, childrenOf, name, num, replace, size } from './grammar.ts';

export interface Formula {
  expression: string;
  size: number;
  /** Share of variance explained on the fitting data and on data kept back. */
  train: number;
  test: number;
}

export interface SymbolicOptions {
  generations?: number;
  population?: number;
  seed?: number;
  maxSize?: number;
  /** Share of rows, from the start, used for fitting. */
  split?: number;
  /** Rows dropped between fitting and testing, when targets overlap. */
  gap?: number;
}

const UNARY = ['tanh', 'abs', 'square'];

/** Returns the best formula at each size, from simple to complex. */
export function symbolicRegression(
  columns: Record<string, ArrayLike<number>>,
  target: ArrayLike<number>,
  options: SymbolicOptions = {},
): Formula[] {
  const {
    generations = 30,
    population = 200,
    seed = 1,
    maxSize = 15,
    split = 0.7,
    gap = 0,
  } = options;
  const rng = new Random(seed);
  const names = Object.keys(columns);
  const n = target.length;
  const cut = Math.floor(n * split);
  const y = Float64Array.from(target);
  const yTrain = y.subarray(0, cut);
  const yTest = y.subarray(cut + gap);
  const data = new Map(names.map((c) => [c, Float64Array.from(columns[c]!)]));

  const evaluate = (e: Expr): Float64Array | number => {
    if (e.kind === 'number') return e.value;
    if (e.kind === 'name') return data.get(e.name)!;
    if (e.kind === 'unary') return apply('neg', evaluate(e.arg));
    if (e.kind === 'call') return apply(e.name, evaluate(e.args[0]!));
    const l = evaluate(e.left);
    const r = evaluate(e.right);
    return apply(e.op, l, r);
  };
  const apply = (op: string, a: Float64Array | number, b: Float64Array | number = 0) => {
    const f = OPS[op]!;
    if (typeof a === 'number' && typeof b === 'number') return f(a, b);
    const out = new Float64Array(n);
    for (let i = 0; i < n; i++) {
      out[i] = f(typeof a === 'number' ? a : a[i]!, typeof b === 'number' ? b : b[i]!);
    }
    return out;
  };

  /** Best straight-line fit of the target on the formula, so that evolution can ignore scale. */
  const fit = (e: Expr) => {
    const v = evaluate(e);
    if (typeof v === 'number' || v.some((x) => !Number.isFinite(x))) return null;
    const train = v.subarray(0, cut);
    const r = correlation(train, yTrain);
    if (!(Math.abs(r) > 0)) return null;
    const mx = mean(train);
    const my = mean(yTrain);
    let xx = 0;
    let xy = 0;
    for (let i = 0; i < cut; i++) {
      xx += (train[i]! - mx) ** 2;
      xy += (train[i]! - mx) * (yTrain[i]! - my);
    }
    const slope = xy / xx;
    return { v, r2: r * r, slope, intercept: my - slope * mx };
  };

  const grow = (depth: number): Expr => {
    if (depth <= 0 || rng.chance(0.25)) {
      return rng.chance(0.8) ? name(rng.pick(names)) : num(Number((rng.normal() * 2).toFixed(2)));
    }
    if (rng.chance(0.25)) return call(rng.pick(UNARY), grow(depth - 1));
    return binary(rng.pick(['+', '-', '*', '/'] as const), grow(depth - 1), grow(depth - 1));
  };
  const nodes = (e: Expr, path: number[] = []): { path: number[]; node: Expr }[] => [
    { path, node: e },
    ...childrenOf(e).flatMap((c, i) => nodes(c, [...path, i])),
  ];

  /** Tune the numbers inside a formula. */
  const tune = (e: Expr): Expr => {
    const spots = nodes(e).filter((s) => s.node.kind === 'number');
    if (!spots.length || spots.length > 4) return e;
    const put = (x: number[]) => spots.reduce((t, s, i) => replace(t, s.path, num(x[i]!)), e);
    const start = spots.map((s) => (s.node as { value: number }).value);
    const best = minimize((x) => -(fit(put(x))?.r2 ?? 0), start, {
      step: 0.25,
      maxIterations: 60,
      tolerance: 1e-8,
    });
    return put(best.x.map((v) => Number(v.toPrecision(4))));
  };

  interface Member {
    e: Expr;
    r2: number;
    size: number;
    score: number;
  }
  const front = new Map<number, Member>();
  const seen = new Set<string>();
  const make = (e: Expr): Member | null => {
    const s = size(e);
    const key = printExpression(e);
    if (s > maxSize || seen.has(key)) return null;
    seen.add(key);
    const f = fit(e);
    if (!f) return null;
    const m = { e, r2: f.r2, size: s, score: f.r2 - 0.002 * s };
    const known = front.get(s);
    if (!known || m.r2 > known.r2) front.set(s, m);
    return m;
  };
  let pool: Member[] = [];
  for (let i = 0; i < population * 20 && pool.length < population; i++) {
    const m = make(grow(3));
    if (m) pool.push(m);
  }
  const parent = () => {
    let a = rng.pick(pool);
    for (let i = 0; i < 4; i++) {
      const b = rng.pick(pool);
      if (b.score > a.score) a = b;
    }
    return a;
  };
  for (let g = 0; g < generations && pool.length; g++) {
    const next: Member[] = [];
    for (let i = 0; i < population * 3 && next.length < population; i++) {
      const a = parent();
      const spot = rng.pick(nodes(a.e));
      const part = rng.chance(0.6) ? rng.pick(nodes(parent().e)).node : grow(2);
      const m = make(replace(a.e, spot.path, part));
      if (m) next.push(m);
    }
    const elite = [...front.values()].sort((a, b) => b.score - a.score).slice(0, 8);
    for (const m of elite) {
      const t = make(tune(m.e));
      if (t) next.push(t);
    }
    pool = [...pool, ...next].sort((a, b) => b.score - a.score).slice(0, population);
  }

  const out: Formula[] = [];
  let best = 0;
  for (const m of [...front.values()].sort((a, b) => a.size - b.size)) {
    if (m.r2 < best + 1e-4) continue;
    best = m.r2;
    const f = fit(m.e)!;
    const my = mean(yTrain);
    let wrong = 0;
    let base = 0;
    yTest.forEach((v, i) => {
      wrong += (v - f.intercept - f.slope * f.v[cut + gap + i]!) ** 2;
      base += (v - my) ** 2;
    });
    const short = (x: number) => String(Number(x.toPrecision(3)));
    out.push({
      expression: `${short(f.intercept)} + ${short(f.slope)} * (${printExpression(m.e)})`,
      size: m.size,
      train: m.r2,
      test: 1 - wrong / base,
    });
  }
  return out;
}

const OPS: Record<string, (a: number, b: number) => number> = {
  '+': (a, b) => a + b,
  '-': (a, b) => a - b,
  '*': (a, b) => a * b,
  '/': (a, b) => a / b,
  neg: (a) => -a,
  tanh: (a) => Math.tanh(a),
  abs: (a) => Math.abs(a),
  square: (a) => a * a,
};
