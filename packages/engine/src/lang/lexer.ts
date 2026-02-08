import { type Span, SyntaxProblem } from './ast.ts';

export interface Token extends Span {
  kind: 'number' | 'name' | 'string' | 'symbol' | 'newline' | 'end';
  text: string;
  value?: number;
}

const SYMBOLS = [
  '<=',
  '>=',
  '==',
  '!=',
  '+',
  '-',
  '*',
  '/',
  '^',
  '<',
  '>',
  '(',
  ')',
  '{',
  '}',
  ',',
  '=',
];
/** After one of these, a line break does not end the statement. */
const OPEN_ENDED = new Set([
  '+',
  '-',
  '*',
  '/',
  '^',
  '<',
  '>',
  '<=',
  '>=',
  '==',
  '!=',
  '=',
  ',',
  'and',
  'or',
  'not',
]);
/** A line that starts with one of these continues the line above. */
const CONTINUES = /^\s*(?:[+*/^<>]|==|!=|and\b|or\b)/;

export function tokenize(source: string): Token[] {
  const tokens: Token[] = [];
  let depth = 0;
  let i = 0;
  const push = (kind: Token['kind'], start: number, text: string, value?: number) =>
    tokens.push({ kind, text, start, end: i, ...(value !== undefined && { value }) });
  while (i < source.length) {
    const c = source[i]!;
    const start = i;
    if (c === '\n') {
      i++;
      const last = tokens.at(-1);
      if (depth > 0 || !last || last.kind === 'newline' || OPEN_ENDED.has(last.text)) continue;
      let rest = i;
      while (/\s/.test(source[rest] ?? '')) rest++;
      if (CONTINUES.test(source.slice(rest, rest + 6))) continue;
      push('newline', start, '\n');
    } else if (/\s/.test(c)) {
      i++;
    } else if (c === '#' || source.startsWith('//', i)) {
      while (i < source.length && source[i] !== '\n') i++;
    } else if (c === '"') {
      i++;
      while (i < source.length && source[i] !== '"' && source[i] !== '\n') i++;
      if (source[i] !== '"') {
        throw new SyntaxProblem('This text has no closing quote.', { start, end: i });
      }
      i++;
      push('string', start, source.slice(start + 1, i - 1));
    } else if (/[0-9.]/.test(c)) {
      const m = /^(?:\d+\.?\d*|\.\d+)(?:[eE][+-]?\d+)?/.exec(source.slice(i));
      if (!m) throw new SyntaxProblem('A lone dot is not a number.', { start, end: i + 1 });
      i += m[0].length;
      let value = Number(m[0]);
      if (source[i] === '%') {
        value /= 100;
        i++;
      } else if (source.startsWith('bps', i)) {
        value /= 10_000;
        i += 3;
      } else if (/[A-Za-z_]/.test(source[i] ?? '')) {
        while (/\w/.test(source[i] ?? '')) i++;
        throw new SyntaxProblem(
          `"${source.slice(start, i)}" is not a number.`,
          { start, end: i },
          'The units are % and bps.',
        );
      }
      push('number', start, source.slice(start, i), value);
    } else if (/[A-Za-z_]/.test(c)) {
      while (/\w/.test(source[i] ?? '')) i++;
      push('name', start, source.slice(start, i));
    } else {
      const symbol = SYMBOLS.find((s) => source.startsWith(s, i));
      if (!symbol) {
        throw new SyntaxProblem(`"${c}" has no meaning here.`, { start, end: i + 1 });
      }
      i += symbol.length;
      if (symbol === '(') depth++;
      if (symbol === ')') depth = Math.max(0, depth - 1);
      push('symbol', start, symbol);
    }
  }
  push('newline', i, '\n');
  push('end', i, '');
  return tokens;
}
