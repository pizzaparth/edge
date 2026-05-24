import { useState } from 'react';
import { Bars, Columns, Histogram } from '../charts/Bars.tsx';
import { GAIN, LOSS } from '../charts/frame.tsx';
import { Heatmap } from '../charts/Heatmap.tsx';
import { LineChart } from '../charts/LineChart.tsx';
import { engine } from '../engine/client.ts';
import type {
  AssetView,
  FactorView,
  FeatureRow,
  FormulaRow,
  LeadRow,
  PairRow,
  PlantedSignal,
  Simulation,
} from '../engine/types.ts';
import { fixed, percent, plural, probability, whole } from '../format.ts';
import { type Open, useAnswer, useLab } from './state.tsx';

export function DatasetView() {
  const { data, opening } = useLab();
  return (
    <>
      <h1>Data</h1>
      <Sources />
      {data && !opening ? (
        <Dataset key={data.key} data={data} />
      ) : (
        opening && <p>Opening the data.</p>
      )}
    </>
  );
}

function Sources() {
  const { data, open, setProblem } = useLab();
  const [sim, setSim] = useState<Simulation>({
    seed: 1,
    assets: 60,
    years: 10,
    signal: 'none',
    strength: 0.03,
  });
  const kind = data?.origin.kind;
  const load = async (file: File | undefined) => {
    if (!file) return;
    if (file.size > 60e6) return setProblem('This file is larger than 60 MB. Use daily prices.');
    await open({ kind: 'import', name: file.name }, await file.text());
  };
  return (
    <div className="sources">
      <section className={kind === 'macro' ? 'on' : ''}>
        <h2>Real markets</h2>
        <p>
          12 currencies, 4 energy prices, and 4 US Treasury bonds since 1999, from the agencies that
          publish them.
        </p>
        <button
          type="button"
          className="button small"
          disabled={kind === 'macro'}
          onClick={() => open({ kind: 'macro' })}
        >
          {kind === 'macro' ? 'Open now' : 'Open'}
        </button>
      </section>
      <section className={kind === 'simulated' ? 'on' : ''}>
        <h2>Made-up stocks</h2>
        <p>A market where you know the truth, because you decide whether a signal exists.</p>
        <div className="fields">
          <label>
            Signal
            <select
              value={sim.signal}
              onChange={(e) => setSim({ ...sim, signal: e.target.value as PlantedSignal })}
            >
              <option value="none">None</option>
              <option value="momentum">Momentum</option>
              <option value="reversal">Reversal</option>
            </select>
          </label>
          <label>
            Strength
            <select
              disabled={sim.signal === 'none'}
              value={sim.strength}
              onChange={(e) => setSim({ ...sim, strength: Number(e.target.value) })}
            >
              <option value="0.01">Faint</option>
              <option value="0.03">Clear</option>
              <option value="0.06">Strong</option>
            </select>
          </label>
          <label>
            Seed
            <input
              type="number"
              min="1"
              max="999999"
              value={sim.seed}
              onChange={(e) =>
                setSim({ ...sim, seed: Math.min(999999, Math.max(1, Math.round(+e.target.value))) })
              }
            />
          </label>
        </div>
        <button
          type="button"
          className="button small"
          onClick={() =>
            open({
              kind: 'simulated',
              options: { ...sim, strength: sim.signal === 'none' ? 0 : sim.strength },
            })
          }
        >
          Create
        </button>
      </section>
      <section className={kind === 'import' ? 'on' : ''}>
        <h2>Your own</h2>
        <p>
          A CSV of daily prices: a date and one column for each asset, or rows of date, symbol,
          open, high, low, close, volume. The file never leaves your computer.
        </p>
        <label className="button small file">
          Choose a file
          <input
            type="file"
            accept=".csv,text/csv"
            onChange={(e) => {
              load(e.target.files?.[0]);
              e.target.value = '';
            }}
          />
        </label>
      </section>
    </div>
  );
}

