/** Syntax tree of the Edge strategy language. Positions are character offsets in the source. */
import type { AssetClass } from '../data/panel.ts';

export interface Span {
  start: number;
  end: number;
}

export type BinaryOp =
  '+' | '-' | '*' | '/' | '^' | '<' | '>' | '<=' | '>=' | '==' | '!=' | 'and' | 'or';

export type Expr = Span &
  (
    | { kind: 'number'; value: number; text?: string }
    | { kind: 'name'; name: string }
    | { kind: 'unary'; op: '-' | 'not'; arg: Expr }
    | { kind: 'binary'; op: BinaryOp; left: Expr; right: Expr }
    | { kind: 'call'; name: string; args: Expr[] }
  );

export interface Let extends Span {
  name: string;
  value: Expr;
}

export interface PortfolioSpec {
  /** How a signal becomes weights. */
  weights: 'proportional' | 'rank' | 'equal';
  neutral: boolean;
  longOnly: boolean;
  /** Annual volatility to aim for. Null keeps gross exposure at `leverage`. */
  volatility: number | null;
  /** Largest sum of absolute weights. */
  leverage: number;
  maxWeight: number;
  rebalance: 'daily' | 'weekly' | 'monthly';
  /** Commission and half the spread, as a share of the traded amount. */
  cost: number;
  /** Market impact: cost of trading one day's volume, in units of daily volatility. */
  impact: number;
  /** Yearly fee on short positions. */
  borrow: number;
  /** Stop trading for a quarter after losing this share from the peak. Null turns it off. */
  maxDrawdown: number | null;
}

export const DEFAULT_PORTFOLIO: PortfolioSpec = {
  weights: 'proportional',
  neutral: false,
  longOnly: false,
  volatility: null,
  leverage: 1,
  maxWeight: 1,
  rebalance: 'weekly',
  cost: 0.0002,
  impact: 0,
  borrow: 0,
  maxDrawdown: null,
};

export interface StrategyAst {
  name: string;
  hypothesis: string;
  universe: AssetClass[];
  lets: Let[];
  signal: Expr;
  portfolio: PortfolioSpec;
}

export interface Diagnostic extends Span {
  severity: 'error' | 'warning';
  message: string;
  hint?: string;
  line: number;
  column: number;
}

export class SyntaxProblem extends Error {
  readonly span: Span;
  readonly hint: string | undefined;
  constructor(message: string, span: Span, hint?: string) {
    super(message);
    this.span = { start: span.start, end: span.end };
    this.hint = hint;
  }
}

export function locate(source: string, offset: number): { line: number; column: number } {
  const before = source.slice(0, offset);
  const line = before.split('\n').length;
  return { line, column: offset - before.lastIndexOf('\n') };
}

/** The closest known word, if it is close enough to be a likely typo. */
export function suggest(word: string, known: Iterable<string>): string | undefined {
  let best: string | undefined;
  let bestDistance = Math.max(1, Math.floor(word.length / 3)) + 1;
  for (const k of known) {
    const d = editDistance(word.toLowerCase(), k.toLowerCase());
    if (d < bestDistance) {
      bestDistance = d;
      best = k;
    }
  }
  return best;
}

/** Edits needed to turn one word into another. Swapping two neighbours counts as one. */
function editDistance(a: string, b: string): number {
  const d = Array.from({ length: a.length + 1 }, (_, i) =>
    Array.from({ length: b.length + 1 }, (_, j) => (i === 0 ? j : j === 0 ? i : 0)),
  );
  for (let i = 1; i <= a.length; i++) {
    for (let j = 1; j <= b.length; j++) {
      const change = a[i - 1] === b[j - 1] ? 0 : 1;
      let best = Math.min(d[i - 1]![j]! + 1, d[i]![j - 1]! + 1, d[i - 1]![j - 1]! + change);
      if (i > 1 && j > 1 && a[i - 1] === b[j - 2] && a[i - 2] === b[j - 1]) {
        best = Math.min(best, d[i - 2]![j - 2]! + 1);
      }
      d[i]![j] = best;
    }
  }
  return d[a.length]![b.length]!;
}
