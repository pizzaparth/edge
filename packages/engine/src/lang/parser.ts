/** Recursive descent parser. */
import { ASSET_CLASSES, type AssetClass } from '../data/panel.ts';
import {
  type BinaryOp,
  DEFAULT_PORTFOLIO,
  type Expr,
  type Let,
  type PortfolioSpec,
  type Span,
  type StrategyAst,
  SyntaxProblem,
  suggest,
} from './ast.ts';
import { type Token, tokenize } from './lexer.ts';

const PRECEDENCE: Record<string, number> = {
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
const RESERVED = new Set([
  'let',
  'signal',
  'strategy',
  'because',
  'universe',
  'portfolio',
  'and',
  'or',
  'not',
]);
const STATEMENTS = ['strategy', 'because', 'universe', 'let', 'signal', 'portfolio'];

export function parse(source: string): StrategyAst {
  return new Parser(tokenize(source)).strategy();
}

/** Parse a single expression. The search uses this to read stored candidates. */
export function parseExpression(source: string): Expr {
  const p = new Parser(tokenize(source));
  const e = p.expression();
  p.endOfStatement();
  p.expectEnd();
  return e;
}

class Parser {
  private at = 0;
  private readonly tokens: Token[];
  constructor(tokens: Token[]) {
    this.tokens = tokens;
  }

  private get token(): Token {
    return this.tokens[this.at]!;
  }
  private next(): Token {
    return this.tokens[this.at++]!;
  }
  private is(text: string): boolean {
    return this.token.text === text && this.token.kind !== 'string';
  }
  private describe(t: Token): string {
    if (t.kind === 'end' || t.kind === 'newline') return 'the end of the line';
    return `"${t.text}"`;
  }
  private expect(text: string, why: string): Token {
    if (!this.is(text)) {
      throw new SyntaxProblem(
        `Expected "${text}" ${why}, found ${this.describe(this.token)}.`,
        this.token,
      );
    }
    return this.next();
  }
  private skipLines() {
    while (this.token.kind === 'newline') this.at++;
  }
  endOfStatement() {
    if (this.token.kind !== 'newline' && this.token.kind !== 'end') {
      throw new SyntaxProblem(
        `Did not expect ${this.describe(this.token)} here.`,
        this.token,
        'Each statement goes on its own line.',
      );
    }
    this.skipLines();
  }
  expectEnd() {
    if (this.token.kind !== 'end') {
      throw new SyntaxProblem(`Did not expect ${this.describe(this.token)} here.`, this.token);
    }
  }

  strategy(): StrategyAst {
    let name = '';
    let hypothesis = '';
    let universe: AssetClass[] = [];
    const lets: Let[] = [];
    let signal: Expr | undefined;
    let portfolio: PortfolioSpec | undefined;
    const seen = new Set<string>();
    this.skipLines();
    while (this.token.kind !== 'end') {
      const word = this.next();
      if (word.kind !== 'name' || !STATEMENTS.includes(word.text)) {
        const guess = suggest(word.text, STATEMENTS);
        throw new SyntaxProblem(
          `A line cannot start with ${this.describe(word)}.`,
          word,
          guess
            ? `Did you mean "${guess}"?`
            : this.is('=')
              ? `To name a value, write "let ${word.text} = ...".`
              : `Lines start with ${STATEMENTS.join(', ')}.`,
        );
      }
      if (word.text !== 'let') {
        if (seen.has(word.text)) {
          throw new SyntaxProblem(`This strategy already has a "${word.text}" line.`, word);
        }
        seen.add(word.text);
      }
      if (word.text === 'strategy') name = this.text('a name in quotes');
      else if (word.text === 'because') hypothesis = this.text('a reason in quotes');
      else if (word.text === 'universe') universe = this.universe();
      else if (word.text === 'let') lets.push(this.let(word, lets));
      else if (word.text === 'signal') signal = this.expression();
      else portfolio = this.portfolio();
      this.endOfStatement();
    }
    if (!signal) {
      throw new SyntaxProblem(
        'This strategy has no signal.',
        { start: Math.max(0, this.token.start - 1), end: this.token.end },
        'Add a line such as "signal close / lag(close, 20) - 1".',
      );
    }
    return {
      name: name || 'Untitled strategy',
      hypothesis,
      universe,
      lets,
      signal,
      portfolio: portfolio ?? { ...DEFAULT_PORTFOLIO },
    };
  }

  private text(what: string): string {
    if (this.token.kind !== 'string') {
      throw new SyntaxProblem(`Expected ${what}, found ${this.describe(this.token)}.`, this.token);
    }
    return this.next().text;
  }

  private universe(): AssetClass[] {
    const out: AssetClass[] = [];
    do {
      if (this.is(',')) this.next();
      const t = this.next();
      if (t.text === 'all') return [];
      if (!ASSET_CLASSES.includes(t.text as AssetClass)) {
        const guess = suggest(t.text, ASSET_CLASSES);
        throw new SyntaxProblem(
          `${this.describe(t)} is not an asset class.`,
          t,
          guess ? `Did you mean "${guess}"?` : `Choose from ${ASSET_CLASSES.join(', ')}, or all.`,
        );
      }
      out.push(t.text as AssetClass);
    } while (this.is(','));
    return out;
  }

  private let(word: Token, lets: Let[]): Let {
    const name = this.next();
    if (name.kind !== 'name' || RESERVED.has(name.text)) {
      throw new SyntaxProblem(`${this.describe(name)} cannot be used as a name.`, name);
    }
    if (lets.some((l) => l.name === name.text)) {
      throw new SyntaxProblem(`"${name.text}" is already defined.`, name);
    }
    this.expect('=', `after "${name.text}"`);
    const value = this.expression();
    return { name: name.text, value, start: word.start, end: value.end };
  }

  expression(minimum = 0): Expr {
    let left = this.unary();
    for (;;) {
      const op = this.token.text;
      const p = this.token.kind === 'string' ? undefined : PRECEDENCE[op];
      if (p === undefined || p <= minimum) return left;
      if (p === 4 && left.kind === 'binary' && PRECEDENCE[left.op] === 4 && !this.closed(left)) {
        throw new SyntaxProblem(
          'Comparisons cannot be chained.',
          this.token,
          'Join two comparisons with "and".',
        );
      }
      this.next();
      // Powers group to the right, everything else to the left.
      const right = this.expression(op === '^' ? p - 1 : p);
      left = {
        kind: 'binary',
        op: op as BinaryOp,
        left,
        right,
        start: left.start,
        end: right.end,
      };
    }
  }

  private closed(e: Span): boolean {
    return this.tokens[this.at - 1]!.text === ')' && this.tokens[this.at - 1]!.end > e.end;
  }

  private unary(): Expr {
    const t = this.token;
    if (this.is('-')) {
      this.next();
      const arg = this.expression(7);
      if (arg.kind === 'number') return { ...arg, value: -arg.value, start: t.start };
      return { kind: 'unary', op: '-', arg, start: t.start, end: arg.end };
    }
    if (this.is('not')) {
      this.next();
      const arg = this.expression(3);
      return { kind: 'unary', op: 'not', arg, start: t.start, end: arg.end };
    }
    return this.primary();
  }

  private primary(): Expr {
    const t = this.next();
    if (t.kind === 'number') {
      return { kind: 'number', value: t.value!, start: t.start, end: t.end };
    }
    if (t.kind === 'symbol' && t.text === '(') {
      const e = this.expression();
      this.expect(')', 'to close the bracket');
      return e;
    }
    if (t.kind === 'name' && !RESERVED.has(t.text)) {
      if (!this.is('(')) return { kind: 'name', name: t.text, start: t.start, end: t.end };
      this.next();
      const args: Expr[] = [];
      while (!this.is(')')) {
        args.push(this.expression());
        if (!this.is(')')) this.expect(',', 'between inputs');
      }
      const close = this.next();
      return { kind: 'call', name: t.text, args, start: t.start, end: close.end };
    }
    throw new SyntaxProblem(`Expected a value, found ${this.describe(t)}.`, t);
  }

  private portfolio(): PortfolioSpec {
    const spec: PortfolioSpec = { ...DEFAULT_PORTFOLIO };
    this.expect('{', 'after "portfolio"');
    this.skipLines();
    const seen = new Set<string>();
    while (!this.is('}')) {
      const key = this.next();
      const rule = SETTINGS[key.text];
      if (!rule) {
        const guess = suggest(key.text, Object.keys(SETTINGS));
        throw new SyntaxProblem(
          `${this.describe(key)} is not a portfolio setting.`,
          key,
          guess ? `Did you mean "${guess}"?` : `Settings: ${Object.keys(SETTINGS).join(', ')}.`,
        );
      }
      if (seen.has(key.text)) throw new SyntaxProblem(`"${key.text}" is set twice.`, key);
      seen.add(key.text);
      if (this.token.kind === 'newline' || this.token.kind === 'end') {
        throw new SyntaxProblem(`"${key.text}" needs a value.`, key, rule.help);
      }
      const value = this.next();
      const problem = rule.apply(spec, value);
      if (problem) throw new SyntaxProblem(problem, value, rule.help);
      if (!this.is('}')) this.endOfStatement();
    }
    this.next();
    // Reaching a volatility target usually takes more than 1x exposure in quiet markets.
    if (spec.volatility !== null && !seen.has('leverage')) spec.leverage = 4;
    return spec;
  }
}

interface Setting {
  help: string;
  apply: (spec: PortfolioSpec, token: Token) => string | undefined;
}

const choice = <K extends keyof PortfolioSpec>(key: K, options: PortfolioSpec[K][]): Setting => ({
  help: `Choose ${options.join(', ')}.`,
  apply(spec, t) {
    if (!options.includes(t.text as PortfolioSpec[K])) return `"${t.text}" is not a choice here.`;
    spec[key] = t.text as PortfolioSpec[K];
    return undefined;
  },
});
const flag = (key: 'neutral' | 'longOnly'): Setting => ({
  help: 'Write yes or no.',
  apply(spec, t) {
    if (t.text !== 'yes' && t.text !== 'no') return `Expected yes or no, found "${t.text}".`;
    spec[key] = t.text === 'yes';
    return undefined;
  },
});
const amount = (
  key: 'volatility' | 'leverage' | 'maxWeight' | 'cost' | 'impact' | 'borrow' | 'maxDrawdown',
  min: number,
  max: number,
  example: string,
  optional = false,
): Setting => ({
  help: `For example, ${example}.`,
  apply(spec, t) {
    if (optional && t.text === 'none') {
      (spec as unknown as Record<string, null>)[key] = null;
      return undefined;
    }
    if (t.kind !== 'number') return `Expected a number, found "${t.text}".`;
    if (t.value! < min || t.value! > max) {
      return `${t.text} is outside the allowed range, ${min} to ${max}.`;
    }
    spec[key] = t.value!;
    return undefined;
  },
});

export const SETTINGS: Record<string, Setting> = {
  weights: choice('weights', ['proportional', 'rank', 'equal']),
  neutral: flag('neutral'),
  long_only: flag('longOnly'),
  volatility: amount('volatility', 0.005, 1, '10%', true),
  leverage: amount('leverage', 0.01, 20, '2'),
  max_weight: amount('maxWeight', 0.001, 20, '25%'),
  rebalance: choice('rebalance', ['daily', 'weekly', 'monthly']),
  cost: amount('cost', 0, 0.05, '2bps'),
  impact: amount('impact', 0, 10, '0.1'),
  borrow: amount('borrow', 0, 0.5, '50bps'),
  max_drawdown: amount('maxDrawdown', 0.01, 1, '20%', true),
};