function Dataset({ data }: { data: Open }) {
  const { quality: q, issueText } = data.info;
  const [asset, setAsset] = useState(0);
  return (
    <>
      <section className="block">
        <h2>{data.info.name}</h2>
        <p>
          {q.from} to {q.to}, {plural(q.days, 'day')}, with {data.info.columns.join(', ')}. The last
          fifth is locked: no search or scan can see it.
        </p>
        {q.survivorship && <p className="note">{q.survivorship}</p>}
        <div className="scroll">
          <table className="pick">
            <thead>
              <tr>
                <th scope="col">Asset</th>
                <th scope="col">Name</th>
                <th scope="col">Class</th>
                <th scope="col">From</th>
                <th scope="col">To</th>
                <th scope="col" className="n">
                  Days with a price
                </th>
              </tr>
            </thead>
            <tbody>
              {q.assets.map((a, i) => (
                <tr key={a.symbol} className={i === asset ? 'on' : ''}>
                  <td>
                    <button type="button" aria-pressed={i === asset} onClick={() => setAsset(i)}>
                      {a.symbol}
                    </button>
                  </td>
                  <td>{a.name}</td>
                  <td>{a.class}</td>
                  <td>{a.first}</td>
                  <td>
                    {a.last}
                    {a.delisted && ' (stopped trading)'}
                  </td>
                  <td className="n">{percent(a.coverage, 1)}</td>
                </tr>
              ))}
            </tbody>
          </table>
        </div>
        {q.issues.length > 0 && (
          <details>
            <summary>{plural(q.issues.length, 'note')} on data quality</summary>
            <ul className="plain">
              {q.issues.map((i, k) => (
                <li key={`${i.asset}${i.kind}`}>
                  <b>{i.asset}</b>, {plural(i.count, 'day')}. {issueText[k]}
                </li>
              ))}
            </ul>
          </details>
        )}
        <ul className="plain soft">
          {q.notes.map((n) => (
            <li key={n}>{n}</li>
          ))}
        </ul>
      </section>
      <Asset data={data} asset={asset} />
      <Relations data={data} />
    </>
  );
}

/** Statistics in words, with the number behind each. */
function describe(a: AssetView): [string, string][] {
  const out: [string, string][] = [];
  out.push([
    a.unitRoot.p > 0.05 ? 'Moves like a random walk' : 'Returns to a level over time',
    `Augmented Dickey-Fuller p = ${probability(a.unitRoot.p)}. KPSS p ${a.kpss.p <= 0.01 ? 'at most 0.01' : `= ${a.kpss.p.toFixed(2)}`}. Hurst exponent ${fixed(a.hurst)}.`,
  ]);
  out.push([
    a.kurtosis > 4 ? 'Extreme days are common' : 'Extreme days are rare',
    `Kurtosis ${fixed(a.kurtosis, 1)}, against 3 for a normal curve.${a.tail ? ` Tail shape ${fixed(a.tail.shape)}.` : ''} Jumps make up ${percent(a.diffusion.jumpShare)} of the variance.`,
  ]);
  if (a.tailRisk) {
    out.push([
      `One day in a hundred loses more than ${percent(a.tailRisk[0], 1)}`,
      `From a generalised Pareto fit to the largest losses. The average such day loses ${percent(a.tailRisk[1], 1)}. A normal curve would say ${percent(a.normalRisk, 1)}.`,
    ]);
  }
  out.push([
    a.clustering < 0.05 ? 'Wild days come in groups' : 'Wild days come at random',
    `Ljung-Box test on squared returns, p = ${probability(a.clustering)}. GARCH persistence ${fixed(a.garch.alpha + a.garch.beta, 3)}.`,
  ]);
  out.push([
    `Calm ${percent(a.calm)} of the time`,
    `A two-state model finds yearly volatility of ${percent(a.regimes.volatilities[0])} in the calm state and ${percent(a.regimes.volatilities[1])} in the other.`,
  ]);
  return out;
}

function Asset({ data, asset }: { data: Open; asset: number }) {
  const { value: a, error } = useAnswer(() => engine.explore(data.key, asset), [data.key, asset]);
  const { symbol, name } = data.info.quality.assets[asset]!;
  if (error) return <p className="note">{error}</p>;
  if (!a) return <p>Measuring {symbol}.</p>;
  const daily = a.volatility.length === a.days.length ? a.days : a.days.slice(-a.volatility.length);
  return (
    <section className="block">
      <h2>
        {symbol}: {name}
      </h2>
      <div className="grid two">
        <LineChart
          title="Price, adjusted"
          days={a.days}
          lines={[{ name: symbol, values: a.prices }]}
          locked={data.info.days[data.info.locked]}
          format={(v) => fixed(v, v < 1 ? 4 : v < 20 ? 2 : 0)}
          log
        />
        <LineChart
          title="Yearly volatility, by a GARCH model"
          days={daily}
          lines={[{ name: 'Volatility', values: a.volatility.slice(-daily.length) }]}
          format={(v) => percent(v)}
        />
        <Histogram
          title="Daily returns"
          note="square root scale"
          data={a.histogram}
          format={(v) => percent(v, 1)}
        />
        <Columns
          title="Does today say something about later days?"
          note="autocorrelation by days apart"
          rows={a.autocorrelation.map((v, i) => ({ name: String(i + 1), value: v }))}
          format={(v) => fixed(v)}
        />
      </div>
      <ul className="facts">
        {describe(a).map(([title, detail]) => (
          <li key={title}>
            <h3>{title}</h3>
            <p>{detail}</p>
          </li>
        ))}
      </ul>
    </section>
  );
}

