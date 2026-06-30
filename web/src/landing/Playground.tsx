import { useEffect, useRef, useState } from 'react';
import { LineChart } from '../charts/LineChart.tsx';
import { engine, macroText } from '../engine/client.ts';
import type { Experiment, Language, Preview, SeriesView } from '../engine/types.ts';
import { fixed, plural } from '../format.ts';
import { Editor, type EditorHandle, Messages } from '../shared/Editor.tsx';
import { Guide } from '../shared/Guide.tsx';
import { useCompiler } from '../shared/useCompiler.ts';
import { Checks, VERDICT } from '../shared/Verdict.tsx';
import { Dial } from './Dial.tsx';
import { IDEAS, type Idea } from './ideas.ts';

const KEY = 'landing';
/** The bundled data has closing prices only. */
const COLUMNS = ['close'];
const start = (idea: Idea) => Object.fromEntries(idea.dials.map((d) => [d.key, d.start]));

/** Change a strategy and see the result at once. Every try makes luck a better explanation. */
export function Playground() {
  const [idea, setIdea] = useState(IDEAS[0]!);
  const [values, setValues] = useState(() => start(IDEAS[0]!));
  const [code, setCode] = useState<string | null>(null);
  const [ready, setReady] = useState(false);
  const [view, setView] = useState<Preview | null>(null);
  const [problem, setProblem] = useState('');
  const [tests, setTests] = useState<{ source: string; e: Experiment; series: SeriesView } | null>(
    null,
  );
  const [busy, setBusy] = useState(false);
  const [count, setCount] = useState(0);
  const [language, setLanguage] = useState<Language>();
  const editor = useRef<EditorHandle>(null);
  const tried = useRef(new Set<string>());
  const box = useRef<HTMLElement>(null);

  const source = code ?? idea.program(values);
  const { diagnostics } = useCompiler(source, ready ? KEY : null, ready && code !== null);

  // The dataset and the engine load when the playground comes near.
  useEffect(() => {
    const near = new IntersectionObserver(
      (entries) => {
        if (!entries.some((e) => e.isIntersecting)) return;
        near.disconnect();
        macroText()
          .then((text) => engine.open(KEY, { kind: 'macro' }, text))
          .then(() => {
            setReady(true);
            return engine.language();
          })
          .then(setLanguage)
          .catch((e: Error) => setProblem(e.message));
      },
      { rootMargin: '1200px' },
    );
    near.observe(box.current!);
    return () => near.disconnect();
  }, []);

  // One question at a time: while the engine works, only the newest version waits.
  const running = useRef(false);
  const wanted = useRef('');
  useEffect(() => {
    if (!ready) return;
    wanted.current = source;
    if (running.current) return;
    running.current = true;
    const next = async () => {
      for (let done = ''; done !== wanted.current; ) {
        done = wanted.current;
        const attempts = tried.current.size + (tried.current.has(done) ? 0 : 1);
        try {
          const v = await engine.preview(KEY, done, attempts);
          tried.current.add(done);
          setCount(tried.current.size);
          setView(v);
          setProblem('');
        } catch (e) {
          setProblem((e as Error).message);
        }
      }
      running.current = false;
    };
    void next();
  }, [ready, source]);

  const test = async () => {
    setBusy(true);
    try {
      const e = await engine.test(KEY, source, {
        attempts: Math.max(0, tried.current.size - 1),
        opened: [],
        tried: {},
      });
      const series = await engine.series(e.result, e.seed);
      setTests({ source, e, series });
    } catch (e) {
      setProblem((e as Error).message);
    }
    setBusy(false);
  };

  const choose = (next: Idea) => {
    setIdea(next);
    setValues(start(next));
    setCode(null);
  };

  const done = tests?.source === source ? tests : null;
  const result = done?.e.result;
  const failed = result?.checks.filter((c) => c.core && c.status !== 'pass') ?? [];
  const luck = view?.luck;
  const ruling = !luck
    ? 'How much is luck?'
    : luck.observed <= luck.hurdle
      ? 'Luck alone could do this'
      : luck.probability < 0.95
        ? 'Too close to luck to tell'
        : 'Better than luck, so far';
  const top = Math.max(1.2, (luck?.observed ?? 0) * 1.1, (luck?.hurdle ?? 0) * 1.1);
  const share = (v: number) => `${Math.min(100, Math.max(0, (v / top) * 100))}%`;

  return (
    <section ref={box} className="play" id="playground" aria-labelledby="play-title">
      <h2 id="play-title">Your turn</h2>
      <div className="ideas">
        {IDEAS.map((i) => (
          <button key={i.name} type="button" aria-pressed={i === idea} onClick={() => choose(i)}>
            {i.name}
          </button>
        ))}
      </div>

      {code === null ? (
        <p className="sentence">
          {idea.sentence.map((part) => {
            const dial = part[0] === '@' && idea.dials.find((d) => `@${d.key}` === part);
            return dial ? (
              <Dial
                key={part}
                dial={dial}
                value={values[dial.key]!}
                onChange={(v) => setValues((old) => ({ ...old, [dial.key]: v }))}
              />
            ) : (
              part
            );
          })}
        </p>
      ) : (
        <div className="write">
          <div>
            <Editor
              ref={editor}
              value={code}
              onChange={setCode}
              diagnostics={diagnostics}
              label="Strategy"
              language={language}
              columns={COLUMNS}
            />
            <Messages diagnostics={diagnostics} />
          </div>
          <Guide
            language={language}
            columns={COLUMNS}
            source={code}
            onChange={setCode}
            onInsert={(text) => editor.current?.insert(text)}
          />
        </div>
      )}
      <div className="row">
        <p className="hint">
          {code === null
            ? 'Drag a red number sideways.'
            : 'Change anything. It compiles as you type.'}
        </p>
        <button
          type="button"
          className="link"
          onClick={() => setCode(code === null ? source : null)}
        >
          {code === null ? 'Edit the code' : 'Back to the sentence'}
        </button>
      </div>

      <div className="outcome">
        <div className="curve">
          {done ? (
            <LineChart
              title="Growth of $1, with the locked years"
              days={done.series.days}
              lines={[{ name: 'Strategy', values: done.series.equity, colour: '#fff' }]}
              format={(v) => `$${fixed(v)}`}
              locked={view?.locked}
              height={340}
              log
            />
          ) : view ? (
            <LineChart
              title="Growth of $1, up to the locked years"
              days={view.days}
              lines={[{ name: 'Strategy', values: view.equity, colour: '#fff' }]}
              format={(v) => `$${fixed(v)}`}
              height={340}
              log
            />
          ) : (
            <p className="wait">{problem || 'Loading 27 years of prices'}</p>
          )}
        </div>
        <div className="luck">
          <h3>{ruling}</h3>
          <dl>
            <div>
              <dt>Your Sharpe ratio</dt>
              <dd>{fixed(luck?.observed)}</dd>
              <i className="yours" style={{ width: share(luck?.observed ?? 0) }} />
            </div>
            <div>
              <dt>Best one by luck</dt>
              <dd>{fixed(luck?.hurdle)}</dd>
              <i style={{ width: share(luck?.hurdle ?? 0) }} />
            </div>
          </dl>
          <p>
            You tried {plural(count, 'version')}. Every new one gives luck another chance, so the
            bar rises.
          </p>
          <button
            type="button"
            className="button main"
            disabled={!ready || busy || !!problem}
            onClick={test}
          >
            {busy ? 'Testing' : 'Open the locked years'}
          </button>
        </div>
      </div>
      {view && problem && (
        <p className="problem" role="alert">
          {problem}
        </p>
      )}
      <div aria-live="polite">
        {result && (
          <div className={`ruling ${result.verdict}`}>
            <h3>{VERDICT[result.verdict]}</h3>
            <p>{result.summary}</p>
            <Checks checks={failed} brief />
          </div>
        )}
      </div>
    </section>
  );
}
