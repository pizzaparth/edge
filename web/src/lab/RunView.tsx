import { useState } from 'react';
import { Bars, Columns, Histogram } from '../charts/Bars.tsx';
import { COLOURS, GAIN, LOSS } from '../charts/frame.tsx';
import { LineChart } from '../charts/LineChart.tsx';
import { Scatter } from '../charts/Scatter.tsx';
import { engine } from '../engine/client.ts';
import type { Experiment, Metrics, Outcome, Rolling, SeriesView } from '../engine/types.ts';
import { date, fixed, percent, plural, whole } from '../format.ts';
import { Editor } from '../shared/Editor.tsx';
import { Checks, Verdict } from '../shared/Verdict.tsx';
import { download } from './files.ts';
import { go, useAnswer, useLab } from './state.tsx';

export function RunView({ id }: { id: string }) {
  const { experiments } = useLab();
  const e = experiments.find((x) => x.id === id);
  if (!e) {
    return (
      <>
        <h1>Result</h1>
        <p>
          This experiment is not in your notebook. <a href="#/notebook">See all experiments</a>
        </p>
      </>
    );
  }
  return <Result key={e.id} e={e} />;
}

function Result({ e }: { e: Experiment }) {
  const r = e.result;
  const { value: s, error } = useAnswer(() => engine.series(r, e.seed), [e.id]);
  const locked = r.days[r.range.locked - r.range.start];
  return (
    <>
      <h1>{e.name}</h1>
      <p className="lead">
        {e.search
          ? `The best of ${whole(e.search.trials.length)} strategies from a search`
          : 'Written by hand'}
        , tested on {e.dataset.name.toLowerCase()} from {r.from} to {r.to}.{' '}
        {plural(e.attempts, 'attempt')} on this market {e.attempts === 1 ? 'counts' : 'count'}{' '}
        against it
        {(r.openings ?? 1) > 1 &&
          `, and ${whole(r.openings!)} strategies have now been shown the locked years`}
        .
      </p>
      <Verdict result={r} hash={e.resultHash} />
      <Actions e={e} />
      <div className="grid result">
        <section>
          <h2>Checks</h2>
          <Checks checks={r.checks} />
        </section>
        <section className="charts">
          <h2>Performance</h2>
          {error && <p className="note">{error}</p>}
          {s && <Performance e={e} s={s} locked={locked} />}
          <Numbers r={r} />
        </section>
      </div>
      <section className="block">
        <h2>Where it comes from</h2>
        <Sources r={r} />
      </section>
      <section className="block">
        <h2>How fragile it is</h2>
        <Fragility e={e} s={s} />
      </section>
      {r.rolling && <Repeats r={r.rolling} />}
      {e.search && <Attempts e={e} />}
      <section className="block">
        <h2>Strategy</h2>
        <div className="sheet">
          <Editor label="Strategy" value={e.source} diagnostics={[]} />
        </div>
        <p className="soft">
          Seed {e.seed}, engine {e.engine}
          {e.build && (
            <>
              , source code <code title={e.build.source}>{e.build.source.slice(0, 12)}</code>, built
              with {e.build.compiler} for {e.build.target}
            </>
          )}
          . Data <code title={e.dataset.hash}>{e.dataset.hash.slice(0, 12)}</code>.
        </p>
      </section>
    </>
  );
}

function Actions({ e }: { e: Experiment }) {
  const { data, setDraft, setProblem } = useLab();
  const [note, setNote] = useState('');
  const open = data?.info.hash === e.dataset.hash;
  const attempt = (work: () => Promise<void>) => work().catch((x: Error) => setProblem(x.message));
  return (
    <div className="actions">
      <button
        type="button"
        className="button small"
        onClick={() =>
          attempt(async () => download(`${e.id}.html`, await engine.report(e), 'text/html'))
        }
      >
        Download the report
      </button>
      <button
        type="button"
        className="button small"
        disabled={!open}
        title={open ? undefined : 'Open the same dataset first'}
        onClick={() =>
          attempt(async () => {
            setNote('Repeating the experiment.');
            const again = await engine.rerun(data!.key, e);
            setNote(again.same ? 'Repeated. Every number matches.' : again.reasons.join(' '));
          })
        }
      >
        Repeat it
      </button>
      <button
        type="button"
        className="button small"
        onClick={() => {
          setDraft(e.source);
          go('strategy');
        }}
      >
        Edit a copy
      </button>
      <button
        type="button"
        className="button small"
        onClick={() => download(`${e.id}.json`, JSON.stringify(e), 'application/json')}
      >
        Save as a file
      </button>
      <span role="status">{note}</span>
    </div>
  );
}