const SCANS = {
  correlation: 'Correlation',
  pairs: 'Pairs',
  leads: 'Lead and lag',
  features: 'Predictors',
  factors: 'Common factors',
  formula: 'Formula',
} as const;
type Scan = keyof typeof SCANS;

function Relations({ data }: { data: Open }) {
  const [kind, setKind] = useState<Scan>('correlation');
  return (
    <section className="block">
      <h2>Relationships</h2>
      <p>These use only the days before the locked period.</p>
      <fieldset className="tabs">
        <legend className="hidden">Kind of relationship</legend>
        {(Object.keys(SCANS) as Scan[]).map((k) => (
          <button type="button" key={k} aria-pressed={k === kind} onClick={() => setKind(k)}>
            {SCANS[k]}
          </button>
        ))}
      </fieldset>
      <Relation key={`${data.key}${kind}`} data={data} kind={kind} />
    </section>
  );
}

function Relation({ data, kind }: { data: Open; kind: Scan }) {
  const { value, error } = useAnswer(
    () => engine.relations<unknown>(data.key, kind),
    [data.key, kind],
  );
  if (error) return <p className="note">{error}</p>;
  if (!value) return <p>Working on it.</p>;
  switch (kind) {
    case 'correlation':
      return (
        <Heatmap
          title="Correlation of daily returns"
          note="red below zero, green above"
          names={data.info.quality.assets.map((a) => a.symbol)}
          values={value as number[][]}
        />
      );
    case 'pairs':
      return <Pairs data={data} rows={value as PairRow[]} />;
    case 'leads':
      return <Leads rows={value as LeadRow[]} />;
    case 'features':
      return <Features rows={value as FeatureRow[]} />;
    case 'factors':
      return <Factors view={value as FactorView} />;
    case 'formula':
      return <Formulas rows={value as FormulaRow[]} />;
  }
}

function Pairs({ data, rows }: { data: Open; rows: PairRow[] }) {
  const [at, setAt] = useState(0);
  const row = rows[at];
  const { value: v, error } = useAnswer(row ? () => engine.pair(data.key, row.a, row.b) : null, [
    data.key,
    row?.a,
    row?.b,
  ]);
  if (!row) return <p>No two assets of the same class have enough history in common.</p>;
  const step = Math.max(1, Math.floor(data.info.days.length / 900));
  const thin = <T,>(x: T[]) => x.filter((_, i) => i % step === 0);
  const best = v?.copulas[0];
  return (
    <div className="grid two">
      <div className="scroll">
        <table className="pick">
          <thead>
            <tr>
              <th scope="col">Pair</th>
              <th scope="col" className="n">
                p, adjusted
              </th>
              <th scope="col" className="n">
                Half-life
              </th>
              <th scope="col" className="n">
                Correlation
              </th>
            </tr>
          </thead>
          <tbody>
            {rows.slice(0, 14).map((r, i) => (
              <tr key={r.a + r.b} className={i === at ? 'on' : ''}>
                <td>
                  <button type="button" aria-pressed={i === at} onClick={() => setAt(i)}>
                    {r.a} / {r.b}
                  </button>
                </td>
                <td className="n">{probability(r.adjusted)}</td>
                <td className="n">
                  {r.halfLife ? `${whole(Math.round(r.halfLife))} days` : 'none'}
                </td>
                <td className="n">{fixed(r.correlation)}</td>
              </tr>
            ))}
          </tbody>
        </table>
        <p className="soft">
          A small p means that the two return to a stable relationship (Engle-Granger test, adjusted
          for the number of pairs).
        </p>
      </div>
      <div>
        {error && <p className="note">{error}</p>}
        {v && (
          <>
            <LineChart
              title="Distance from the usual gap"
              note="in standard deviations"
              days={thin(data.info.days)}
              lines={[{ name: 'Gap', values: thin(v.zscore) }]}
              locked={data.info.days[data.info.locked]}
              format={(x) => fixed(x, 1)}
              height={190}
            />
            <LineChart
              title="Trading the gap"
              note="enter at 2, leave at 0.5"
              days={thin(data.info.days)}
              lines={[{ name: 'Growth of 1', values: thin(v.equity) }]}
              locked={data.info.days[data.info.locked]}
              format={(x) => fixed(x)}
              height={190}
            />
            <p>
              Sharpe {fixed(v.metrics.sharpe)} over the whole history.{' '}
              {best &&
                `Their joint moves fit a ${best.family === 'student' ? 'Student t' : best.family} copula best. When one has an extreme fall, the other follows ${percent(best.lowerTail)} of the time.`}
            </p>
          </>
        )}
      </div>
    </div>
  );
}

