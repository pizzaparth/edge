import { useMemo, useState } from 'react';
import { LineChart } from '../charts/LineChart.tsx';
import { engine } from '../engine/client.ts';
import type { Entry, Experiment, Verdict } from '../engine/types.ts';
import { fixed, plural, whole } from '../format.ts';
import { VERDICT } from '../shared/Verdict.tsx';
import { useLab } from './state.tsx';

const MOST = 5;

export function Notebook() {
  const { experiments, place, save, remove, setProblem } = useLab();
  const [show, setShow] = useState<Verdict | 'all'>('all');
  const [chosen, setChosen] = useState<string[]>([]);
  const [asking, setAsking] = useState('');
  const rows = experiments.filter((e) => show === 'all' || e.result.verdict === show);
  const compared = experiments.filter((e) => chosen.includes(e.id));
  const count = (v: Verdict) => experiments.filter((e) => e.result.verdict === v).length;

  const load = async (files: FileList | null) => {
    setProblem('');
    for (const file of files ?? []) {
      try {
        await save(await engine.read(await file.text()));
      } catch (e) {
        setProblem(`${file.name}: ${(e as Error).message}`);
      }
    }
  };
  return (
    <>
      <h1>Notebook</h1>
      <p className="lead">
        Everything you tried, including what failed. Failures matter, because they are the reason to
        doubt the next success. {place && `Kept in ${place}.`}
      </p>
      <div className="actions">
        <fieldset className="tabs">
          <legend className="hidden">Show</legend>
          {(['all', 'survives', 'inconclusive', 'rejected'] as const).map((v) => (
            <button type="button" key={v} aria-pressed={show === v} onClick={() => setShow(v)}>
              {v === 'all' ? `All ${whole(experiments.length)}` : `${VERDICT[v]} ${count(v)}`}
            </button>
          ))}
        </fieldset>
        <label className="button small file">
          Add from a file
          <input
            type="file"
            accept=".json,application/json"
            multiple
            onChange={(e) => {
              load(e.target.files);
              e.target.value = '';
            }}
          />
        </label>
      </div>
      {compared.length > 1 && <Compare experiments={compared} />}
      {rows.length === 0 ? (
        <div className="empty">
          <p>
            {experiments.length ? (
              'No experiment has this verdict.'
            ) : (
              <>
                Nothing here yet. <a href="#/strategy">Write a strategy</a> or{' '}
                <a href="#/search">start a search</a>.
              </>
            )}
          </p>
        </div>
      ) : (
        <div className="scroll">
          <table className="pick notebook">
            <thead>
              <tr>
                <th scope="col">Compare</th>
                <th scope="col">Name</th>
                <th scope="col">Verdict</th>
                <th scope="col" className="n">
                  Sharpe
                </th>
                <th scope="col" className="n">
                  Locked years
                </th>
                <th scope="col" className="n">
                  Attempts
                </th>
                <th scope="col">Data</th>
                <th scope="col">When</th>
                <th scope="col">
                  <span className="hidden">Actions</span>
                </th>
              </tr>
            </thead>
            <tbody>
              {rows.map((e) => (
                <tr key={e.id} className={chosen.includes(e.id) ? 'on' : ''}>
                  <td>
                    <input
                      type="checkbox"
                      aria-label={`Compare ${e.name}`}
                      checked={chosen.includes(e.id)}
                      disabled={!chosen.includes(e.id) && chosen.length === MOST}
                      onChange={(x) =>
                        setChosen(
                          x.target.checked ? [...chosen, e.id] : chosen.filter((c) => c !== e.id),
                        )
                      }
                    />
                  </td>
                  <td>
                    <a href={`#/run/${e.id}`}>{e.name}</a>
                  </td>
                  <td className={`word ${e.result.verdict}`}>{VERDICT[e.result.verdict]}</td>
                  <td className="n">{fixed(e.result.research.sharpe)}</td>
                  <td className="n">{fixed(e.result.later.sharpe)}</td>
                  <td className="n">{whole(e.attempts)}</td>
                  <td>{e.dataset.name}</td>
                  <td>{e.created.slice(0, 16).replace('T', ' ')}</td>
                  <td>
                    {asking === e.id ? (
                      <>
                        <button type="button" className="link bad" onClick={() => remove(e.id)}>
                          Remove for good
                        </button>{' '}
                        <button type="button" className="link" onClick={() => setAsking('')}>
                          Keep
                        </button>
                      </>
                    ) : (
                      <button type="button" className="link" onClick={() => setAsking(e.id)}>
                        Remove
                      </button>
                    )}
                  </td>
                </tr>
              ))}
            </tbody>
          </table>
          <p className="soft">
            Removing an experiment does not lower the count of attempts. You have still seen its
            result.
          </p>
        </div>
      )}
      <Log />
    </>
  );
}

