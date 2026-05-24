import { useEffect, useRef, useState } from 'react';
import { COLOURS } from '../charts/frame.tsx';
import { Scatter } from '../charts/Scatter.tsx';
import { engine } from '../engine/client.ts';
import type { Spec, Trial } from '../engine/types.ts';
import { fixed, plural, whole } from '../format.ts';
import { go, useAnswer, useLab } from './state.tsx';

const SPEC: Spec = {
  weights: 'proportional',
  neutral: false,
  longOnly: false,
  volatility: 0.1,
  leverage: 4,
  maxWeight: 1,
  rebalance: 'weekly',
  cost: 0.0002,
  impact: 0,
  borrow: 0,
  maxDrawdown: null,
};

export function SearchView() {
  const { data, attempts, save, setProblem } = useLab();
  const { value: language } = useAnswer(() => engine.language(), []);
  const families = language?.families ?? [];
  const [off, setOff] = useState<string[]>([]);
  const [budget, setBudget] = useState(1000);
  const [seed, setSeed] = useState(1);
  const [cost, setCost] = useState(2);
  const [neutral, setNeutral] = useState(false);
  const [trials, setTrials] = useState<Trial[]>([]);
  const [best, setBest] = useState<number | null>(null);
  const [state, setState] = useState<'idle' | 'running' | 'judging'>('idle');
  const stop = useRef(false);

  // Leaving the page ends the search.
  useEffect(
    () => () => {
      stop.current = true;
    },
    [],
  );

  const run = async () => {
    if (!data) return;
    stop.current = false;
    setProblem('');
    setTrials([]);
    setBest(null);
    setState('running');
    try {
      await engine.searchStart(data.key, {
        budget,
        seed,
        families: off.length ? families.map((f) => f.key).filter((k) => !off.includes(k)) : [],
        spec: { ...SPEC, cost: cost / 10_000, neutral },
      });
      let all: Trial[] = [];
      let shown = 0;
      for (;;) {
        const step = await engine.searchStep();
        all = all.concat(step.fresh);
        const time = performance.now();
        if (time - shown > 120 || !step.more) {
          shown = time;
          setTrials(all);
          setBest(step.best);
        }
        if (!step.more) break;
        // A search that stops early could not be repeated, so its result is not judged or kept.
        if (stop.current) {
          setState('idle');
          return;
        }
      }
      setState('judging');
      const { experiment } = await engine.searchFinish(data.key, attempts, seed);
      await save(experiment);
      go(`run/${experiment.id}`);
    } catch (e) {
      setProblem((e as Error).message);
    }
    setState('idle');
  };

  const running = state !== 'idle';
  const leader = best === null ? undefined : trials[best];
  const colour = (family: string) =>
    COLOURS[
      Math.max(
        0,
        families.findIndex((f) => f.key === family),
      ) % COLOURS.length
    ]!;
  const dots = trials.map((t) => ({
    x: t.train,
    y: t.validation,
    colour: colour(t.family),
    label: t.signal,
    strong: t.id === best,
  }));
  return (
    <>
      <h1>Search for strategies</h1>
      <p className="lead">
        Genetic programming starts from known ideas, then changes and combines them. Every attempt
        is counted, and the best one is judged against all of them.
      </p>
      <div className="grid search">
        <form
          onSubmit={(e) => {
            e.preventDefault();
            run();
          }}
        >
          <fieldset disabled={running}>
            <legend>Start from</legend>
            {families.map((f) => (
              <label key={f.key} className="check">
                <input
                  type="checkbox"
                  checked={!off.includes(f.key)}
                  onChange={(e) =>
                    setOff(e.target.checked ? off.filter((k) => k !== f.key) : [...off, f.key])
                  }
                />
                <span>
                  <b>{f.name}</b>
                  {f.why}
                </span>
              </label>
            ))}
          </fieldset>
          <fieldset disabled={running} className="fields">
            <legend>Settings</legend>
            <label>
              Strategies to try
              <select value={budget} onChange={(e) => setBudget(Number(e.target.value))}>
                {[200, 500, 1000, 2000, 5000].map((n) => (
                  <option key={n} value={n}>
                    {whole(n)}
                  </option>
                ))}
              </select>
            </label>
            <label>
              Cost of each trade
              <select value={cost} onChange={(e) => setCost(Number(e.target.value))}>
                {[0, 1, 2, 5, 10].map((n) => (
                  <option key={n} value={n}>
                    {n === 0 ? 'Free' : `${n / 100}%`}
                  </option>
                ))}
              </select>
            </label>
            <label>
              Seed
              <input
                type="number"
                min="1"
                max="999999"
                value={seed}
                onChange={(e) =>
                  setSeed(Math.min(999999, Math.max(1, Math.round(+e.target.value))))
                }
              />
            </label>
            <label className="check">
              <input
                type="checkbox"
                checked={neutral}
                onChange={(e) => setNeutral(e.target.checked)}
              />
              <span>Equal amounts bought and sold short</span>
            </label>
          </fieldset>
          {state === 'running' ? (
            <button
              type="button"
              className="button"
              onClick={() => {
                stop.current = true;
              }}
            >
              Stop
            </button>
          ) : (
            <button
              type="submit"
              className="button main"
              disabled={!data || running || (families.length > 0 && off.length === families.length)}
            >
              {state === 'judging' ? 'Judging the best one' : 'Start the search'}
            </button>
          )}
        </form>
        <div>
          {trials.length === 0 ? (
            <div className="empty">
              <p>
                Each attempt will appear here as a dot. Those far to the right looked good on the
                data they were made from. Watch how few of them are also high.
              </p>
            </div>
          ) : (
            <>
              <div className="progress">
                <progress value={trials.length} max={budget} aria-label="Attempts made" />
                <span role="status">
                  {plural(trials.length, 'attempt')}, generation {trials.at(-1)!.generation}
                </span>
              </div>
              <Scatter
                title="Every attempt"
                dots={dots}
                xName="Sharpe on the data used for fitting"
                yName="Sharpe on the years after"
                format={(v) => fixed(v, 1)}
                keys={families.map((f) => ({ name: f.name, colour: colour(f.key) }))}
                height={440}
                diagonal
              />
              {leader && (
                <p>
                  Best so far: Sharpe {fixed(leader.train)} while fitting, then{' '}
                  {fixed(leader.validation)}.<code className="signal">{leader.signal}</code>
                </p>
              )}
            </>
          )}
        </div>
      </div>
    </>
  );
}
