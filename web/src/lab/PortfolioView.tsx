import { useState } from 'react';
import { COLOURS } from '../charts/frame.tsx';
import { Heatmap } from '../charts/Heatmap.tsx';
import { LineChart } from '../charts/LineChart.tsx';
import { Scatter } from '../charts/Scatter.tsx';
import { engine } from '../engine/client.ts';
import type { AllocationView } from '../engine/types.ts';
import { fixed, percent } from '../format.ts';
import { VERDICT } from '../shared/Verdict.tsx';
import { useLab } from './state.tsx';

const MOST = 10;

export function PortfolioView() {
  const { experiments, setProblem } = useLab();
  const [chosen, setChosen] = useState<string[]>([]);
  const [limit, setLimit] = useState<number | null>(null);
  const [view, setView] = useState<AllocationView | null>(null);
  const [busy, setBusy] = useState(false);

  const run = async () => {
    setBusy(true);
    setProblem('');
    try {
      const picked = experiments.filter((e) => chosen.includes(e.id));
      setView(
        await engine.allocate(
          picked.map((e) => ({ name: e.name, days: e.result.days, returns: e.result.returns })),
          limit,
        ),
      );
    } catch (e) {
      setProblem((e as Error).message);
    }
    setBusy(false);
  };

  return (
    <>
      <h1>Combine strategies</h1>
      <p className="lead">
        Strategies that fail at different times can be steadier together. Six methods set the
        weights each month from the year before, and each is compared with simply splitting the
        money evenly.
      </p>
      {experiments.length < 2 ? (
        <div className="empty">
          <p>
            You need at least two results to combine. <a href="#/strategy">Write a strategy</a> or{' '}
            <a href="#/search">start a search</a>.
          </p>
        </div>
      ) : (
        <>
          <div className="scroll">
            <table className="pick">
              <thead>
                <tr>
                  <th scope="col">Use</th>
                  <th scope="col">Strategy</th>
                  <th scope="col">Verdict</th>
                  <th scope="col" className="n">
                    Sharpe before the lock
                  </th>
                </tr>
              </thead>
              <tbody>
                {experiments.slice(0, 40).map((e) => (
                  <tr key={e.id} className={chosen.includes(e.id) ? 'on' : ''}>
                    <td>
                      <input
                        type="checkbox"
                        aria-label={`Use ${e.name}`}
                        checked={chosen.includes(e.id)}
                        disabled={!chosen.includes(e.id) && chosen.length === MOST}
                        onChange={(x) =>
                          setChosen(
                            x.target.checked ? [...chosen, e.id] : chosen.filter((c) => c !== e.id),
                          )
                        }
                      />
                    </td>
                    <td>{e.name}</td>
                    <td>{VERDICT[e.result.verdict]}</td>
                    <td className="n">{fixed(e.result.research.sharpe)}</td>
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
          <div className="actions fields">
            <label>
              Largest loss to accept
              <select
                value={limit ?? ''}
                onChange={(e) => setLimit(e.target.value ? Number(e.target.value) : null)}
              >
                <option value="">No limit</option>
                <option value="0.1">10%</option>
                <option value="0.2">20%</option>
                <option value="0.3">30%</option>
              </select>
            </label>
            <button
              type="button"
              className="button main"
              disabled={chosen.length < 2 || busy}
              onClick={run}
            >
              {busy ? 'Combining' : 'Combine'}
            </button>
          </div>
          {view && <Combined view={view} />}
        </>
      )}
    </>
  );
}

function Combined({ view }: { view: AllocationView }) {
  return (
    <section className="block">
      <h2>Together</h2>
      <LineChart
        title="Growth of 1 dollar"
        days={view.days}
        lines={view.methods.map((m) => ({ name: m.name, values: m.equity }))}
        format={(v) => fixed(v)}
        height={300}
        log
      />
      <div className="scroll">
        <table>
          <thead>
            <tr>
              <th scope="col">Method</th>
              <th scope="col" className="n">
                Sharpe
              </th>
              <th scope="col" className="n">
                Volatility
              </th>
              <th scope="col" className="n">
                Largest loss
              </th>
              {view.names.map((n, i) => (
                // biome-ignore lint/suspicious/noArrayIndexKey: two strategies can share a name
                <th key={i} scope="col" className="n">
                  {n}
                </th>
              ))}
            </tr>
          </thead>
          <tbody>
            {view.methods.map((m) => (
              <tr key={m.key}>
                <td>{m.name}</td>
                <td className="n">{fixed(m.metrics.sharpe)}</td>
                <td className="n">{percent(m.metrics.volatility, 1)}</td>
                <td className="n">{percent(m.metrics.maxDrawdown)}</td>
                {m.weights.map((w, i) => (
                  // biome-ignore lint/suspicious/noArrayIndexKey: the order of the weights is fixed
                  <td key={i} className="n">
                    {percent(w)}
                  </td>
                ))}
              </tr>
            ))}
          </tbody>
        </table>
      </div>
      <p className="soft">
        The last columns are the most recent weights. Covariances are shrunk by{' '}
        {percent(view.shrinkage)} toward a simple target (Ledoit-Wolf), because small samples
        exaggerate differences.
      </p>
      <div className="grid two">
        <Scatter
          title="Risk and return each year"
          note="with the best possible mixes in hindsight"
          dots={view.single.map(([mean, volatility], i) => ({
            x: volatility,
            y: mean,
            colour: COLOURS[i % COLOURS.length]!,
            label: view.names[i]!,
            strong: true,
          }))}
          curve={view.frontier.map((p) => ({ x: p.volatility, y: p.mean }))}
          xName="Volatility"
          yName="Return"
          format={(v) => percent(v, 1)}
        />
        <Heatmap title="Correlation" names={view.names} values={view.correlation} />
      </div>
    </section>
  );
}
