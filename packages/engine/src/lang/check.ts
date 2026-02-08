/** Type, dimension, and causality checks. Lowers the syntax tree to the IR in the same walk. */
import type { Unit } from '../data/panel.ts';
import { type Expr, type StrategyAst, SyntaxProblem, suggest } from './ast.ts';
import { FUNCTIONS } from './functions.ts';
import { Graph, type PointOp } from './ir.ts';

/** Powers of price and volume. Both zero means a plain number. */
interface Dimension {
  price: number;
  volume: number;
}

export interface Value {
  id: number;
  bool: boolean;
  dim: Dimension;
  constant: boolean;
}

const PLAIN: Dimension = { price: 0, volume: 0 };
const UNIT: Record<Unit, Dimension> = {
  price: { price: 1, volume: 0 },
  volume: { price: 0, volume: 1 },
  number: PLAIN,
};
const isPlain = (d: Dimension) => d.price === 0 && d.volume === 0;
const same = (a: Dimension, b: Dimension) => a.price === b.price && a.volume === b.volume;

export function describe(d: Dimension): string {
  if (isPlain(d)) return 'a plain number';
  if (d.price === 1 && d.volume === 0) return 'a price';
  if (d.price === 0 && d.volume === 1) return 'a volume';
  if (d.price === 1 && d.volume === 1) return 'an amount of money';
  const part = (n: number, name: string) =>
    n === 0 ? '' : n === 1 ? name : `${name}^${Number(n.toFixed(2))}`;
  return [part(d.price, 'price'), part(d.volume, 'volume')].filter(Boolean).join(' times ');
}

export interface CheckIssue {
  problem: SyntaxProblem;
  severity: 'error' | 'warning';
}

export class Checker {
  readonly graph = new Graph();
  readonly issues: CheckIssue[] = [];
  private readonly names = new Map<string, Value | null>();
  private readonly used = new Set<string>();
  private readonly fields: Record<string, Unit>;

  constructor(fields: Record<string, Unit>) {
    this.fields = fields;
  }

  strategy(ast: StrategyAst): number | null {
    for (const l of ast.lets) {
      if (l.name in this.fields) {
        this.fail(new SyntaxProblem(`"${l.name}" is already a column of the data.`, l));
      }
      this.names.set(
        l.name,
        this.attempt(() => this.expression(l.value)),
      );
    }
    const signal = this.attempt(() => {
      const v = this.expression(ast.signal);
      this.needNumber(v, ast.signal);
      if (v.constant) {
        throw new SyntaxProblem('The signal is the same number every day.', ast.signal);
      }
      if (!isPlain(v.dim)) {
        throw new SyntaxProblem(
          `The signal is ${describe(v.dim)}, so assets cannot be compared.`,
          ast.signal,
          'Divide by something with the same unit, or use rank(...) or zscore(...).',
        );
      }
      return v;
    });
    if (this.issues.some((i) => i.severity === 'error')) return null;
    for (const l of ast.lets) {
      if (!this.used.has(l.name)) {
        this.warn(new SyntaxProblem(`"${l.name}" is never used.`, l));
      }
    }
    return signal ? signal.id : null;
  }

  private attempt(f: () => Value): Value | null {
    try {
      return f();
    } catch (e) {
      if (!(e instanceof SyntaxProblem)) throw e;
      this.fail(e);
      return null;
    }
  }
  private fail(problem: SyntaxProblem) {
    if (problem.message) this.issues.push({ problem, severity: 'error' });
  }
  private warn(problem: SyntaxProblem) {
    this.issues.push({ problem, severity: 'warning' });
  }

  private value(id: number, dim: Dimension, bool = false): Value {
    return { id, dim, bool, constant: this.graph.valueOf(id) !== undefined };
  }

