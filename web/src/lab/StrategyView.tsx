import { useRef, useState } from 'react';
import { engine } from '../engine/client.ts';
import type { Race } from '../engine/types.ts';
import { fixed, plural, whole } from '../format.ts';
import { Editor, type EditorHandle, Messages } from '../shared/Editor.tsx';
import { Guide } from '../shared/Guide.tsx';
import { useCompiler } from '../shared/useCompiler.ts';
import { PRESETS } from './presets.ts';
import { go, useAnswer, useLab } from './state.tsx';

export function StrategyView() {
  const { data, draft, setDraft, attempts, experiments, save, setProblem } = useLab();
  const [busy, setBusy] = useState(false);
  const { diagnostics, program, fresh } = useCompiler(draft, data?.key ?? null, Boolean(data));
  const { value: language } = useAnswer(() => engine.language(), []);
  const editor = useRef<EditorHandle>(null);
  const columns = data?.info.columns ?? ['close'];
  const ready = Boolean(data && program && fresh && !busy);

  const run = async () => {
    if (!data || !ready) return;
    setBusy(true);
    setProblem('');
    try {
      const again = experiments.some(
        (e) => !e.search && e.source === draft && e.dataset.hash === data.info.hash,
      );
      const e = await engine.test(data.key, draft, again ? attempts - 1 : attempts);
      await save(e);
      go(`run/${e.id}`);
    } catch (e) {
      setProblem((e as Error).message);
    } finally {
      setBusy(false);
    }
  };

  return (
    <>
      <h1>Write a strategy</h1>
      <div className="grid write">
        <div>
          <div className="sheet">
            <Editor
              ref={editor}
              language={language}
              columns={columns}
              label="Strategy"
              value={draft}
              onChange={setDraft}
              onRun={run}
              diagnostics={diagnostics}
            />
            <Messages diagnostics={diagnostics} />
            <div className="run">
              <button type="button" className="button main" disabled={!ready} onClick={run}>
                {busy ? 'Testing' : 'Test this strategy'}
              </button>
              <label>
                <span className="hidden">Start from an example</span>
                <select
                  value=""
                  onChange={(e) => {
                    const p = PRESETS.find((x) => x.name === e.target.value);
                    if (p) setDraft(p.source);
                  }}
                >
                  <option value="">Start from an example</option>
                  {PRESETS.map((p) => (
                    <option key={p.name}>{p.name}</option>
                  ))}
                </select>
              </label>
            </div>
          </div>
          {program && fresh && (
            <section className="block">
              <h2>In words</h2>
              <p>{program.words}</p>
              <details>
                <summary>What the simulation assumes</summary>
                <ul className="plain">
                  {program.assumptions.map((a) => (
                    <li key={a}>{a}</li>
                  ))}
                </ul>
              </details>
            </section>
          )}
        </div>
        <div>
          <Guide
            language={language}
            columns={columns}
            source={draft}
            onChange={setDraft}
            onInsert={(text) => editor.current?.insert(text)}
          />
          {program && fresh && data && (
            <section className="block compiled">
              <h2>What the compiler made of it</h2>
              <pre>{program.listing.join('\n')}</pre>
              <p>
                {plural(program.operations, 'operation')}, {program.wasm.fused} of them inside{' '}
                {plural(program.wasm.loops, 'loop')}. {plural(program.wasm.bytes, 'byte')} of
                WebAssembly. It needs {plural(program.warmup, 'day')} of history.
              </p>
              <Compare key={draft + data.key} source={draft} dataset={data.key} />
            </section>
          )}
        </div>
      </div>
    </>
  );
}

/** Run both backends in this browser and compare every value. */
function Compare({ source, dataset }: { source: string; dataset: string }) {
  const [race, setRace] = useState<Race | null>(null);
  const [error, setError] = useState('');
  if (error) return <p className="note">{error}</p>;
  if (!race) {
    return (
      <button
        type="button"
        className="button small"
        onClick={() =>
          engine.race(dataset, source).then(setRace, (e: Error) => setError(e.message))
        }
      >
        Compare both backends
      </button>
    );
  }
  return (
    <p>
      {race.same === race.values
        ? `All ${whole(race.values)} values are identical.`
        : `${whole(race.values - race.same)} of ${whole(race.values)} values differ.`}{' '}
      The interpreter took {fixed(race.interpreter, 1)} ms, and the compiled strategy took{' '}
      {fixed(race.compiled, 1)} ms.
    </p>
  );
}