function Leads({ rows }: { rows: LeadRow[] }) {
  return (
    <>
      <Bars
        title="Correlation between one asset today and another tomorrow"
        rows={rows.map((r) => ({
          name: `${r.leader}, then ${r.follower}`,
          value: r.correlation,
          more: `p, adjusted: ${probability(r.adjusted)}`,
        }))}
        format={(v) => fixed(v)}
      />
      <p className="note">
        Large values usually come from prices that were recorded at different hours, and cannot be
        traded. Orders in Edge fill a day later, which removes most of this effect.
      </p>
    </>
  );
}

function Features({ rows }: { rows: FeatureRow[] }) {
  return (
    <div className="scroll">
      <table>
        <thead>
          <tr>
            <th scope="col">What is known today</th>
            <th scope="col" className="n">
              Rank correlation with next month
            </th>
            <th scope="col" className="n">
              Information, nats
            </th>
            <th scope="col" className="n">
              p, adjusted
            </th>
          </tr>
        </thead>
        <tbody>
          {rows.map((r) => (
            <tr key={r.key}>
              <td>
                {r.name}
                {r.nonlinear && ' (not a straight line)'}
              </td>
              <td className="n">{fixed(r.rank, 3)}</td>
              <td className="n">{fixed(r.information, 4)}</td>
              <td className="n">{probability(r.adjusted)}</td>
            </tr>
          ))}
        </tbody>
      </table>
      <p className="soft">
        Mutual information also sees links that are not straight lines. The p-value compares it with
        copies of the data shifted in time.
      </p>
    </div>
  );
}

function Factors({ view }: { view: FactorView }) {
  const first = view.components.loadings[0]!;
  return (
    <div className="grid two">
      <Columns
        title="Share of all movement explained"
        note="by principal component"
        rows={view.components.explained
          .slice(0, 12)
          .map((v, i) => ({ name: String(i + 1), value: v }))}
        format={(v) => percent(v)}
      />
      <Bars
        title="Reward for each feature"
        note="t statistic, Fama-MacBeth"
        rows={view.premiums.map((p) => ({
          name: p.name,
          value: p.t,
          more: `${percent(p.premium, 2)} a month for one standard deviation`,
        }))}
        format={(v) => fixed(v, 1)}
      />
      <Bars
        title="What the first component is made of"
        rows={view.symbols
          .map((name, i) => ({ name, value: first[i]! }))
          .sort((a, b) => b.value - a.value)
          .slice(0, 20)}
        format={(v) => fixed(v)}
      />
    </div>
  );
}

function Formulas({ rows }: { rows: FormulaRow[] }) {
  const last = rows.at(-1);
  return (
    <>
      <div className="scroll">
        <table>
          <thead>
            <tr>
              <th scope="col">Formula for next month's return</th>
              <th scope="col" className="n">
                Explained while fitting
              </th>
              <th scope="col" className="n">
                Explained on new data
              </th>
            </tr>
          </thead>
          <tbody>
            {rows.map((r) => (
              <tr key={r.expression}>
                <td>
                  <code>{r.expression}</code>
                </td>
                <td className="n">{percent(r.train, 2)}</td>
                <td className="n" style={{ color: r.test > 0 ? GAIN : LOSS }}>
                  {percent(r.test, 2)}
                </td>
              </tr>
            ))}
          </tbody>
        </table>
      </div>
      <p className="soft">
        Found by symbolic regression, from simple to complex.{' '}
        {last && last.test <= 0
          ? 'Below zero on new data means that the formula is worse than a constant.'
          : 'Compare the two columns before believing any of them.'}
      </p>
    </>
  );
}
