/** Genetic programming over strategies. Every attempt is recorded and counted. */
import { aggregate, sharpe } from '../backtest/metrics.ts';
import { simulate } from '../backtest/simulate.ts';
import { buildTargets, dailyReturns } from '../backtest/targets.ts';
import { type Panel, slicePanel } from '../data/panel.ts';
import type { Expr, PortfolioSpec, StrategyAst } from '../lang/ast.ts';
import { DEFAULT_PORTFOLIO } from '../lang/ast.ts';
import { ResultCache } from '../lang/interpret.ts';
import { listing } from '../lang/ir.ts';
import { printExpression, printStrategy } from '../lang/print.ts';
import { compileAst, evaluate } from '../lang/program.ts';
import { Random } from '../math/random.ts';
import { correlation } from '../math/stats.ts';
import { lockedStart } from '../validity/judge.ts';
import { FAMILIES, Grammar, seed as parseSeed, size } from './grammar.ts';

export interface SearchOptions {
  /** Number of different strategies to try. */
  budget?: number;
  population?: number;
  seed?: number;
  /** Families to start from. */
  families?: string[];
  portfolio?: Partial<PortfolioSpec>;
  /** Largest strategy, counted in parts. */
  maxSize?: number;
  /** First locked day. The search never receives data from this day on. */
  locked?: number;
  /** Keep a full equity curve for every attempt. */
  keepCurves?: boolean;
}

export interface Trial {
  id: number;
  signal: string;
  family: string;
  /** Attempts this one was made from. */
  parents: number[];
  generation: number;
  size: number;
  /** Yearly Sharpe ratio on the part used for fitting, and on the part used for choosing. */
  train: number;
  validation: number;
  /** Sharpe on both parts together. */
  sharpe: number;
  turnover: number;
}

export interface SearchProgress {
  done: number;
  budget: number;
  generation: number;
  best: Trial | null;
  /** Attempts since the last update. */
  fresh: Trial[];
}

export interface SearchResult {
  trials: Trial[];
  /** Best attempts that are not copies of each other, best first. */
  finalists: Trial[];
  /** Returns of every attempt in five-day blocks, in the same order as `trials`. */
  history: Float32Array[];
  curves: Float32Array[];
  /** Attempts that did not compile or never traded. */
  discarded: number;
  locked: number;
  split: number;
  portfolio: PortfolioSpec;
}

export const SEARCH_PORTFOLIO: PortfolioSpec = {
  ...DEFAULT_PORTFOLIO,
  volatility: 0.1,
  leverage: 4,
};

/** Price of each extra part, in units of Sharpe. Long formulas have to earn their length. */
const PARSIMONY = 0.012;

interface Member {
  expr: Expr;
  trial: Trial;
  fitness: number;
}

