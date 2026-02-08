/** Turns syntax trees back into source code, and into plain English. */
import {
  type BinaryOp,
  DEFAULT_PORTFOLIO,
  type Expr,
  type PortfolioSpec,
  type StrategyAst,
} from './ast.ts';

const LEVEL: Record<BinaryOp, number> = {
  or: 1,
  and: 2,
  '<': 4,
  '>': 4,
  '<=': 4,
  '>=': 4,
  '==': 4,
  '!=': 4,
  '+': 5,
  '-': 5,
  '*': 6,
  '/': 6,
  '^': 8,
};

const number = (v: number) => String(Number(v.toPrecision(12)));

export function printExpression(e: Expr, outer = 0): string {
  switch (e.kind) {
    case 'number':
      return e.value < 0 && outer > 5 ? `(${number(e.value)})` : number(e.value);
    case 'name':
      return e.name;
    case 'call':
      return `${e.name}(${e.args.map((a) => printExpression(a)).join(', ')})`;
    case 'unary': {
      const text =
        e.op === 'not' ? `not ${printExpression(e.arg, 4)}` : `-${printExpression(e.arg, 8)}`;
      return outer > (e.op === 'not' ? 3 : 5) ? `(${text})` : text;
    }
    case 'binary': {
      const p = LEVEL[e.op];
      const right = e.op === '^';
      const l = printExpression(e.left, right || p === 4 ? p + 1 : p);
      const r = printExpression(e.right, right ? p : p + 1);
      return p < outer ? `(${l} ${e.op} ${r})` : `${l} ${e.op} ${r}`;
    }
  }
}

const percent = (v: number) => `${number(v * 100)}%`;
const bps = (v: number) => `${number(v * 10_000)}bps`;
const yes = (v: boolean) => (v ? 'yes' : 'no');

export function printPortfolio(p: PortfolioSpec): string {
  const d = DEFAULT_PORTFOLIO;
  const lines = [`weights ${p.weights}`];
  if (p.neutral !== d.neutral) lines.push(`neutral ${yes(p.neutral)}`);
  if (p.longOnly !== d.longOnly) lines.push(`long_only ${yes(p.longOnly)}`);
  if (p.volatility !== d.volatility) lines.push(`volatility ${percent(p.volatility!)}`);
  if (p.leverage !== (p.volatility === null ? 1 : 4)) lines.push(`leverage ${number(p.leverage)}`);
  if (p.maxWeight !== d.maxWeight) lines.push(`max_weight ${percent(p.maxWeight)}`);
  lines.push(`rebalance ${p.rebalance}`, `cost ${bps(p.cost)}`);
  if (p.impact) lines.push(`impact ${number(p.impact)}`);
  if (p.borrow) lines.push(`borrow ${bps(p.borrow)}`);
  if (p.maxDrawdown !== null) lines.push(`max_drawdown ${percent(p.maxDrawdown)}`);
  return `portfolio {\n${lines.map((l) => `  ${l}`).join('\n')}\n}`;
}

export function printStrategy(s: StrategyAst): string {
  const clean = (t: string) => t.replaceAll('"', "'").replaceAll('\n', ' ');
  const head = [`strategy "${clean(s.name)}"`];
  if (s.hypothesis) head.push(`because "${clean(s.hypothesis)}"`);
  if (s.universe.length) head.push(`universe ${s.universe.join(', ')}`);
  const lets = s.lets.map((l) => `let ${l.name} = ${printExpression(l.value)}`);
  return `${[
    head.join('\n'),
    ...(lets.length ? [lets.join('\n')] : []),
    `signal ${printExpression(s.signal)}`,
    printPortfolio(s.portfolio),
  ].join('\n\n')}\n`;
}

const plural = (e: Expr | undefined, fallback = 1) => {
  const n = e?.kind === 'number' ? e.value : fallback;
  return n === 1 ? 'one day' : `${n} days`;
};

