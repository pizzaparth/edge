/** Random strategies: the building blocks the search is allowed to combine. */
import type { Unit } from '../data/panel.ts';
import type { BinaryOp, Expr } from '../lang/ast.ts';
import { parseExpression } from '../lang/parser.ts';
import type { Random } from '../math/random.ts';

/** Windows used by the search: days, weeks, months, and quarters up to a year. */
export const WINDOWS = [2, 3, 5, 10, 15, 21, 42, 63, 126, 189, 252];

export const num = (value: number): Expr => ({ kind: 'number', value, start: 0, end: 0 });
export const name = (n: string): Expr => ({ kind: 'name', name: n, start: 0, end: 0 });
export const call = (f: string, ...args: Expr[]): Expr => ({
  kind: 'call',
  name: f,
  args,
  start: 0,
  end: 0,
});
export const binary = (op: BinaryOp, left: Expr, right: Expr): Expr => ({
  kind: 'binary',
  op,
  left,
  right,
  start: 0,
  end: 0,
});

export interface Family {
  key: string;
  name: string;
  why: string;
  seeds: string[];
}

/** Starting points from published research. The search changes and combines them. */
export const FAMILIES: Family[] = [
  {
    key: 'momentum',
    name: 'Momentum',
    why: 'Prices that rose tend to keep rising, because investors react slowly to news.',
    seeds: [
      '(close / lag(close, 252) - 1) / std(returns(close), 63)',
      'close / mean(close, 126) - 1',
      'rank(close / lag(close, 126)) - 0.5',
      '(mean(close, 21) / mean(close, 126) - 1) / std(returns(close), 63)',
      'rank(close, 252) - 0.5',
    ],
  },
  {
    key: 'reversal',
    name: 'Mean reversion',
    why: 'Prices that moved too far too fast tend to come back, because sellers or buyers were in a hurry.',
    seeds: [
      '-zscore(close, 10)',
      '-returns(close, 5) / std(returns(close), 63)',
      '0.5 - rank(returns(close, 5))',
      '-(close / mean(close, 21) - 1)',
      '1 - close / mean(close, 1260)',
    ],
  },
  {
    key: 'arbitrage',
    name: 'Statistical arbitrage',
    why: 'When an asset drifts away from what its peers imply, the gap tends to close.',
    seeds: [
      '-demean(returns(close, 5))',
      '-sum(returns(close) - beta(returns(close), mean(returns(close)), 126) * mean(returns(close)), 10)',
      '-zscore(demean(returns(close, 10)))',
    ],
  },
  {
    key: 'risk',
    name: 'Risk premium',
    why: 'Calm assets are often underpriced for their risk, because many investors cannot borrow.',
    seeds: [
      '1 / std(returns(close), 63)',
      '0.5 - rank(std(returns(close), 126))',
      '-returns(std(returns(close), 21), 21)',
    ],
  },
  {
    key: 'season',
    name: 'Seasonality',
    why: 'Some flows repeat every year, such as harvests, heating demand, and tax dates.',
    seeds: ['returns(lag(close, 231), 21)', 'mean(returns(lag(close, 231), 21), 5)'],
  },
];

const seedCache = new Map<string, Expr>();
export function seed(text: string): Expr {
  let e = seedCache.get(text);
  if (!e) seedCache.set(text, (e = parseExpression(text)));
  return e;
}

/** Prices are kept apart from plain numbers, so that random programs pass the type checker. */
export type Kind = 'price' | 'number';

export class Grammar {
  private readonly prices: string[];
  private readonly volume: boolean;
  private readonly rng: Random;

  constructor(rng: Random, units: Record<string, Unit>) {
    this.rng = rng;
    this.prices = Object.keys(units).filter((f) => units[f] === 'price');
    this.volume = units.volume === 'volume';
  }

  window(): Expr {
    return num(this.rng.pick(WINDOWS));
  }

  grow(kind: Kind, depth: number): Expr {
    const { rng } = this;
    if (kind === 'price') {
      if (depth <= 0 || rng.chance(0.5)) {
        return name(rng.chance(0.7) ? 'close' : rng.pick(this.prices));
      }
      const f = rng.pick(['mean', 'ema', 'highest', 'lowest', 'median', 'lag']);
      return call(f, this.grow('price', depth - 1), this.window());
    }
    if (depth <= 1 || rng.chance(0.3)) return this.leaf();
    const x = () => this.grow('number', depth - 1);
    switch (rng.int(9)) {
      case 0:
      case 1:
        return binary('*', x(), x());
      case 2:
        return binary(rng.pick(['+', '-']), x(), x());
      case 3:
        return binary('/', x(), call('std', returns(this.grow('price', 0)), this.window()));
      case 4:
        return call(rng.pick(['rank', 'zscore', 'demean']), x());
      case 5:
        return call(rng.pick(['rank', 'zscore', 'mean', 'ema', 'sum']), x(), this.window());
      case 6:
        return call(rng.pick(['tanh', 'sign', 'abs']), x());
      case 7:
        return binary('-', num(0), x());
      default:
        return call('if', binary(rng.pick(['>', '<']), x(), num(0)), x(), x());
    }
  }

