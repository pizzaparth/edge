/** The referee: runs every check and explains the verdict. */
import { type Backtest, runBacktest } from '../backtest/engine.ts';
import { type Metrics, measure, sharpe } from '../backtest/metrics.ts';
import { simulate } from '../backtest/simulate.ts';
import { buildTargets } from '../backtest/targets.ts';
import { fromDay, type Panel } from '../data/panel.ts';
import { inspect } from '../data/quality.ts';
import { ResultCache } from '../lang/interpret.ts';
import { evaluate, type Program, universeOf } from '../lang/program.ts';
import { buildFactors, type Exposure, factorExposure } from '../portfolio/factors.ts';
import { detectLeak } from './leakage.ts';
import { backtestOverfitting, type Overfit, superiorAbility } from './overfit.ts';
import { type Neighbour, type Regimes, regimes, sensitivity, wrongDates } from './robustness.ts';
import {
  type Deflated,
  deflatedSharpe,
  minimumTrackRecord,
  probabilisticSharpe,
} from './sharpe.ts';

export type Status = 'pass' | 'warn' | 'fail' | 'skip';
export type Verdict = 'survives' | 'inconclusive' | 'rejected';

export interface Check {
  id: string;
  title: string;
  /** The question the check answers. */
  question: string;
  status: Status;
  /** What was found, in one sentence. */
  finding: string;
  /** Failing a core check rejects the strategy. */
  core: boolean;
}

export interface JudgeOptions {
  /** How many strategies were tried in total, including this one. */
  trials?: number;
  /** Return series of the attempts in five-day blocks, when they were kept. */
  history?: ArrayLike<number>[];
  /** First locked day, as an index. Defaults to the last fifth of the data. */
  locked?: number;
  seed?: number;
  /** Skips the slower checks. Used by the calibration study. */
  quick?: boolean;
}

export interface Judgement {
  verdict: Verdict;
  summary: string;
  checks: Check[];
  trials: number;
  /** Day indexes: first day with a position, first locked day, and end. */
  range: { start: number; locked: number; end: number };
  dates: { start: string; locked: string; end: string };
  backtest: Backtest;
  research: Metrics;
  lockedMetrics: Metrics;
  deflated: Deflated;
  overfit: Overfit | null;
  spa: { statistic: number; p: number } | null;
  regimes: Regimes;
  neighbours: Neighbour[];
  timing: { p: number; typical: number } | null;
  exposure: Exposure | null;
  /** Yearly Sharpe ratio at multiples of the stated cost. */
  costs: { multiple: number; sharpe: number }[];
}

const two = (v: number) => (Math.abs(v) < 0.005 ? '0.00' : v.toFixed(2));
const percent = (v: number) => `${(v * 100).toFixed(0)}%`;

export const lockedStart = (panel: Panel) => Math.floor(panel.days.length * 0.8);

