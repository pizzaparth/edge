/**
 * The search shown on the landing page. Every attempt goes through the same gates in order, and
 * its equity curve is kept, whatever happened to it.
 */
import {
  buildTargets,
  compileOrThrow,
  cumulative,
  deflatedSharpe,
  evaluate,
  finishSearch,
  fromDay,
  runSearch,
  sharpe,
  simulate,
  trialSource,
} from '@edge/engine';
import { macro, write } from './shared.ts';

const BUDGET = 2000;
const SHOWN = 220;
const POINTS = 160;

const panel = macro();
const options = { budget: BUDGET, population: 100, seed: 2026 };
const found = runSearch(panel, options);
const t = panel.days.length;

const rows = found.trials.map((trial) => {
  const program = compileOrThrow(trialSource(trial, found.portfolio), panel.units);
  const targets = buildTargets(
    evaluate(program, panel, { backend: 'interpreter' }),
    panel,
    program.portfolio,
  );
  const { returns, gross } = simulate(targets, panel, program.portfolio);
  const early = returns.subarray(260, found.locked);
  // The number of the first gate it fails, or 5 if it passes them all.
  const gate =
    sharpe(gross.subarray(260, found.locked)) <= 0
      ? 0
      : sharpe(early) <= 0
        ? 1
        : trial.validation <= 0 || trial.train <= 0
          ? 2
          : deflatedSharpe(early, found.trials.length).probability < 0.95
            ? 3
            : sharpe(returns.subarray(found.locked)) <= 0
              ? 4
              : 5;
  return {
    trial,
    gate,
    returns,
    sharpe: sharpe(early),
    later: sharpe(returns.subarray(found.locked)),
  };
});

const left = [0, 1, 2, 3, 4, 5].map((g) => rows.filter((r) => r.gate >= g).length);
const naive = rows.filter((r) => r.sharpe * Math.sqrt((found.locked - 260) / 252) > 1.96).length;

// Show an even sample from worst to best, so the picture is not a selection of good ones.
const sorted = rows.slice().sort((a, b) => a.sharpe - b.sharpe);
const shown = Array.from(
  { length: SHOWN },
  (_, i) => sorted[Math.round((i * (sorted.length - 1)) / (SHOWN - 1))]!,
);
const curves = shown.map(({ trial, gate, returns, sharpe: s, later }) => {
  const equity = cumulative(returns.subarray(260));
  return {
    gate,
    sharpe: Number(s.toFixed(2)),
    later: Number(later.toFixed(2)),
    signal: trial.signal,
    // Logarithms, so that a doubling looks the same anywhere.
    path: Array.from({ length: POINTS }, (_, i) =>
      Number(
        Math.log(
          Math.max(0.01, equity[Math.round((i * (equity.length - 1)) / (POINTS - 1))]!),
        ).toFixed(3),
      ),
    ),
  };
});

const experiment = finishSearch(
  {
    panel,
    spec: { kind: 'macro' },
    options,
    seed: options.seed,
    created: '2026-12-24T00:00:00.000Z',
  },
  found,
);
const r = experiment.result;
write(
  'showcase.json',
  {
    from: fromDay(panel.days[260]!),
    locked: fromDay(panel.days[found.locked]!),
    to: fromDay(panel.days[t - 1]!),
    lockedAt: Number(((found.locked - 260) / (t - 260)).toFixed(4)),
    attempts: found.trials.length,
    left,
    naive,
    best: {
      source: experiment.source,
      verdict: r.verdict,
      summary: r.summary,
      research: Number(r.research.sharpe.toFixed(2)),
      later: Number(r.lockedMetrics.sharpe.toFixed(2)),
      hurdle: Number(r.deflated.hurdle.toFixed(2)),
      confidence: Number(r.deflated.probability.toFixed(3)),
      overfit: Number(r.overfit!.probability.toFixed(3)),
      checks: r.checks.map(({ title, status, finding }) => ({ title, status, finding })),
    },
    curves,
  },
  0,
);
