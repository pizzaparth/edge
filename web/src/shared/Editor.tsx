/** A small editor for the Edge language: colours, suggestions, and underlined problems. */
import {
  type KeyboardEvent,
  type ReactNode,
  type Ref,
  useId,
  useImperativeHandle,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
} from 'react';
import type { Diagnostic, Language } from '../engine/types.ts';
import { type Offer, suggest } from './complete.ts';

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

/** Where a character of the coloured copy is on the screen, measured from the editor. */
function locate(box: HTMLElement, offset: number): { left: number; top: number } {
  const walker = document.createTreeWalker(box.querySelector('pre')!, NodeFilter.SHOW_TEXT);
  let left = offset;
  for (let node = walker.nextNode(); node; node = walker.nextNode()) {
    const { length } = node as Text;
    if (left < length) {
      const range = document.createRange();
      range.setStart(node, left);
      range.setEnd(node, left + 1);
      const at = range.getClientRects()[0] ?? range.getBoundingClientRect();
      const base = box.getBoundingClientRect();
      return { left: at.left - base.left, top: at.bottom - base.top };
    }
    left -= length;
  }
  return { left: 0, top: 0 };
}

/** Is the cursor before a bracket that already closes an open one? */
function closed(value: string, { selectionStart: at, selectionEnd: end }: HTMLTextAreaElement) {
  const count = (c: string) => value.split(c).length;
  return at === end && value[at] === ')' && count('(') === count(')');
}

export interface EditorHandle {
  /** Put text at the cursor. */
  insert: (text: string) => void;
}

export function Editor(props: {
  value: string;
  onChange?: (value: string) => void;
  onRun?: () => void;
  diagnostics: Diagnostic[];
  label: string;
  /** Turns on suggestions while typing. */
  language?: Language | null | undefined;
  columns?: string[];
  ref?: Ref<EditorHandle>;
}) {
  const { value, onChange, onRun, diagnostics, label, language, columns = [] } = props;
  const painted = useMemo(() => paint(value, diagnostics), [value, diagnostics]);
  const box = useRef<HTMLDivElement>(null);
  const area = useRef<HTMLTextAreaElement>(null);
  const caret = useRef<number | null>(null);
  const list = useId();
  const [offer, setOffer] = useState<(Offer & { at: number; left: number; top: number }) | null>(
    null,
  );

  // React moves the cursor to the end when the text changes from outside.
  useLayoutEffect(() => {
    if (caret.current === null) return;
    area.current!.focus();
    area.current!.setSelectionRange(caret.current, caret.current);
    caret.current = null;
  });

  const look = (asked = false) => {
    const node = area.current!;
    const found =
      language && node.selectionStart === node.selectionEnd
        ? suggest(node.value, node.selectionStart, language, columns, asked)
        : null;
    setOffer(found && { ...found, at: 0, left: 0, top: 0 });
  };

  // The list goes below the word, once the coloured copy holds the new text.
  const from = offer?.from;
  // biome-ignore lint/correctness/useExhaustiveDependencies: the text decides where the word is
  useLayoutEffect(() => {
    if (from === undefined) return;
    const { left, top } = locate(box.current!, from);
    const room = box.current!.clientWidth - 330;
    setOffer((o) => o && { ...o, left: Math.max(0, Math.min(left, room)), top });
  }, [from, value]);

  const put = (start: number, end: number, text: string) => {
    const mark = text.indexOf('|');
    const clean = text.replace('|', '');
    caret.current = start + (mark < 0 ? clean.length : mark);
    setOffer(null);
    onChange?.(value.slice(0, start) + clean + value.slice(end));
  };
  const take = (index: number) => offer && put(offer.from, offer.to, offer.list[index]!.insert);

  useImperativeHandle(props.ref, () => ({
    insert: (text) => put(area.current!.selectionStart, area.current!.selectionEnd, text),
  }));

  const onKeyDown = (e: KeyboardEvent) => {
    const { key } = e;
    if (key === 'Enter' && (e.metaKey || e.ctrlKey)) onRun?.();
    else if (key === ' ' && e.ctrlKey) look(true);
    else if (key === ')' && closed(value, area.current!)) {
      // The bracket is already there, so step over it.
      const at = area.current!.selectionStart + 1;
      area.current!.setSelectionRange(at, at);
      setOffer(null);
    } else if (offer && (key === 'ArrowDown' || key === 'ArrowUp')) {
      const n = offer.list.length;
      setOffer({ ...offer, at: (offer.at + (key === 'ArrowDown' ? 1 : n - 1)) % n });
    } else if (offer && (key === 'Enter' || key === 'Tab')) take(offer.at);
    else if (offer && key === 'Escape') setOffer(null);
    else {
      if (/^(Arrow|Home|End|Page)/.test(key)) setOffer(null);
      return;
    }
    e.preventDefault();
  };

  const chosen = offer?.list[offer.at];
  return (
    <div className="editor" ref={box}>
      <pre aria-hidden="true">
        {painted}
        {/* Keeps the last empty line visible. */}
        {'\n'}
      </pre>
      <textarea
        ref={area}
        aria-label={label}
        aria-autocomplete={language ? 'list' : undefined}
        aria-controls={offer ? list : undefined}
        aria-activedescendant={offer ? `${list}-${offer.at}` : undefined}
        value={value}
        readOnly={!onChange}
        spellCheck={false}
        autoCapitalize="off"
        autoCorrect="off"
        onChange={(e) => {
          onChange?.(e.target.value);
          look();
        }}
        onBlur={() => setOffer(null)}
        onPointerDown={() => setOffer(null)}
        onKeyDown={onKeyDown}
      />
      {offer && chosen && (
        <div className="suggest" style={{ left: offer.left, top: offer.top }}>
          <div role="listbox" id={list} aria-label="Suggestions">
            {offer.list.map((s, i) => (
              // biome-ignore lint/a11y/useKeyWithClickEvents: the text area handles the keys
              // biome-ignore lint/a11y/useFocusableInteractive: focus stays in the text area
              <div
                key={s.name}
                id={`${list}-${i}`}
                role="option"
                aria-selected={i === offer.at}
                ref={i === offer.at ? (node) => node?.scrollIntoView({ block: 'nearest' }) : null}
                onMouseDown={(e) => e.preventDefault()}
                onClick={() => take(i)}
              >
                {s.name}
              </div>
            ))}
          </div>
          <p>
            <code>{chosen.usage}</code>
            {chosen.help}
          </p>
        </div>
      )}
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
