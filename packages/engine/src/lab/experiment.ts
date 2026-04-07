/** Experiments: everything needed to repeat a result, and the result itself. */
import { hashPanel, sha256 } from '../data/hash.ts';
import type { Panel } from '../data/panel.ts';
import type { SimulationOptions } from '../data/simulate.ts';
import {
  runSearch,
  type SearchOptions,
  type SearchResult,
  type Trial,
  trialSource,
} from '../discovery/search.ts';
import { compileOrThrow, universeOf } from '../lang/program.ts';
import { type Judgement, judge, lockedStart } from '../validity/judge.ts';

export const ENGINE_VERSION = '1.0.0';

/** How to get the dataset again. */
export type DatasetSpec =
  | { kind: 'macro' }
  | { kind: 'simulated'; options: SimulationOptions }
  | { kind: 'import'; name: string };

export interface Experiment {
  schema: 1;
  id: string;
  kind: 'strategy' | 'search';
  created: string;
  engine: string;
  name: string;
  dataset: {
    spec: DatasetSpec;
    name: string;
    hash: string;
    from: string;
    to: string;
    assets: number;
  };
  source: string;
  seed: number;
  /** Attempts counted against this result, including earlier ones on the same data. */
  attempts: number;
  /** Attempts made before this experiment started. */
  earlier: number;
  search: { options: SearchOptions; discarded: number; trials: Trial[]; chosen: number } | null;
  result: Omit<Judgement, 'backtest'> & {
    returns: number[];
    days: number[];
    trades: number;
    costsPaid: number;
    profit: { symbol: string; value: number }[];
  };
  /** Hash of the result, to compare a rerun against. */
  resultHash: string;
}

/** Round to nine significant digits, so that tiny differences between machines do not matter. */
const tidy = (_: string, v: unknown) =>
  typeof v === 'number' ? (Number.isFinite(v) ? Number(v.toPrecision(9)) : null) : v;

export const hashResult = (result: Experiment['result']) => sha256(JSON.stringify(result, tidy));

export interface RunInput {
  panel: Panel;
  spec: DatasetSpec;
  source: string;
  seed?: number;
  earlier?: number;
  /** Filled in by the caller, because the engine does not read the clock. */
  created: string;
}

/** Judge one strategy and record it. */
export function runExperiment(input: RunInput): Experiment {
  const { panel, source, seed = 1, earlier = 0 } = input;
  const program = compileOrThrow(source, panel.units);
  const judgement = judge(program, panel, { trials: earlier + 1, seed });
  return record(input, program.ast.name, source, judgement, null);
}

/** Search, then judge the best candidate against every attempt that was made. */
export function runSearchExperiment(
  input: Omit<RunInput, 'source'> & { options: SearchOptions },
): Experiment {
  return finishSearch(input, runSearch(input.panel, input.options));
}

export function finishSearch(
  input: Omit<RunInput, 'source'> & { options: SearchOptions },
  search: SearchResult,
  choice = 0,
): Experiment {
  const best = search.finalists[choice];
  if (!best) throw new Error('The search found no strategy that trades. Try a larger budget.');
  const source = trialSource(best, search.portfolio);
  const program = compileOrThrow(source, input.panel.units);
  const judgement = judge(program, input.panel, {
    trials: search.trials.length + (input.earlier ?? 0),
    history: search.history,
    locked: search.locked,
    seed: input.seed ?? 1,
  });
  return record(input, program.ast.name, source, judgement, {
    options: input.options,
    discarded: search.discarded,
    trials: search.trials,
    chosen: best.id,
  });
}

function record(
  input: Omit<RunInput, 'source'>,
  name: string,
  source: string,
  judgement: Judgement,
  search: Experiment['search'],
): Experiment {
  const { backtest, ...rest } = judgement;
  const panel = universeOf(compileOrThrow(source, input.panel.units), input.panel);
  const { start } = judgement.range;
  const result: Experiment['result'] = {
    ...rest,
    returns: Array.from(backtest.returns.subarray(start), (v) => Number(v.toPrecision(7))),
    days: Array.from(panel.days.subarray(start)),
    trades: backtest.trades.length,
    costsPaid: backtest.costs,
    profit: panel.assets.map((a, i) => ({ symbol: a.symbol, value: backtest.profit[i]! })),
  };
  const hash = hashPanel(input.panel);
  const earlier = input.earlier ?? 0;
  const seed = input.seed ?? 1;
  const identity = JSON.stringify([
    ENGINE_VERSION,
    hash,
    source,
    seed,
    earlier,
    search?.options ?? null,
  ]);
  return {
    schema: 1,
    id: sha256(identity).slice(0, 12),
    kind: search ? 'search' : 'strategy',
    created: input.created,
    engine: ENGINE_VERSION,
    name,
    dataset: {
      spec: input.spec,
      name: input.panel.name,
      hash,
      from: judgement.dates.start,
      to: judgement.dates.end,
      assets: input.panel.assets.length,
    },
    source,
    seed,
    attempts: judgement.trials,
    earlier,
    search,
    result,
    resultHash: hashResult(result),
  };
}

export interface Rerun {
  same: boolean;
  /** Why the comparison is not exact, if it is not. */
  reasons: string[];
  experiment: Experiment;
}

/** Repeat an experiment and compare every number. */
export function rerun(old: Experiment, panel: Panel, created: string): Rerun {
  const input = { panel, spec: old.dataset.spec, seed: old.seed, earlier: old.earlier, created };
  const experiment = old.search
    ? runSearchExperiment({ ...input, options: old.search.options })
    : runExperiment({ ...input, source: old.source });
  const reasons: string[] = [];
  if (experiment.dataset.hash !== old.dataset.hash) reasons.push('The data has changed.');
  if (experiment.engine !== old.engine) reasons.push('The engine version has changed.');
  if (experiment.resultHash !== old.resultHash) reasons.push('The results differ.');
  return { same: experiment.resultHash === old.resultHash, reasons, experiment };
}

/** Attempts already made on a dataset. Each one makes the next result less convincing. */
export function attemptsOn(
  experiments: Pick<Experiment, 'dataset' | 'search' | 'source'>[],
  hash: string,
): number {
  let total = 0;
  const seen = new Set<string>();
  for (const e of experiments) {
    if (e.dataset.hash !== hash) continue;
    if (e.search) total += e.search.trials.length;
    else if (!seen.has(e.source)) total++;
    seen.add(e.source);
  }
  return total;
}

/** Check that a file really is an experiment before using it. */
export function readExperiment(json: string): Experiment {
  let value: Experiment;
  try {
    value = JSON.parse(json);
  } catch {
    throw new Error('This file is not valid JSON.');
  }
  const good =
    value?.schema === 1 &&
    /^[0-9a-f]{12}$/.test(value.id) &&
    typeof value.source === 'string' &&
    typeof value.name === 'string' &&
    Array.isArray(value.result?.checks) &&
    Array.isArray(value.result?.returns);
  if (!good) throw new Error('This file is not an Edge experiment.');
  return value;
}

export { lockedStart };
