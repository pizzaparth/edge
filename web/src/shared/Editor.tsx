/** A small editor for the Edge language: colours, underlined problems, and messages. */
import { type ReactNode, useMemo } from 'react';
import type { Diagnostic } from '../engine/types.ts';

const TOKENS =
  /(?<note>#.*|\/\/.*)|(?<text>"[^"\n]*"?)|(?<number>\d+\.?\d*(?:e[+-]?\d+)?(?:%|bps)?)|(?<word>\b(?:strategy|because|universe|let|signal|portfolio|and|or|not)\b)|(?<call>\b[a-z_]\w*(?=\())/g;

/** Split into coloured pieces, and underline the parts that have a problem. */
function paint(source: string, problems: Diagnostic[]): ReactNode[] {
  const marks = problems.map((d) => [d.start, Math.max(d.end, d.start + 1)] as const);
  const marked = (i: number) => marks.some(([a, b]) => i >= a && i < b);
  const out: ReactNode[] = [];
  const push = (from: number, to: number, kind?: string) => {
    let start = from;
    while (start < to) {
      const on = marked(start);
      let end = start + 1;
      while (end < to && marked(end) === on) end++;
      const text = source.slice(start, end);
      const body = on ? <mark>{text}</mark> : text;
      out.push(
        <span key={start} className={kind}>
          {body}
        </span>,
      );
      start = end;
    }
  };
  let last = 0;
  for (const m of source.matchAll(TOKENS)) {
    push(last, m.index);
    last = m.index + m[0].length;
    push(
      m.index,
      last,
      Object.keys(m.groups!).find((g) => m.groups![g] !== undefined),
    );
  }
  push(last, source.length);
  return out;
}

export function Editor(props: {
  value: string;
  onChange: (value: string) => void;
  onRun?: () => void;
  diagnostics: Diagnostic[];
  label: string;
}) {
  const { value, onChange, onRun, diagnostics, label } = props;
  const painted = useMemo(() => paint(value, diagnostics), [value, diagnostics]);
  return (
    <div className="editor">
      <pre aria-hidden="true">
        {painted}
        {/* Keeps the last empty line visible. */}
        {'\n'}
      </pre>
      <textarea
        aria-label={label}
        value={value}
        spellCheck={false}
        autoCapitalize="off"
        autoCorrect="off"
        onChange={(e) => onChange(e.target.value)}
        onKeyDown={(e) => {
          if (e.key === 'Enter' && (e.metaKey || e.ctrlKey)) {
            e.preventDefault();
            onRun?.();
          }
        }}
      />
    </div>
  );
}

export function Messages({ diagnostics }: { diagnostics: Diagnostic[] }) {
  return (
    <ul className="messages" aria-live="polite">
      {diagnostics.map((d) => (
        <li key={`${d.start}${d.message}`} className={d.severity}>
          <b>
            Line {d.line}: {d.message}
          </b>{' '}
          {d.hint}
        </li>
      ))}
    </ul>
  );
}
