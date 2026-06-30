/** Suggests what can come next in a strategy, from the reference that the engine gives. */
import type { Language } from '../engine/types.ts';

export interface Suggestion {
  /** What goes into the text. A | marks where the cursor ends up. */
  insert: string;
  name: string;
  usage: string;
  help: string;
}
export interface Offer {
  /** The part of the text that a suggestion replaces. */
  from: number;
  to: number;
  list: Suggestion[];
}

const STATEMENTS: Suggestion[] = [
  [
    'signal',
    'signal |',
    'signal trend / risk',
    'What to hold. Above zero buys, below zero sells short.',
  ],
  [
    'let',
    'let | = ',
    'let risk = std(returns(close), 63)',
    'Names a value, so that you can use it below.',
  ],
  ['portfolio', 'portfolio {\n  |\n}', 'portfolio { ... }', 'How the signal becomes trades.'],
  ['strategy', 'strategy "|"', 'strategy "My idea"', 'The name.'],
  ['because', 'because "|"', 'because "..."', 'Why it should work.'],
  ['universe', 'universe |', 'universe fx, rates', 'Trades only some kinds of asset.'],
].map(([name, insert, usage, help]) => ({ name, insert, usage, help }) as Suggestion);

const plain = (name: string, help: string, usage = name): Suggestion => ({
  name,
  insert: name,
  usage,
  help,
});

/** Blank out text in quotes and notes, and keep every position the same. */
const bare = (source: string) =>
  source.replace(/"[^"\n]*"?|#.*|\/\/.*/g, (m) => '\u0000'.repeat(m.length));

export function suggest(
  source: string,
  caret: number,
  language: Language,
  columns: string[],
  asked: boolean,
): Offer | null {
  const text = bare(source).slice(0, caret);
  if (text.endsWith('\u0000')) return null;
  const word = /[a-z_]\w*$/i.exec(text)?.[0] ?? '';
  const from = caret - word.length;
  const before = text.slice(0, from);
  if (/[\w.%]$/.test(before)) return null;
  const line = before.slice(before.lastIndexOf('\n') + 1).trim();
  const block = before.lastIndexOf('portfolio');
  const inside = block >= 0 && /^portfolio\s*\{[^}]*$/.test(before.slice(block));

  let list: Suggestion[];
  let eager = asked;
  if (inside) {
    const setting = language.settings.find((s) => s.name === line);
    if (setting) {
      list = setting.choices.map((c) => plain(c, setting.help));
      eager = true;
    } else if (line === '' || line.endsWith('{')) {
      const used = before.slice(block);
      list = language.settings
        .filter((s) => !new RegExp(`\\b${s.name}\\b`).test(used))
        .map((s) => ({ name: s.name, insert: `${s.name} `, usage: s.usage, help: s.help }));
    } else return null;
  } else if (/^(strategy|because|portfolio)\b/.test(line) || /^let\b[^=]*$/.test(line)) {
    return null;
  } else if (line.startsWith('universe')) {
    list = [...language.classes, 'all'].map((c) => plain(c, 'A kind of asset.'));
    eager ||= line === 'universe';
  } else if (line === '' && !/[-+*/^<>=,(]\s*$/.test(before)) {
    const used = bare(source);
    list = STATEMENTS.filter(
      (s) => s.name === 'let' || !new RegExp(`^\\s*${s.name}\\b`, 'm').test(used),
    );
  } else {
    const names = [...before.matchAll(/^\s*let\s+([a-z_]\w*)\s*=\s*(.*)$/gim)];
    const open = source[caret] === '(';
    list = [
      ...names.map((m) => plain(m[1]!, 'Your own value.', `${m[1]} = ${m[2]!.trim()}`)),
      ...columns.map((c) => plain(c, 'A column of the data.')),
      ...language.functions.map((f) => ({
        name: f.name,
        insert: open ? f.name : `${f.name}(|)`,
        usage: f.usage,
        help: f.help,
      })),
    ];
  }
  if (!word && !eager) return null;
  const start = word.toLowerCase();
  // A finished word needs no help, and Enter should start a new line after it.
  if (!asked && list.some((s) => s.insert === word)) return null;
  list = list.filter((s) => s.name.startsWith(start) && s.insert !== word).slice(0, 40);
  return list.length ? { from, to: caret, list } : null;
}

/** Put a setting into the portfolio block. Makes the block if there is none. */
export function withSetting(source: string, name: string, usage: string): string {
  const flat = bare(source);
  const start = flat.search(/\bportfolio\s*\{/);
  if (start < 0) return `${source.trimEnd()}\n\nportfolio {\n  ${usage}\n}\n`;
  const open = flat.indexOf('{', start);
  const close = flat.indexOf('}', open);
  if (close < 0) return `${source.trimEnd()}\n  ${usage}\n}\n`;
  const old = new RegExp(`^[ \\t]*${name}\\b.*$`, 'm').exec(flat.slice(open, close));
  if (old) {
    const at = open + old.index;
    return `${source.slice(0, at)}  ${usage}${source.slice(at + old[0].length)}`;
  }
  return `${source.slice(0, close).trimEnd()}\n  ${usage}\n${source.slice(close)}`;
}