  expression(e: Expr): Value {
    switch (e.kind) {
      case 'number':
        return this.value(this.graph.constant(e.value), PLAIN);
      case 'name':
        return this.name(e.name, e);
      case 'unary': {
        const x = this.expression(e.arg);
        if (e.op === 'not') {
          this.needBool(x, e.arg);
          return this.value(this.graph.point('not', x.id), PLAIN, true);
        }
        this.needNumber(x, e.arg);
        return this.value(this.graph.point('neg', x.id), x.dim);
      }
      case 'binary':
        return this.binary(e);
      case 'call':
        return this.call(e);
    }
  }

  private name(name: string, at: Expr): Value {
    if (this.names.has(name)) {
      this.used.add(name);
      const v = this.names.get(name);
      // The definition already produced an error, so stay quiet here.
      if (!v) throw new SyntaxProblem('', at);
      return v;
    }
    const unit = this.fields[name];
    if (unit) return this.value(this.graph.field(name), UNIT[unit]);
    if (FUNCTIONS.some((f) => f.name === name)) {
      throw new SyntaxProblem(
        `"${name}" is a function and needs inputs.`,
        at,
        `For example, ${FUNCTIONS.find((f) => f.name === name)!.usage}.`,
      );
    }
    if (['open', 'high', 'low', 'volume'].includes(name)) {
      throw new SyntaxProblem(
        `This dataset has no ${name}.`,
        at,
        `It has ${Object.keys(this.fields).join(', ')}.`,
      );
    }
    const guess = suggest(name, [...this.names.keys(), ...Object.keys(this.fields)]);
    throw new SyntaxProblem(
      `"${name}" is not defined.`,
      at,
      guess ? `Did you mean "${guess}"?` : `Columns: ${Object.keys(this.fields).join(', ')}.`,
    );
  }

  private needNumber(v: Value, at: Expr) {
    if (v.bool) {
      throw new SyntaxProblem(
        'This is true or false, not a number.',
        at,
        'Use if(test, 1, 0) to turn it into a number.',
      );
    }
  }
  private needBool(v: Value, at: Expr) {
    if (!v.bool) {
      throw new SyntaxProblem(
        'This is a number, but a true or false value is needed.',
        at,
        'Compare it with something, such as "x > 0".',
      );
    }
  }
  private needPlain(v: Value, at: Expr, what: string) {
    this.needNumber(v, at);
    if (!isPlain(v.dim)) {
      throw new SyntaxProblem(
        `${what} needs a plain number, and this is ${describe(v.dim)}.`,
        at,
        'Divide by an earlier value first, such as close / lag(close, 1).',
      );
    }
  }

  private binary(e: Extract<Expr, { kind: 'binary' }>): Value {
    const a = this.expression(e.left);
    const b = this.expression(e.right);
    const g = this.graph;
    if (e.op === 'and' || e.op === 'or') {
      this.needBool(a, e.left);
      this.needBool(b, e.right);
      return this.value(g.point(e.op, a.id, b.id), PLAIN, true);
    }
    this.needNumber(a, e.left);
    this.needNumber(b, e.right);
    switch (e.op) {
      case '*':
        return this.value(g.point('mul', a.id, b.id), {
          price: a.dim.price + b.dim.price,
          volume: a.dim.volume + b.dim.volume,
        });
      case '/':
        if (g.valueOf(b.id) === 0) throw new SyntaxProblem('This divides by zero.', e.right);
        return this.value(g.point('div', a.id, b.id), {
          price: a.dim.price - b.dim.price,
          volume: a.dim.volume - b.dim.volume,
        });
      case '^': {
        const n = g.valueOf(b.id);
        if (n === undefined) this.needPlain(a, e.left, 'A changing power');
        this.needPlain(b, e.right, 'An exponent');
        return this.value(
          g.point('pow', a.id, b.id),
          n === undefined ? PLAIN : { price: a.dim.price * n, volume: a.dim.volume * n },
        );
      }
      case '+':
      case '-':
        this.needSame(a, b, e, e.op === '+' ? 'add' : 'subtract');
        return this.value(g.point(e.op === '+' ? 'add' : 'sub', a.id, b.id), a.dim);
      default: {
        // A fixed level such as "close > 5" is allowed.
        if (!a.constant && !b.constant) this.needSame(a, b, e, 'compare');
        const [op, x, y] = (
          {
            '<': ['lt', a, b],
            '>': ['lt', b, a],
            '<=': ['le', a, b],
            '>=': ['le', b, a],
            '==': ['eq', a, b],
            '!=': ['ne', a, b],
          } as Record<string, [PointOp, Value, Value]>
        )[e.op]!;
        return this.value(g.point(op, x.id, y.id), PLAIN, true);
      }
    }
  }

