/** A research report in one HTML file, with no links to anything outside it. */
import {
  cumulative,
  drawdowns,
  type Metrics,
  monteCarlo,
  rollingSharpe,
  yearlyReturns,
} from '../backtest/index.ts';
import type { Panel } from '../data/panel.ts';
import type { PortfolioSpec } from '../lang/ast.ts';
import { explain, inline, printExpression } from '../lang/print.ts';
import { compileOrThrow, type Program } from '../lang/program.ts';
import type { Check, Status } from '../validity/judge.ts';
import { barChart, escapeHtml, lineChart } from './charts.ts';
import type { Experiment } from './experiment.ts';

const pct = (v: number, d = 1) => `${(v * 100).toFixed(d)}%`;
const num = (v: number, d = 2) => (Math.abs(v) < 0.5 * 10 ** -d ? (0).toFixed(d) : v.toFixed(d));
const WORD: Record<Status, string> = { pass: 'Pass', warn: 'Doubt', fail: 'Fail', skip: 'Not run' };

/** What the simulation takes for granted. Shared by the report and the lab. */
export function assumptions(spec: PortfolioSpec, hasOpen: boolean): string[] {
  const out = [
    `A signal uses data up to the close. Orders fill at the next ${hasOpen ? 'open' : 'close'}, and never on a day without a quoted price.`,
    `Every trade costs ${num(spec.cost * 10_000, 1)} basis points of its value.`,
    spec.impact
      ? `Large trades also move the price, by ${spec.impact} times daily volatility times the square root of their share of volume.`
      : 'Trades do not move the price.',
    spec.borrow
      ? `Short positions pay ${pct(spec.borrow, 2)} a year.`
      : 'Short positions are free to hold and always available.',
    'Positions can be any fraction of a share or contract.',
    'Cash earns nothing.',
  ];
  if (spec.volatility !== null) {
    out.push(
      `Positions are scaled to ${pct(spec.volatility, 0)} yearly volatility, estimated from the last 63 days, with at most ${spec.leverage} times equity invested.`,
    );
  }
  if (spec.maxDrawdown !== null) {
    out.push(
      `After a fall of ${pct(spec.maxDrawdown, 0)} from the peak, it stays out of the market for 63 days.`,
    );
  }
  return out;
}

export function describeStrategy(program: Program): string {
  const s = program.portfolio;
  const how = {
    proportional: 'Positions are proportional to it',
    rank: 'Positions depend only on its order across assets',
    equal: 'Positions depend only on its sign',
  }[s.weights];
  const extra = [
    s.neutral ? 'long and short positions balance' : '',
    s.longOnly ? 'nothing is sold short' : '',
    s.maxWeight < s.leverage ? `no position is larger than ${pct(s.maxWeight, 0)} of equity` : '',
  ].filter(Boolean);
  return `For each asset, the signal is ${explain(inline(program.ast))}. ${how}${extra.length ? `, ${extra.join(', ')}` : ''}. Positions are updated ${s.rebalance}.`;
}

/** The findings that a reader should worry about most. */
export const weaknesses = (checks: Check[]) =>
  checks
    .filter((c) => c.status === 'fail' || c.status === 'warn')
    .sort((a, b) => rank(a) - rank(b));
const rank = (c: Check) => (c.status === 'fail' ? 0 : 2) + (c.core ? 0 : 1);