function Performance(props: { e: Experiment; s: SeriesView; locked: number | undefined }) {
  const { e, s, locked } = props;
  return (
    <>
      <LineChart
        title="Growth of 1 dollar, after costs"
        days={s.days}
        lines={[{ name: e.name, values: s.equity }]}
        locked={locked}
        format={(v) => fixed(v)}
        log
      />
      <LineChart
        title="Loss from the last peak"
        days={s.days}
        lines={[{ name: 'Loss', values: s.drawdown, colour: LOSS }]}
        locked={locked}
        format={(v) => percent(v)}
        height={160}
        area
      />
      <LineChart
        title="Sharpe ratio of the past year"
        days={s.days}
        lines={[{ name: 'Sharpe', values: s.rolling }]}
        locked={locked}
        format={(v) => fixed(v, 1)}
        height={180}
        limit={{ value: 0, name: '' }}
      />
      <Columns
        title="Return of each year"
        rows={s.yearly.map(([y, v]) => ({ name: String(y), value: v }))}
        format={(v) => percent(v)}
      />
      <Histogram
        title="Daily returns"
        note="square root scale"
        data={s.histogram}
        format={(v) => percent(v, 1)}
      />
    </>
  );
}

const ROWS: [string, (m: Metrics) => string][] = [
  ['Sharpe ratio', (m) => fixed(m.sharpe)],
  ['Growth each year', (m) => percent(m.growth, 1)],
  ['Volatility each year', (m) => percent(m.volatility, 1)],
  ['Largest loss from a peak', (m) => percent(m.maxDrawdown, 1)],
  ['Longest time below a peak', (m) => `${fixed(m.underwater / 252, 1)} years`],
  ['Winning days', (m) => percent(m.hitRate, 1)],
  ['Average of the worst 5% of days', (m) => percent(-m.es95, 2)],
  ['Skew', (m) => fixed(m.skew)],
  ['Kurtosis', (m) => fixed(m.kurtosis, 1)],
];

function Numbers({ r }: { r: Outcome }) {
  return (
    <table>
      <thead>
        <tr>
          <th scope="col">Measure</th>
          <th scope="col" className="n">
            Before {r.locked}
          </th>
          <th scope="col" className="n">
            Locked years
          </th>
        </tr>
      </thead>
      <tbody>
        {ROWS.map(([name, get]) => (
          <tr key={name}>
            <td>{name}</td>
            <td className="n">{get(r.research)}</td>
            <td className="n">{get(r.later)}</td>
          </tr>
        ))}
      </tbody>
    </table>
  );
}

function Sources({ r }: { r: Outcome }) {
  const profit = r.profit
    .map(([name, value]) => ({ name, value }))
    .sort((a, b) => Math.abs(b.value) - Math.abs(a.value))
    .slice(0, 20)
    .sort((a, b) => b.value - a.value);
  return (
    <div className="grid two">
      <Bars
        title="Sharpe ratio in different markets"
        rows={[...r.regimes.conditions, ...r.regimes.periods].map((s) => ({
          name: s.name,
          value: s.sharpe,
          more: `${plural(s.days, 'day')}, ${percent(s.profit)} of the profit`,
        }))}
        format={(v) => fixed(v)}
      />
      {r.exposure && (
        <Bars
          title="Link to well-known effects"
          note="t statistic"
          rows={r.exposure.betas.map((b) => ({
            name: b.name,
            value: b.t,
            more: `Beta ${fixed(b.beta)}`,
          }))}
          format={(v) => fixed(v, 1)}
          neutral
        />
      )}
      <Bars
        title="Profit by asset"
        note="share of the starting money"
        rows={profit}
        format={(v) => percent(v)}
      />
      <Bars
        title="Sharpe ratio as trading gets more expensive"
        rows={r.costs.map((c) => ({
          name: c.multiple === 0 ? 'Free' : c.multiple === 1 ? 'As stated' : `${c.multiple} times`,
          value: c.sharpe,
        }))}
        format={(v) => fixed(v)}
      />
    </div>
  );
}