  private needSame(a: Value, b: Value, at: Expr, verb: string) {
    if (same(a.dim, b.dim)) return;
    throw new SyntaxProblem(
      `Cannot ${verb} ${describe(a.dim)} and ${describe(b.dim)}.`,
      at,
      'Both sides need the same unit. A ratio such as close / lag(close, 20) is a plain number.',
    );
  }

  private call(e: Extract<Expr, { kind: 'call' }>): Value {
    const info = FUNCTIONS.find((f) => f.name === e.name);
    if (!info) {
      const guess = suggest(
        e.name,
        FUNCTIONS.map((f) => f.name),
      );
      throw new SyntaxProblem(
        `There is no function called "${e.name}".`,
        e,
        guess ? `Did you mean "${guess}"?` : undefined,
      );
    }
    const g = this.graph;
    const count = (min: number, max: number) => {
      if (e.args.length < min || e.args.length > max) {
        const need = min === max ? `${min}` : `${min} or ${max}`;
        throw new SyntaxProblem(
          `${e.name} takes ${need} input${max === 1 ? '' : 's'}, and this has ${e.args.length}.`,
          e,
          `For example, ${info.usage}.`,
        );
      }
    };
    const number = (i: number) => {
      const v = this.expression(e.args[i]!);
      this.needNumber(v, e.args[i]!);
      return v;
    };
    const varying = (i: number) => {
      const v = number(i);
      if (v.constant) throw new SyntaxProblem('This input never changes.', e.args[i]!);
      return v;
    };

    switch (e.name) {
      case 'lag':
      case 'delta':
      case 'returns': {
        count(e.name === 'returns' ? 1 : 2, 2);
        const x = varying(0);
        const n = e.args.length === 1 ? 1 : this.days(e.args[1]!, e.name === 'lag' ? 0 : 1);
        const before = g.lag(x.id, n);
        if (e.name === 'lag') return this.value(before, x.dim);
        if (e.name === 'delta') return this.value(g.point('sub', x.id, before), x.dim);
        const ratio = g.point('div', x.id, before);
        return this.value(g.point('sub', ratio, g.constant(1)), PLAIN);
      }
      case 'mean':
      case 'std':
      case 'rank':
      case 'zscore': {
        count(1, 2);
        const x = varying(0);
        const over = (f: 'mean' | 'std' | 'rank', n: number | null) =>
          n === null ? g.cross(`cs_${f}`, x.id) : g.window(`ts_${f}`, n, x.id);
        const n = e.args.length === 1 ? null : this.days(e.args[1]!, e.name === 'mean' ? 1 : 2);
        if (n === null && !isPlain(x.dim) && e.name !== 'rank') {
          this.warn(
            new SyntaxProblem(
              `This compares ${describe(x.dim)} across assets, and those levels have no common scale.`,
              e,
              'Compare returns or ratios instead.',
            ),
          );
        }
        if (e.name === 'rank') return this.value(over('rank', n), PLAIN);
        if (e.name !== 'zscore') return this.value(over(e.name as 'mean' | 'std', n), x.dim);
        const gap = g.point('sub', x.id, over('mean', n));
        return this.value(g.point('div', gap, over('std', n)), PLAIN);
      }
      case 'demean': {
        count(1, 1);
        const x = varying(0);
        return this.value(g.point('sub', x.id, g.cross('cs_mean', x.id)), x.dim);
      }
      case 'sum':
      case 'ema':
      case 'median':
      case 'highest':
      case 'lowest':
      case 'slope': {
        count(2, 2);
        const x = varying(0);
        const op = {
          sum: 'ts_sum',
          ema: 'ts_ema',
          median: 'ts_median',
          highest: 'ts_max',
          lowest: 'ts_min',
          slope: 'ts_slope',
        } as const;
        return this.value(
          g.window(op[e.name], this.days(e.args[1]!, e.name === 'slope' ? 2 : 1), x.id),
          x.dim,
        );
      }
      case 'corr':
      case 'beta': {
        count(3, 3);
        const x = varying(0);
        const y = varying(1);
        const n = this.days(e.args[2]!, 3);
        if (e.name === 'corr') return this.value(g.window('ts_corr', n, x.id, y.id), PLAIN);
        return this.value(g.window('ts_beta', n, x.id, y.id), {
          price: x.dim.price - y.dim.price,
          volume: x.dim.volume - y.dim.volume,
        });
      }
      case 'abs': {
        count(1, 1);
        const x = number(0);
        return this.value(g.point('abs', x.id), x.dim);
      }
      case 'sign': {
        count(1, 1);
        return this.value(g.point('sign', number(0).id), PLAIN);
      }
      case 'log':
      case 'exp':
      case 'tanh': {
        count(1, 1);
        const x = number(0);
        this.needPlain(x, e.args[0]!, e.name);
        return this.value(g.point(e.name, x.id), PLAIN);
      }
      case 'sqrt': {
        count(1, 1);
        const x = number(0);
        return this.value(g.point('sqrt', x.id), {
          price: x.dim.price / 2,
          volume: x.dim.volume / 2,
        });
      }
      case 'min':
      case 'max': {
        count(2, 2);
        const a = number(0);
        const b = number(1);
        this.needSame(a, b, e, 'compare');
        return this.value(g.point(e.name, a.id, b.id), a.dim);
      }
      case 'clip': {
        count(3, 3);
        const x = number(0);
        const lo = number(1);
        const hi = number(2);
        this.needSame(x, lo, e, 'compare');
        this.needSame(x, hi, e, 'compare');
        const [l, h] = [g.valueOf(lo.id), g.valueOf(hi.id)];
        if (l !== undefined && h !== undefined && l > h) {
          throw new SyntaxProblem('The lower limit is above the upper limit.', e);
        }
        return this.value(g.point('min', g.point('max', x.id, lo.id), hi.id), x.dim);
      }
      case 'if': {
        count(3, 3);
        const test = this.expression(e.args[0]!);
        this.needBool(test, e.args[0]!);
        const a = number(1);
        const b = number(2);
        this.needSame(a, b, e, 'mix');
        return this.value(g.point('if', test.id, a.id, b.id), a.dim);
      }
      default:
        throw new Error(`no rule for ${e.name}`);
    }
  }

  /** A window or lag: a fixed whole number of days that never points forward. */
  private days(e: Expr, minimum: number): number {
    const v = this.expression(e);
    const n = this.graph.valueOf(v.id);
    if (n === undefined) {
      throw new SyntaxProblem('The number of days must be fixed.', e, 'Write a number such as 20.');
    }
    if (n < 0) {
      throw new SyntaxProblem(
        `This looks ${-n} day${n === -1 ? '' : 's'} into the future.`,
        e,
        'A strategy can only use data from today or earlier.',
      );
    }
    if (!Number.isInteger(n)) {
      throw new SyntaxProblem('The number of days must be a whole number.', e);
    }
    if (n < minimum) throw new SyntaxProblem(`This needs at least ${minimum} days.`, e);
    if (n > 2520) throw new SyntaxProblem('The longest window is 2520 days, about ten years.', e);
    return n;
  }
}