export function judge(program: Program, dataset: Panel, options: JudgeOptions = {}): Judgement {
  const { trials = 1, seed = 1, quick = false } = options;
  const panel = universeOf(program, dataset);
  const end = panel.days.length;
  const locked = options.locked ?? lockedStart(panel);
  const spec = program.portfolio;
  const cache = new ResultCache(64);
  const signalOf = (p: Panel) => evaluate(program, p);
  const signal = signalOf(panel);
  const targets = buildTargets(signal, panel, spec);
  const backtest = runBacktest(targets, panel, spec);
  const start = Math.min(backtest.start, end);
  const checks: Check[] = [];
  const add = (c: Check) => checks.push(c);

  if (locked - start < 252 || end - locked < 60) {
    throw new Error(
      `There is too little data after the ${program.warmup}-day warm-up. At least one year before the locked period is needed.`,
    );
  }
  const early = backtest.returns.subarray(start, locked);
  const late = backtest.returns.subarray(locked, end);
  const research = measure(early);
  const lockedMetrics = measure(late);

  const leak = detectLeak(signalOf, panel, { cuts: quick ? 1 : 4 });
  add({
    id: 'causality',
    title: 'No view of the future',
    question: 'Does any signal change when later data is hidden?',
    status: leak.clean ? 'pass' : 'fail',
    finding: leak.clean
      ? `Nothing changed when the data was cut at ${leak.cuts} different days.`
      : `${percent(leak.changed)} of the signals changed, so the strategy uses data it could not have had.`,
    core: true,
  });

  const costs = [0, 1, 2, 4].map((multiple) => {
    const s = { ...spec, cost: spec.cost * multiple, impact: spec.impact * multiple };
    const run = simulate(targets, panel, s);
    return { multiple, sharpe: sharpe(run.returns.subarray(start, locked)) };
  });
  const free = costs[0]!;
  const once = costs[1]!;
  const twice = costs[2]!;
  const turnover =
    (backtest.turnover.subarray(start, locked).reduce((s, v) => s + v, 0) / early.length) * 252;
  add({
    id: 'costs',
    title: 'Pays for its trading',
    question: 'Is anything left after costs, and after twice the costs?',
    status: once.sharpe <= 0 ? 'fail' : twice.sharpe <= 0 ? 'warn' : 'pass',
    finding: `Sharpe is ${two(free.sharpe)} before costs, ${two(once.sharpe)} after, and ${two(twice.sharpe)} at double cost. It trades ${turnover.toFixed(0)} times its value each year.`,
    core: true,
  });

  const deflated = deflatedSharpe(early, trials);
  add({
    id: 'luck',
    title: 'Better than luck',
    question: 'Would the best of this many random strategies look as good?',
    status: deflated.probability >= 0.95 ? 'pass' : deflated.probability >= 0.8 ? 'warn' : 'fail',
    finding:
      trials > 1
        ? `The best of ${trials.toLocaleString('en-US')} random strategies would reach a Sharpe near ${two(deflated.hurdle)}. This one has ${two(deflated.observed)}, which beats luck with ${percent(deflated.probability)} confidence.`
        : `With a single attempt, a Sharpe of ${two(deflated.observed)} beats zero with ${percent(deflated.probability)} confidence.`,
    core: true,
  });

  const history = options.history?.filter((h) => h.length === options.history![0]!.length) ?? [];
  let overfit: Overfit | null = null;
  let spa: Judgement['spa'] = null;
  if (history.length >= 10) {
    overfit = backtestOverfitting(history);
    spa = superiorAbility(history, { seed, samples: quick ? 200 : 400 });
  }
  add({
    id: 'selection',
    title: 'The search picks real winners',
    question: 'Do the best attempts in one half of the data stay good in the other half?',
    status: !overfit
      ? 'skip'
      : overfit.probability < 0.2
        ? 'pass'
        : overfit.probability < 0.5
          ? 'warn'
          : 'fail',
    finding: overfit
      ? `The winner fell into the worse half of all attempts in ${percent(overfit.probability)} of ${overfit.points.length} splits.`
      : 'This needs the results of at least ten attempts from a search.',
    core: true,
  });
  add({
    id: 'multiple',
    title: 'Holds up against all attempts',
    question: 'Is the best attempt better than zero once every attempt is counted?',
    status: !spa ? 'skip' : spa.p < 0.05 ? 'pass' : spa.p < 0.2 ? 'warn' : 'fail',
    finding: spa
      ? `The superior predictive ability test gives p = ${spa.p.toFixed(3)}.`
      : 'This needs the results of at least ten attempts from a search.',
    core: false,
  });

  const kept = lockedMetrics.sharpe / research.sharpe;
  const lockedSure = probabilisticSharpe(late);
  add({
    id: 'locked',
    title: 'Works on locked data',
    question: 'Does it still work on the years that were set aside?',
    status:
      lockedMetrics.sharpe <= 0
        ? 'fail'
        : research.sharpe > 0 && kept >= 0.4 && lockedSure >= 0.8
          ? 'pass'
          : 'warn',
    finding: `From ${fromDay(panel.days[locked]!)}, Sharpe is ${two(lockedMetrics.sharpe)}, against ${two(research.sharpe)} before.`,
    core: true,
  });

  const parts = regimes(backtest.returns, panel, start, locked);
  const all = [...parts.conditions, ...parts.periods];
  const bad = all.filter((s) => s.sharpe <= 0);
  const widest = parts.periods.reduce((a, b) => (b.profit > a.profit ? b : a));
  add({
    id: 'regimes',
    title: 'Works in different markets',
    question: 'Does the profit come from one period or one kind of market?',
    status: bad.length === 0 && widest.profit < 0.7 ? 'pass' : bad.length <= 2 ? 'warn' : 'fail',
    finding: bad.length
      ? `It lost money in ${bad.length} of ${all.length} slices: ${bad.map((s) => s.name.toLowerCase()).join(', ')}.`
      : `It made money in all ${all.length} slices. The best quarter of the data gave ${percent(widest.profit)} of the profit.`,
    core: false,
  });

  const near = quick ? [] : sensitivity(program.ast, panel, locked, cache);
  if (near.length) {
    const sorted = near.map((n) => n.sharpe).sort((a, b) => a - b);
    const middle = sorted[sorted.length >> 1]!;
    const worst = near.reduce((a, b) => (b.sharpe < a.sharpe ? b : a));
    const share = research.sharpe > 0 ? middle / research.sharpe : 0;
    add({
      id: 'settings',
      title: 'Not tuned to one setting',
      question: 'Does it survive small changes to its numbers?',
      status: share >= 0.7 && worst.sharpe > 0 ? 'pass' : share >= 0.4 ? 'warn' : 'fail',
      finding: `Across ${near.length} nearby versions the typical Sharpe is ${two(middle)}. The worst changes ${worst.change} and gives ${two(worst.sharpe)}.`,
      core: false,
    });
  } else {
    add({
      id: 'settings',
      title: 'Not tuned to one setting',
      question: 'Does it survive small changes to its numbers?',
      status: 'skip',
      finding: quick ? 'Not run.' : 'The strategy has no numbers to change.',
      core: false,
    });
  }

  const timing = quick
    ? null
    : wrongDates(signal, panel, spec, free.sharpe, { seed, from: program.warmup, to: locked });
  add({
    id: 'timing',
    title: 'Timing matters',
    question: 'Does the same signal on the wrong dates do worse?',
    status: !timing ? 'skip' : timing.p < 0.05 ? 'pass' : timing.p < 0.2 ? 'warn' : 'fail',
    finding: timing
      ? `On random wrong dates the typical Sharpe before costs is ${two(timing.typical)}, against ${two(free.sharpe)} on the right ones (p = ${timing.p.toFixed(2)}).`
      : 'Not run.',
    core: false,
  });

  let exposure: Exposure | null = null;
  if (!quick && panel.assets.length >= 3) {
    try {
      exposure = factorExposure(backtest.gross, buildFactors(panel), Math.max(start, 320), locked);
    } catch {
      // A universe this small can make two factors identical, and then there is no answer.
    }
  }
  const main = exposure?.betas.reduce((a, b) => (Math.abs(b.t) > Math.abs(a.t) ? b : a));
  add({
    id: 'factors',
    title: 'More than a known effect',
    question: 'Is there return left after common factors are removed?',
    status: !exposure
      ? 'skip'
      : exposure.alphaT > 2
        ? 'pass'
        : exposure.alphaT > 0
          ? 'warn'
          : 'fail',
    finding: exposure
      ? `Known factors explain ${percent(exposure.r2)} of its moves, mostly "${main!.name.toLowerCase()}". The rest earns ${(exposure.alpha * 100).toFixed(1)}% a year (t = ${exposure.alphaT.toFixed(1)}).`
      : 'Not enough assets to build the factors.',
    core: false,
  });

  const survivors = inspect(panel).survivorship;
  add({
    id: 'survivorship',
    title: 'Includes the failures',
    question: 'Does the dataset contain assets that later disappeared?',
    status: survivors.warning || !survivors.delisted ? 'warn' : 'pass',
    finding:
      survivors.warning ??
      (survivors.delisted
        ? `${survivors.delisted} of ${panel.assets.length} assets stopped trading and were included.`
        : 'No asset stopped trading. The list was chosen with hindsight, which can flatter results.'),
    core: false,
  });

  const need = minimumTrackRecord(early);
  add({
    id: 'evidence',
    title: 'Enough history',
    question: 'Is the record long enough to support the result?',
    status: need <= early.length && backtest.trades.length >= 50 ? 'pass' : 'warn',
    finding: Number.isFinite(need)
      ? `A Sharpe of ${two(research.sharpe)} needs ${(need / 252).toFixed(1)} years to stand out from zero. There are ${(early.length / 252).toFixed(1)}, with ${backtest.trades.length.toLocaleString('en-US')} trades.`
      : 'No amount of history helps, because the strategy lost money.',
    core: false,
  });

  const { verdict, summary } = decide(checks);
  return {
    verdict,
    summary,
    checks,
    trials,
    range: { start, locked, end },
    dates: {
      start: fromDay(panel.days[Math.min(start, end - 1)]!),
      locked: fromDay(panel.days[locked]!),
      end: fromDay(panel.days[end - 1]!),
    },
    backtest,
    research,
    lockedMetrics,
    deflated,
    overfit,
    spa,
    regimes: parts,
    neighbours: near,
    timing: timing && { p: timing.p, typical: timing.typical },
    exposure,
    costs,
  };
}

/** Rejected on any core failure. Survives only if core checks pass and little else is in doubt. */
export function decide(checks: Check[]): { verdict: Verdict; summary: string } {
  const list = (c: Check[]) => c.map((x) => x.title.toLowerCase()).join(', ');
  const core = checks.filter((c) => c.core && c.status !== 'skip');
  const failed = core.filter((c) => c.status === 'fail');
  if (failed.length) {
    return {
      verdict: 'rejected',
      summary: `Failed ${failed.length === 1 ? 'a core check' : `${failed.length} core checks`}: ${list(failed)}.`,
    };
  }
  const doubts = core.filter((c) => c.status === 'warn');
  const other = checks.filter((c) => !c.core && c.status === 'fail');
  if (doubts.length || other.length >= 2) {
    return {
      verdict: 'inconclusive',
      summary: `Nothing rules it out, but there are doubts: ${list([...doubts, ...other])}.`,
    };
  }
  return {
    verdict: 'survives',
    summary: other.length
      ? `Every core check passed. One other check failed: ${list(other)}.`
      : 'No check could reject it. That is not a promise about the future.',
  };
}