export function renderReport(e: Experiment, panel?: Panel): string {
  const r = e.result;
  const program = compileOrThrow(e.source, panel?.units);
  const lockedAt = r.range.locked - r.range.start;
  const mc = monteCarlo(r.returns.slice(0, lockedAt), { paths: 500, seed: e.seed });
  const rolling = rollingSharpe(r.returns).subarray(251);
  const row = (name: string, get: (m: Metrics) => string) =>
    `<tr><th scope="row">${name}</th><td>${get(r.research)}</td><td>${get(r.lockedMetrics)}</td></tr>`;
  const hasOpen = panel ? 'open' in panel.fields : e.dataset.spec.kind === 'simulated';
  const checks = r.checks
    .map(
      (c) =>
        `<tr class="${c.status}"><td class="status">${WORD[c.status]}</td><td><strong>${escapeHtml(c.title)}</strong>${c.core ? '' : ' <span class="soft">(supporting)</span>'}<br>${escapeHtml(c.finding)}</td></tr>`,
    )
    .join('');
  const weak = weaknesses(r.checks);
  const command =
    e.kind === 'search'
      ? `edge search --budget ${e.search!.options.budget ?? 1000} --seed ${e.seed}`
      : `edge test strategy.edge --seed ${e.seed}`;
  const searchNote = e.search
    ? `<p>The strategy came out of a search over ${e.search.trials.length.toLocaleString('en-US')} candidates by genetic programming. ${e.search.discarded} more were discarded because they did not trade. The search never received the locked data. The candidate below ranked first by the weaker of its results on two consecutive periods.</p>`
    : '<p>The strategy was written by hand.</p>';
  return `<!DOCTYPE html>
<html lang="en">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<title>${escapeHtml(e.name)}: research report</title>
<style>
:root{--paper:#f3f6f3;--ink:#0c2b2b;--soft:#55706c;--line:#cbd8d1;--good:#0b7a68;--bad:#a8213b;--doubt:#8a6410}
*{box-sizing:border-box}
body{margin:0;background:var(--paper);color:var(--ink);font:16px/1.6 Commissioner,Optima,Candara,"Segoe UI",sans-serif}
main{max-width:760px;margin:0 auto;padding:56px 20px 80px}
h1{font-size:40px;line-height:1.1;margin:0 0 8px;font-weight:500;letter-spacing:-.01em}
h2{font-size:23px;margin:48px 0 10px;font-weight:600}
p{margin:0 0 14px}
.soft{color:var(--soft)}
.verdict{border-top:3px solid;border-bottom:1px solid var(--line);padding:18px 0;margin:28px 0}
.verdict b{display:block;font-size:30px;font-weight:500;line-height:1.2}
.survives{border-top-color:var(--good)}.rejected{border-top-color:var(--bad)}.inconclusive{border-top-color:var(--doubt)}
.survives b{color:var(--good)}.rejected b{color:var(--bad)}.inconclusive b{color:var(--doubt)}
pre{background:#e6ede8;padding:16px;overflow:auto;font:14px/1.55 ui-monospace,Menlo,monospace}
table{border-collapse:collapse;width:100%;font-variant-numeric:tabular-nums}
th,td{text-align:left;padding:9px 12px 9px 0;border-bottom:1px solid var(--line);vertical-align:top}
.numbers td,.numbers thead th:not(:first-child){text-align:right}
th{font-weight:500}
.status{width:76px;font-weight:600}
.pass .status{color:var(--good)}.fail .status{color:var(--bad)}.warn .status{color:var(--doubt)}.skip .status{color:var(--soft)}
svg{width:100%;height:auto;display:block;margin:10px 0 20px}
svg text{font-size:12px;fill:var(--soft);font-variant-numeric:tabular-nums}
.grid{stroke:var(--line)}.line{fill:none;stroke:var(--good);stroke-width:1.6;stroke-linejoin:round}
.line.down{stroke:var(--bad)}.area{fill:var(--bad);opacity:.12}.locked{fill:var(--ink);opacity:.06}
.bar{fill:var(--good)}.bar.down{fill:var(--bad)}
dl{display:grid;grid-template-columns:max-content 1fr;gap:6px 20px;margin:0}dt{color:var(--soft)}dd{margin:0;overflow-wrap:anywhere}
li{margin-bottom:6px}
@media print{body{background:#fff}main{padding:0}h2{break-after:avoid}svg,tr{break-inside:avoid}}
</style>
</head>
<body>
<main>
<h1>${escapeHtml(e.name)}</h1>
<p class="soft">Edge research report. Experiment ${e.id}, ${escapeHtml(e.created.slice(0, 10))}.</p>
<div class="verdict ${r.verdict}"><b>${{ survives: 'Survives', inconclusive: 'Inconclusive', rejected: 'Rejected' }[r.verdict]}</b>${escapeHtml(r.summary)}</div>

<h2>Hypothesis</h2>
<p>${escapeHtml(program.ast.hypothesis || 'No reason was given for why this should work. That alone is a warning sign.')}</p>
<p>${escapeHtml(describeStrategy(program))}</p>
<pre>${escapeHtml(e.source.trim())}</pre>
<p class="soft">In one line: ${escapeHtml(printExpression(inline(program.ast)))}</p>

<h2>Data and method</h2>
<p>${escapeHtml(e.dataset.name)}: ${e.dataset.assets} assets, traded from ${r.dates.start} to ${r.dates.end}. The period from ${r.dates.locked} was locked. It played no part in choosing the strategy and was opened once, for this report.</p>
${searchNote}
<p>In total, ${e.attempts.toLocaleString('en-US')} attempt${e.attempts === 1 ? '' : 's'} on this dataset count${e.attempts === 1 ? 's' : ''} against the result.</p>
<ul>${assumptions(program.portfolio, hasOpen)
    .map((a) => `<li>${escapeHtml(a)}</li>`)
    .join('')}</ul>

<h2>Results</h2>
<p>Growth of one unit of capital, after costs.</p>
${lineChart(cumulative(r.returns), r.days, { label: 'Growth of one unit of capital', format: (v) => num(v), mark: lockedAt, markLabel: 'Locked' })}
<p>Loss from the previous peak.</p>
${lineChart(drawdowns(r.returns), r.days, { label: 'Drawdown', format: (v) => pct(v, 0), height: 150, area: true, mark: lockedAt })}
<table class="numbers">
<thead><tr><th scope="col">Measure</th><th scope="col">Research period</th><th scope="col">Locked period</th></tr></thead>
<tbody>
${row('Sharpe ratio', (m) => num(m.sharpe))}
${row('Growth per year', (m) => pct(m.growth))}
${row('Volatility per year', (m) => pct(m.volatility))}
${row('Largest drawdown', (m) => pct(m.maxDrawdown))}
${row('Longest time below a peak', (m) => `${(m.underwater / 252).toFixed(1)} years`)}
${row('Winning days', (m) => pct(m.hitRate))}
${row('Average loss on the worst 5% of days', (m) => pct(m.es95, 2))}
${row('Skew', (m) => num(m.skew))}
${row('Kurtosis', (m) => num(m.kurtosis, 1))}
</tbody></table>
<h2>Statistical significance</h2>
<p>The research period gives a t statistic of ${num(r.research.t)}. After ${e.attempts.toLocaleString('en-US')} attempt${e.attempts === 1 ? '' : 's'}, luck alone would reach a Sharpe ratio near ${num(r.deflated.hurdle)}. The deflated Sharpe ratio puts the chance that this one is better than luck at ${pct(r.deflated.probability, 0)}.</p>
<p>Replaying the research returns in random blocks 500 times gives a 95% range for the Sharpe ratio of ${num(mc.sharpe.low)} to ${num(mc.sharpe.high)}. One run in twenty had a drawdown worse than ${pct(-mc.maxDrawdown.bad, 0)}.</p>
<p>Sharpe ratio over the previous year.</p>
${rolling.length > 20 ? lineChart(rolling, r.days.slice(251), { label: 'Rolling one-year Sharpe ratio', format: (v) => num(v, 1), height: 170, mark: lockedAt - 251 }) : ''}
<p>Return by calendar year.</p>
${barChart(
  yearlyReturns(r.returns, r.days).map((y) => ({ name: String(y.year), value: y.value })),
  { label: 'Return by year', format: (v) => pct(v) },
)}

<h2>Checks</h2>
<p>Failing any core check rejects the strategy.</p>
<table><tbody>${checks}</tbody></table>

<h2>Weaknesses</h2>
${weak.length ? `<ul>${weak.map((c) => `<li><strong>${escapeHtml(c.title)}.</strong> ${escapeHtml(c.finding)}</li>`).join('')}</ul>` : '<p>No check raised a doubt.</p>'}
<h2>Limits of this study</h2>
<ul>
${(panel?.notes ?? []).map((n) => `<li>${escapeHtml(n)}</li>`).join('')}
<li>A backtest describes the past. Markets change, and publishing an effect can remove it.</li>
<li>Attempts made outside Edge, or before its records began, are not counted.</li>
<li>This is research software. Nothing here is financial advice.</li>
</ul>

<h2>Repeat this result</h2>
<pre>${escapeHtml(command)}
edge rerun ${e.id}</pre>
<dl>
<dt>Engine</dt><dd>${escapeHtml(e.engine)}</dd>
<dt>Seed</dt><dd>${e.seed}</dd>
<dt>Data hash</dt><dd>${escapeHtml(e.dataset.hash)}</dd>
<dt>Result hash</dt><dd>${escapeHtml(e.resultHash)}</dd>
</dl>
</main>
</body>
</html>
`;
}
