/**
 * Is the referee any good? Runs the whole pipeline on made-up markets where the truth is known.
 *
 * Usage: node bench/calibrate.ts STRENGTH MARKETS FIRST_SEED
 * Prints one JSON line per market: search 150 strategies, take the best, and judge it.
 */
import {
  compileOrThrow,
  judge,
  probabilisticSharpe,
  runSearch,
  simulateEquities,
  trialSource,
} from '@edge/engine';

const [strength, markets, first] = process.argv.slice(2).map(Number) as [number, number, number];
const BUDGET = 150;

for (let seed = first; seed < first + markets; seed++) {
  const { panel } = simulateEquities({
    seed,
    assets: 40,
    years: 10,
    signal: strength ? (seed % 2 ? 'momentum' : 'reversal') : 'none',
    strength,
  });
  const found = runSearch(panel, { budget: BUDGET, population: 40, seed });
  const best = found.finalists[0]!;
  const result = judge(compileOrThrow(trialSource(best, found.portfolio)), panel, {
    trials: found.trials.length,
    history: found.history,
    locked: found.locked,
    quick: true,
    seed,
  });
  // The usual shortcut: take the best backtest and test it as if it were the only one.
  const { start, locked } = result.range;
  const naive = probabilisticSharpe(result.backtest.returns.subarray(start, locked)) > 0.95;
  console.log(
    JSON.stringify({
      strength,
      seed,
      verdict: result.verdict,
      naive,
      sharpe: Number(result.research.sharpe.toFixed(3)),
      later: Number(result.lockedMetrics.sharpe.toFixed(3)),
    }),
  );
}