/** Describe an expression in words, for reports. */
export function explain(e: Expr): string {
  switch (e.kind) {
    case 'number':
      return number(e.value);
    case 'name':
      return e.name === 'close'
        ? 'the closing price'
        : e.name === 'volume'
          ? 'the volume'
          : ['open', 'high', 'low'].includes(e.name)
            ? `the ${e.name} price`
            : e.name;
    case 'unary':
      return e.op === 'not' ? `not (${explain(e.arg)})` : `the negative of ${explain(e.arg)}`;
    case 'binary': {
      const growth = asGrowth(e);
      if (growth) return growth;
      const word: Record<BinaryOp, string> = {
        '+': 'plus',
        '-': 'minus',
        '*': 'times',
        '/': 'divided by',
        '^': 'to the power',
        '<': 'is below',
        '>': 'is above',
        '<=': 'is at most',
        '>=': 'is at least',
        '==': 'equals',
        '!=': 'differs from',
        and: 'and',
        or: 'or',
      };
      return `${wrap(e.left)} ${word[e.op]} ${wrap(e.right)}`;
    }
    case 'call': {
      const [a, b, c] = e.args;
      const x = a ? explain(a) : '';
      const windowed = e.args.length > 1;
      switch (e.name) {
        case 'lag':
          return `${x} ${plural(b)} ago`;
        case 'delta':
          return `the change in ${x} over ${plural(b)}`;
        case 'returns':
          return `the return of ${x} over ${plural(b)}`;
        case 'mean':
          return windowed
            ? `the ${plural(b)} average of ${x}`
            : `the average across assets of ${x}`;
        case 'std':
          return windowed
            ? `the ${plural(b)} standard deviation of ${x}`
            : `the spread across assets of ${x}`;
        case 'rank':
          return windowed
            ? `the position of ${x} within its last ${plural(b)}`
            : `the rank among all assets of ${x}`;
        case 'zscore':
          return windowed
            ? `how unusual ${x} is against its last ${plural(b)}`
            : `how far ${x} is from the average asset`;
        case 'demean':
          return `${x}, minus the average across assets`;
        case 'sum':
          return `the ${plural(b)} total of ${x}`;
        case 'ema':
          return `the ${plural(b)} exponential average of ${x}`;
        case 'median':
          return `the ${plural(b)} median of ${x}`;
        case 'highest':
          return `the ${plural(b)} high of ${x}`;
        case 'lowest':
          return `the ${plural(b)} low of ${x}`;
        case 'slope':
          return `the ${plural(b)} trend of ${x}`;
        case 'corr':
          return `the ${plural(c)} correlation between ${x} and ${explain(b!)}`;
        case 'beta':
          return `the ${plural(c)} sensitivity of ${x} to ${explain(b!)}`;
        case 'abs':
          return `the size of ${x}`;
        case 'sign':
          return `the direction of ${x}`;
        case 'min':
          return `the smaller of ${x} and ${explain(b!)}`;
        case 'max':
          return `the larger of ${x} and ${explain(b!)}`;
        case 'clip':
          return `${x}, limited to between ${explain(b!)} and ${explain(c!)}`;
        case 'if':
          return `(when ${x}, ${explain(b!)}, otherwise ${explain(c!)})`;
        default:
          return `the ${e.name} of ${x}`;
      }
    }
  }
}

const wrap = (e: Expr) => (e.kind === 'binary' && !asGrowth(e) ? `(${explain(e)})` : explain(e));

/** Recognise x / lag(x, n) - 1, which reads better as a return. */
function asGrowth(e: Expr): string | undefined {
  if (e.kind !== 'binary' || e.op !== '-' || e.right.kind !== 'number' || e.right.value !== 1)
    return;
  const d = e.left;
  if (d.kind !== 'binary' || d.op !== '/' || d.right.kind !== 'call' || d.right.name !== 'lag')
    return;
  if (printExpression(d.left) !== printExpression(d.right.args[0]!)) return;
  return `the return of ${explain(d.left)} over ${plural(d.right.args[1])}`;
}

/** Replace names with their definitions, so that an expression stands alone. */
export function inline(s: StrategyAst): Expr {
  const known = new Map<string, Expr>();
  const walk = (e: Expr): Expr => {
    if (e.kind === 'name') return known.get(e.name) ?? e;
    if (e.kind === 'unary') return { ...e, arg: walk(e.arg) };
    if (e.kind === 'binary') return { ...e, left: walk(e.left), right: walk(e.right) };
    if (e.kind === 'call') return { ...e, args: e.args.map(walk) };
    return e;
  };
  for (const l of s.lets) known.set(l.name, walk(l.value));
  return walk(s.signal);
}