  private leaf(): Expr {
    const { rng } = this;
    const price = () => this.grow('price', 1);
    switch (rng.int(this.volume ? 7 : 6)) {
      case 0:
      case 1:
        return call('returns', price(), this.window());
      case 2:
        return binary('-', binary('/', price(), price()), num(1));
      case 3:
        return call('zscore', name('close'), this.window());
      case 4:
        return call('std', returns(name('close')), this.window());
      case 5:
        return call(
          'corr',
          returns(name('close')),
          call('mean', returns(name('close'))),
          num(rng.pick([63, 126, 252])),
        );
      default:
        return binary(
          '-',
          binary('/', name('volume'), call('mean', name('volume'), this.window())),
          num(1),
        );
    }
  }

  /** Change one part of an expression at random. */
  mutate(e: Expr): Expr {
    const { rng } = this;
    const spots = places(e);
    const windows = spots.filter((s) => s.kind === 'window');
    const roll = rng.uniform();
    if (roll < 0.35 && windows.length) {
      const s = rng.pick(windows);
      const now = WINDOWS.findIndex((w) => w >= (s.node as { value: number }).value);
      const next = Math.max(0, Math.min(WINDOWS.length - 1, now + rng.pick([-2, -1, 1, 2])));
      return replace(e, s.path, num(WINDOWS[next]!));
    }
    if (roll < 0.5) {
      const calls = spots.filter((s) => s.node.kind === 'call');
      if (calls.length) {
        const s = rng.pick(calls);
        const c = s.node as Extract<Expr, { kind: 'call' }>;
        const group = SWAPS.find((g) => g.includes(c.name));
        if (group)
          return replace(e, s.path, { ...c, name: rng.pick(group.filter((f) => f !== c.name)) });
      }
    }
    const typed = spots.filter((s) => s.kind !== 'window');
    if (roll < 0.62) {
      // Replace the whole with one of its parts, which keeps programs short.
      const inner = typed.filter(
        (s) => s.kind === 'number' && s.path.length && s.node.kind !== 'number',
      );
      if (inner.length) return rng.pick(inner).node;
    }
    if (roll < 0.78) {
      const wrap = rng.int(4);
      if (wrap === 0) return binary('/', e, call('std', returns(name('close')), num(63)));
      if (wrap === 1) return call('rank', e);
      if (wrap === 2) return call('ema', e, num(rng.pick([3, 5, 10, 21])));
      return binary('*', e, this.grow('number', 2));
    }
    const s = rng.pick(typed);
    return replace(e, s.path, this.grow(s.kind as Kind, 2));
  }

  /** Put a part of one expression into another, at a place that accepts the same kind. */
  cross(a: Expr, b: Expr): Expr {
    const into = this.rng.pick(places(a).filter((s) => s.kind !== 'window'));
    const from = places(b).filter((s) => s.kind === into.kind);
    return from.length ? replace(a, into.path, this.rng.pick(from).node) : a;
  }
}

const returns = (x: Expr) => call('returns', x);

const SWAPS = [
  ['mean', 'ema', 'median'],
  ['highest', 'lowest'],
  ['rank', 'zscore'],
  ['tanh', 'sign'],
];
const OF_PRICE = new Set([
  'mean',
  'ema',
  'highest',
  'lowest',
  'median',
  'lag',
  'std',
  'delta',
  'slope',
]);

interface Place {
  path: number[];
  node: Expr;
  kind: Kind | 'window';
}

export function childrenOf(e: Expr): Expr[] {
  if (e.kind === 'unary') return [e.arg];
  if (e.kind === 'binary') return [e.left, e.right];
  return e.kind === 'call' ? e.args : [];
}

function isPrice(e: Expr): boolean {
  if (e.kind === 'name') return ['open', 'high', 'low', 'close'].includes(e.name);
  return e.kind === 'call' && OF_PRICE.has(e.name) && isPrice(e.args[0]!);
}

/** Every place where a part can be swapped, with the kind of value it holds. */
export function places(e: Expr, path: number[] = []): Place[] {
  const kind = isPrice(e) ? 'price' : 'number';
  const out: Place[] = e.kind === 'name' && e.name === 'volume' ? [] : [{ path, node: e, kind }];
  if (e.kind === 'binary' && e.left.kind === 'name' && e.left.name === 'volume') return out;
  const windowed =
    e.kind === 'call' && !['min', 'max', 'if', 'clip'].includes(e.name) && e.args.length > 1;
  childrenOf(e).forEach((c, i, all) => {
    if (windowed && i === all.length - 1) out.push({ path: [...path, i], node: c, kind: 'window' });
    else if (!(c.kind === 'binary' && ['<', '>'].includes(c.op)))
      out.push(...places(c, [...path, i]));
  });
  return out;
}

export function replace(e: Expr, path: number[], next: Expr): Expr {
  if (!path.length) return next;
  const [i, ...rest] = path as [number, ...number[]];
  if (e.kind === 'unary') return { ...e, arg: replace(e.arg, rest, next) };
  if (e.kind === 'binary') {
    return i === 0
      ? { ...e, left: replace(e.left, rest, next) }
      : { ...e, right: replace(e.right, rest, next) };
  }
  if (e.kind === 'call')
    return { ...e, args: e.args.map((a, k) => (k === i ? replace(a, rest, next) : a)) };
  return e;
}

export const size = (e: Expr): number => 1 + childrenOf(e).reduce((s, c) => s + size(c), 0);