const KIND = { search: 'Search', test: 'Strategy', started: 'Search, not finished' };

/** Everything that was tried on the open market, also what is no longer in the notebook. */
function Log() {
  const { data, ledger, past, experiments } = useLab();
  const [all, setAll] = useState(false);
  if (!data || past.attempts === 0) return null;
  // The same thing tried twice counts once. Show its last line, or the finished one.
  const lines = new Map<string, Entry>();
  for (const l of ledger.filter((x) => x.market === data.info.market)) {
    const seen = lines.get(l.tried);
    if (!seen || l.kind !== 'started' || seen.kind === 'started') lines.set(l.tried, l);
  }
  const rows = [...lines.values()].sort((a, b) => b.created.localeCompare(a.created));
  const kept = new Set(experiments.map((e) => e.id));
  return (
    <section className="block log">
      <h2>Every attempt on this market</h2>
      <p>
        {data.info.name}: {plural(past.attempts, 'attempt')}, and{' '}
        {plural(past.opened.length, 'strategy', 'strategies')} shown the locked years. Each one
        raises the bar for the next. This log cannot be edited here.
      </p>
      <div className="scroll">
        <table>
          <thead>
            <tr>
              <th scope="col">When</th>
              <th scope="col">What</th>
              <th scope="col">Name</th>
              <th scope="col" className="n">
                Attempts
              </th>
              <th scope="col">Locked years</th>
            </tr>
          </thead>
          <tbody>
            {rows.slice(0, all ? undefined : 10).map((l) => (
              <tr key={l.tried}>
                <td>{l.created.slice(0, 16).replace('T', ' ')}</td>
                <td>{KIND[l.kind]}</td>
                <td>
                  {kept.has(l.id) ? <a href={`#/run/${l.id}`}>{l.name}</a> : l.name}
                  {l.kind !== 'started' && !kept.has(l.id) && ', removed'}
                </td>
                <td className="n">{whole(l.attempts)}</td>
                <td>{l.opened ? 'Opened' : 'Not opened'}</td>
              </tr>
            ))}
          </tbody>
        </table>
      </div>
      {!all && rows.length > 10 && (
        <button type="button" className="button small" onClick={() => setAll(true)}>
          Show all {whole(rows.length)}
        </button>
      )}
    </section>
  );
}

function Compare({ experiments }: { experiments: Experiment[] }) {
  const lines = useMemo(() => {
    // Weekly points on the days that all of them cover.
    const from = Math.max(...experiments.map((e) => e.result.days[0]!));
    const to = Math.min(...experiments.map((e) => e.result.days.at(-1)!));
    const days = experiments[0]!.result.days.filter((d, i) => d >= from && d <= to && i % 7 === 0);
    const values = experiments.map((e) => {
      const out: number[] = [];
      let equity = 1;
      let i = 0;
      for (const day of days) {
        for (; i < e.result.days.length && e.result.days[i]! <= day; i++) {
          if (e.result.days[i]! > from) equity *= 1 + e.result.returns[i]!;
        }
        out.push(equity);
      }
      return out;
    });
    return { days, values };
  }, [experiments]);
  if (lines.days.length < 10) {
    return (
      <p className="note">These results do not cover the same years, so they cannot be compared.</p>
    );
  }
  const names = new Map<string, number>();
  return (
    <section className="block">
      <LineChart
        title={`Growth of 1 dollar, ${plural(experiments.length, 'strategy', 'strategies')}`}
        days={lines.days}
        lines={experiments.map((e, i) => {
          const seen = (names.get(e.name) ?? 0) + 1;
          names.set(e.name, seen);
          return { name: seen > 1 ? `${e.name} (${seen})` : e.name, values: lines.values[i]! };
        })}
        format={(v) => fixed(v)}
        height={320}
        log
      />
    </section>
  );
}