/** Runs as a generator, so the caller can show progress or stop at any time. */
export function* search(
  dataset: Panel,
  options: SearchOptions = {},
): Generator<SearchProgress, SearchResult> {
  const { budget = 1000, population = 80, seed = 1, maxSize = 24, keepCurves = false } = options;
  const locked = options.locked ?? lockedStart(dataset);
  const panel = slicePanel(dataset, 0, locked);
  const portfolio = { ...SEARCH_PORTFOLIO, ...options.portfolio };
  const rng = new Random(seed);
  const grammar = new Grammar(rng, panel.units);
  const cache = new ResultCache(
    Math.max(24, Math.floor(1.2e8 / (panel.assets.length * locked * 8))),
  );
  const returns = dailyReturns(panel);
  const chosen = FAMILIES.filter((f) => !options.families || options.families.includes(f.key));
  if (!chosen.length) throw new Error('Choose at least one family to start from.');

  const trials: Trial[] = [];
  const history: Float32Array[] = [];
  const curves: Float32Array[] = [];
  const seen = new Set<string>();
  let discarded = 0;
  // The first year is warm-up. The rest is split three to one for fitting and choosing.
  const begin = Math.min(260, Math.floor(locked / 5));
  const split = Math.floor(begin + (locked - begin) * 0.75);

  const attempt = (
    expr: Expr,
    family: string,
    parents: number[],
    generation: number,
  ): Member | null => {
    const parts = size(expr);
    if (parts > maxSize) return null;
    const program = compileAst(wrapSignal(expr, portfolio), panel.units);
    if (!program || program.warmup > locked / 3) {
      discarded++;
      return null;
    }
    const key = listing(program.nodes).join();
    if (seen.has(key)) return null;
    seen.add(key);
    const signal = evaluate(program, panel, { backend: 'interpreter', cache });
    const run = simulate(buildTargets(signal, panel, portfolio, returns), panel, portfolio);
    const live = run.returns.subarray(begin);
    if (run.start > split - 252 || live.some((v) => !(v > -0.5))) {
      discarded++;
      return null;
    }
    const train = sharpe(run.returns.subarray(begin, split));
    const trial: Trial = {
      id: trials.length,
      signal: printExpression(expr),
      family,
      parents,
      generation,
      size: parts,
      train,
      validation: sharpe(run.returns.subarray(split)),
      sharpe: sharpe(live),
      turnover: (run.turnover.reduce((s, v) => s + v, 0) / live.length) * 252,
    };
    trials.push(trial);
    history.push(aggregate(live));
    if (keepCurves) curves.push(Float32Array.from(run.returns));
    return { expr, trial, fitness: train - PARSIMONY * parts };
  };

  try {
    let pool: Member[] = [];
    let best: Member | null = null;
    let reported = 0;
    const report = (generation: number): SearchProgress => {
      const fresh = trials.slice(reported);
      reported = trials.length;
      return { done: trials.length, budget, generation, best: best?.trial ?? null, fresh };
    };
    const keep = (m: Member | null) => {
      if (!m) return;
      pool.push(m);
      if (!best || m.fitness > best.fitness) best = m;
    };

    for (const f of chosen)
      for (const s of f.seeds)
        if (trials.length < budget) keep(attempt(parseSeed(s), f.key, [], 0));
    yield report(0);
    for (
      let misses = 0;
      pool.length < population && trials.length < budget && misses < 4000;
      misses++
    ) {
      const f = rng.pick(chosen);
      const start = rng.chance(0.6)
        ? grammar.mutate(parseSeed(rng.pick(f.seeds)))
        : grammar.grow('number', 3);
      keep(attempt(start, f.key, [], 0));
      if (trials.length - reported >= 10) yield report(0);
    }

    const pickParent = () => {
      let winner = rng.pick(pool);
      for (let i = 0; i < 3; i++) {
        const rival = rng.pick(pool);
        if (rival.fitness > winner.fitness) winner = rival;
      }
      return winner;
    };
    let idle = 0;
    for (let generation = 1; trials.length < budget && idle < 8 && pool.length; generation++) {
      const before = trials.length;
      const parents = pool;
      for (
        let i = 0;
        i < population * 3 && trials.length < budget && pool.length < parents.length + population;
        i++
      ) {
        const a = pickParent();
        const roll = rng.uniform();
        if (roll < 0.45) {
          const b = pickParent();
          keep(
            attempt(
              grammar.cross(a.expr, b.expr),
              a.trial.family,
              [a.trial.id, b.trial.id],
              generation,
            ),
          );
        } else if (roll < 0.93) {
          keep(attempt(grammar.mutate(a.expr), a.trial.family, [a.trial.id], generation));
        } else {
          // New blood stops the population from collapsing onto one idea.
          keep(attempt(grammar.grow('number', 3), rng.pick(chosen).key, [], generation));
        }
        if (trials.length - reported >= 10) yield report(generation);
      }
      pool = survivors(pool, population);
      idle = trials.length === before ? idle + 1 : 0;
      yield report(generation);
    }
  } finally {
    cache.dispose();
  }

  return {
    trials,
    finalists: finalists(trials, history),
    history,
    curves,
    discarded,
    locked,
    split,
    portfolio,
  };
}

/** Keep the fittest, but no more than a third of the places for one family. */
function survivors(pool: Member[], population: number): Member[] {
  const count = new Map<string, number>();
  const limit = Math.ceil(population / 3);
  const sorted = pool.slice().sort((a, b) => b.fitness - a.fitness);
  const out: Member[] = [];
  for (const m of sorted) {
    const c = count.get(m.trial.family) ?? 0;
    if (c >= limit) continue;
    count.set(m.trial.family, c + 1);
    out.push(m);
    if (out.length === population) break;
  }
  return out;
}

/** Rank by the weaker of the two periods, and drop near-copies of anything already chosen. */
export function finalists(trials: Trial[], history: Float32Array[], limit = 12): Trial[] {
  const score = (t: Trial) => Math.min(t.train, t.validation) - PARSIMONY * t.size;
  const out: Trial[] = [];
  for (const t of trials.slice().sort((a, b) => score(b) - score(a))) {
    if (out.length === limit) break;
    if (out.some((o) => Math.abs(correlation(history[o.id]!, history[t.id]!)) > 0.8)) continue;
    out.push(t);
  }
  return out;
}

export function wrapSignal(signal: Expr, portfolio: PortfolioSpec): StrategyAst {
  return { name: 'Candidate', hypothesis: '', universe: [], lets: [], signal, portfolio };
}

/** Source code for an attempt, ready to open in the editor. */
export function trialSource(trial: Trial, portfolio: PortfolioSpec): string {
  const family = FAMILIES.find((f) => f.key === trial.family);
  return printStrategy({
    ...wrapSignal(parseSeed(trial.signal), portfolio),
    name: `${family?.name ?? 'Candidate'} ${trial.id}`,
    hypothesis: family?.why ?? '',
  });
}

/** Run a search to the end. */
export function runSearch(panel: Panel, options: SearchOptions = {}): SearchResult {
  const steps = search(panel, options);
  for (;;) {
    const step = steps.next();
    if (step.done) return step.value;
  }
}
