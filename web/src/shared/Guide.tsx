import { type ReactNode, useState } from 'react';
import type { Language } from '../engine/types.ts';
import { withSetting } from './complete.ts';

const GROUPS = {
  basics: 'Basics',
  time: 'Through time',
  assets: 'Across assets',
  math: 'Numbers',
  portfolio: 'Portfolio',
} as const;
type Group = keyof typeof GROUPS;

/** The whole language on one small page. A click puts an example into the editor. */
export function Guide(props: {
  language: Language | undefined | null;
  columns: string[];
  source: string;
  onChange: (source: string) => void;
  onInsert: (text: string) => void;
}) {
  const { language, columns, source, onChange, onInsert } = props;
  const [group, setGroup] = useState<Group>('basics');
  const field = columns.includes('close') ? 'close' : (columns[0] ?? 'close');
  /** Replace the stand-ins of a usage line, so that the example compiles. */
  const example = ({ usage, group }: { usage: string; group: string }) => {
    // Functions such as log refuse a price, but accept a price divided by a price.
    const x = group === 'math' ? `${field} / lag(${field}, 5)` : field;
    return usage.replace(/\btest\b/, `${field} > mean(${field}, 50)`).replace(/\b[xy]\b/g, x);
  };

  const basics: [code: string, help: ReactNode][] = [
    [
      'signal close / mean(close, 50) - 1',
      'The heart of a strategy: one number for each asset, each day. Above zero buys, below zero sells short. A larger number means a larger position. A price alone is refused, because prices of different assets cannot be compared. Divide it by another price, or use rank(close).',
    ],
    ['let risk = std(returns(close), 63)', 'Names a value, so that you can use it below.'],
    [
      columns.join(', ') || 'close',
      columns.length > 1
        ? 'The columns of your data. Use them by name.'
        : 'The price at the end of the day. This data has only this column.',
    ],
    ['+  -  *  /  ^', 'Arithmetic. Prices can only be added to prices.'],
    ['<  >  <=  >=  and  or  not', 'Tests, for use inside if(test, x, y).'],
    [
      'lag(close, 5)',
      'The value five days ago. A negative number would read the future, so it is refused.',
    ],
    ['portfolio { ... }', 'How the signal becomes trades. Every setting is in the last tab.'],
    [
      `universe ${language?.classes.slice(0, 2).join(', ') ?? 'equity, fx'}`,
      `Trades only some kinds: ${language?.classes.join(', ')}.`,
    ],
    ['strategy "..."  because "..."', 'A name, and the reason why it should work.'],
    ['# note', 'Edge ignores the rest of the line.'],
  ];

  return (
    <section className="guide" aria-label="Language guide">
      <fieldset className="tabs">
        <legend className="hidden">Parts of the language</legend>
        {(Object.keys(GROUPS) as Group[]).map((g) => (
          <button type="button" key={g} aria-pressed={g === group} onClick={() => setGroup(g)}>
            {GROUPS[g]}
          </button>
        ))}
      </fieldset>
      <dl tabIndex={0}>
        {group === 'basics' &&
          basics.map(([code, help]) => (
            <div key={code}>
              <dt>{code}</dt>
              <dd>{help}</dd>
            </div>
          ))}
        {language?.functions
          .filter((f) => f.group === group)
          .map((f) => (
            <div key={f.name}>
              <dt>
                <button type="button" title="Insert" onClick={() => onInsert(example(f))}>
                  {f.usage}
                </button>
              </dt>
              <dd>{f.help}</dd>
            </div>
          ))}
        {group === 'portfolio' &&
          language?.settings.map((s) => (
            <div key={s.name}>
              <dt>
                <button
                  type="button"
                  title="Insert"
                  onClick={() => onChange(withSetting(source, s.name, s.usage))}
                >
                  {s.usage}
                </button>
              </dt>
              <dd>{s.help}</dd>
            </div>
          ))}
      </dl>
      <p className="hint">
        {group === 'basics'
          ? 'Suggestions appear while you type. Ctrl + Space shows all of them.'
          : 'Click an example to insert it.'}
      </p>
    </section>
  );
}