function Fragility({ e, s }: { e: Experiment; s: SeriesView | null }) {
  const r = e.result;
  const mc = s?.monteCarlo;
  const near = r.neighbours.slice().sort((a, b) => b.sharpe - a.sharpe);
  return (
    <div className="grid two">
      {near.length > 0 && (
        <Bars
          title="Sharpe ratio with one number changed"
          rows={near.map((n) => ({ name: n.change, value: n.sharpe }))}
          format={(v) => fixed(v)}
          limit={{ value: r.research.sharpe, name: `as written ${fixed(r.research.sharpe)}` }}
        />
      )}
      {mc && (
        <div>
          <LineChart
            title="The same days in another order"
            note={`${mc.paths} random paths`}
            days={mc.bands[2].map((_, i) => i * mc.step)}
            lines={[{ name: 'Middle path', values: mc.bands[2] }]}
            bands={[
              { low: mc.bands[0], high: mc.bands[4], opacity: 0.13 },
              { low: mc.bands[1], high: mc.bands[3], opacity: 0.2 },
            ]}
            plain={(d) => `${fixed(d / 252, 0)} years`}
            format={(v) => fixed(v, 1)}
          />
          <p className="soft">
            The Sharpe ratio is between {fixed(mc.sharpeLow)} and {fixed(mc.sharpeHigh)} in 95% of
            them. {percent(mc.loss)} end with a loss, and one in twenty falls more than{' '}
            {percent(-mc.drawdownBad)} from a peak.
          </p>
        </div>
      )}
      <Walk e={e} />
      {r.overfit && (
        <div>
          <Scatter
            title="Does winning last?"
            note="best attempt in one half of the data, then the other"
            dots={r.overfit.points.map(([x, y]) => ({
              x,
              y,
              colour: y < 0 ? LOSS : GAIN,
              label: 'One way to split the data',
            }))}
            xName="Sharpe in the half that chose it"
            yName="Sharpe in the other half"
            format={(v) => fixed(v, 1)}
          />
          <p className="soft">
            The winner fell into the worse half of all attempts in {percent(r.overfit.probability)}{' '}
            of the splits, and lost money in {percent(r.overfit.loss)}.
          </p>
        </div>
      )}
    </div>
  );
}

/** The whole choice again, as if it had been made on earlier days. */
function Repeats({ r }: { r: Rolling }) {
  return (
    <section className="block">
      <h2>The same choice at earlier dates</h2>
      <p>
        {r.searched
          ? 'The whole search ran again with only the data known at the time. This is what each winner did next.'
          : 'The settings were chosen again with only the data known at the time. This is what each choice did next.'}{' '}
        None of it touches the locked years.
      </p>
      <div className="scroll">
        <table>
          <thead>
            <tr>
              <th scope="col">Tested on</th>
              <th scope="col">Chosen before that</th>
              <th scope="col" className="n">
                Sharpe before
              </th>
              <th scope="col" className="n">
                Sharpe after
              </th>
            </tr>
          </thead>
          <tbody>
            {r.folds.map((f) => (
              <tr key={f.from}>
                <td>
                  {f.from.slice(0, 7)} to {f.to.slice(0, 7)}
                </td>
                <td>{r.searched ? <code>{f.chosen}</code> : f.chosen}</td>
                <td className="n">{fixed(f.train)}</td>
                <td className="n">{fixed(f.test)}</td>
              </tr>
            ))}
          </tbody>
        </table>
      </div>
      <p className="soft">
        Sharpe {fixed(r.sharpe)} over all test periods together. The chance that the true value is
        above zero is {percent(r.confidence)}.
      </p>
    </section>
  );
}

/** Re-choosing the settings over time, as a person would have had to. */
function Walk({ e }: { e: Experiment }) {
  const { data } = useLab();
  const open = data?.info.hash === e.dataset.hash;
  const [on, setOn] = useState(false);
  const {
    value: w,
    error,
    busy,
  } = useAnswer(on && open ? () => engine.walkForward(data.key, e.source) : null, [on, open, e.id]);
  return (
    <div>
      {!w && (
        <div className="offer">
          <h3>Walk-forward test</h3>
          <p>
            Every two years, choose the best nearby settings from the six years before. Then see
            what they earned next.
          </p>
          {error && <p className="note">{error}</p>}
          <button
            type="button"
            className="button small"
            disabled={!open || busy}
            title={open ? undefined : 'Open the same dataset first'}
            onClick={() => setOn(true)}
          >
            {busy ? 'Walking' : 'Run it'}
          </button>
        </div>
      )}
      {w && (
        <>
          <table>
            <caption className="hidden">Walk-forward test</caption>
            <thead>
              <tr>
                <th scope="col">Walk-forward test</th>
                <th scope="col">Chosen setting</th>
                <th scope="col" className="n">
                  Before
                </th>
                <th scope="col" className="n">
                  After
                </th>
              </tr>
            </thead>
            <tbody>
              {w.folds.map((f) => (
                <tr key={f.from}>
                  <td>
                    {date(f.from).slice(0, 7)} to {date(f.to).slice(0, 7)}
                  </td>
                  <td>{f.chosen}</td>
                  <td className="n">{fixed(f.train)}</td>
                  <td className="n">{fixed(f.test)}</td>
                </tr>
              ))}
            </tbody>
          </table>
          <p className="soft">
            Sharpe {fixed(w.metrics.sharpe)} over all test periods together, choosing among{' '}
            {plural(w.variants, 'version')}.
          </p>
        </>
      )}
    </div>
  );
}

function Attempts({ e }: { e: Experiment }) {
  const { setDraft } = useLab();
  const { trials, chosen, discarded, options } = e.search!;
  const [count, setCount] = useState(12);
  const sorted = trials.slice().sort((a, b) => b.sharpe - a.sharpe);
  const edit = (signal: string, family: string) => {
    const cost = Number((options.spec.cost * 10_000).toFixed(4));
    setDraft(
      `strategy "From the ${family} search"\n\nsignal ${signal}\n\nportfolio {\n${options.spec.neutral ? '  neutral yes\n' : ''}  volatility 10%\n  rebalance weekly\n  cost ${cost}bps\n}\n`,
    );
    go('strategy');
  };
  return (
    <section className="block">
      <h2>All {whole(trials.length)} attempts</h2>
      <p>
        {whole(discarded)} more were discarded because they did not trade. The one that was judged
        is marked.
      </p>
      <Scatter
        title="Every attempt"
        dots={trials.map((t) => ({
          x: t.train,
          y: t.validation,
          colour: t.id === chosen ? COLOURS[0]! : '#b79aab',
          label: t.signal,
          strong: t.id === chosen,
        }))}
        xName="Sharpe on the data used for fitting"
        yName="Sharpe on the years after"
        format={(v) => fixed(v, 1)}
        height={360}
        diagonal
        onPick={(i) => edit(trials[i]!.signal, trials[i]!.family)}
      />
      <div className="scroll">
        <table>
          <thead>
            <tr>
              <th scope="col">Signal</th>
              <th scope="col">Family</th>
              <th scope="col" className="n">
                Fitting
              </th>
              <th scope="col" className="n">
                After
              </th>
              <th scope="col" className="n">
                Trades its value
              </th>
              <th scope="col">
                <span className="hidden">Actions</span>
              </th>
            </tr>
          </thead>
          <tbody>
            {sorted.slice(0, count).map((t) => (
              <tr key={t.id} className={t.id === chosen ? 'on' : ''}>
                <td>
                  <code>{t.signal}</code>
                </td>
                <td>{t.family}</td>
                <td className="n">{fixed(t.train)}</td>
                <td className="n">{fixed(t.validation)}</td>
                <td className="n">{fixed(t.turnover, 0)} times a year</td>
                <td>
                  <button type="button" className="link" onClick={() => edit(t.signal, t.family)}>
                    Edit
                  </button>
                </td>
              </tr>
            ))}
          </tbody>
        </table>
      </div>
      {count < sorted.length && (
        <button type="button" className="button small" onClick={() => setCount(count + 50)}>
          Show more
        </button>
      )}
    </section>
  );
}
