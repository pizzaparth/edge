/** How fast is it? Best of many runs on one thread, with the reference TypeScript for scale. */
import { cpus } from 'node:os';
import {
  buildTargets,
  compileOrThrow,
  dailyReturns,
  evaluate,
  runBacktest,
  runSearch,
  simulate,
  simulateEquities,
} from '@edge/engine';
import { core } from '../packages/engine/src/core/core.ts';
import { KERNELS } from '../packages/engine/src/lang/kernels.ts';
import { WINDOW } from '../tests/reference/kernels.ts';
import { simulate as oldSimulate } from '../tests/reference/simulate.ts';
import { buildTargets as oldTargets } from '../tests/reference/targets.ts';
import { macro, write } from './shared.ts';

function best(work: () => void, runs = 25): number {
  let low = Number.POSITIVE_INFINITY;
  for (let i = 0; i < runs; i++) {
    const t = performance.now();
    work();
    low = Math.min(low, performance.now() - t);
  }
  return Number(low.toFixed(3));
}

const panel = macro();
const large = simulateEquities({ seed: 1, assets: 300, years: 12 }).panel;
const assets = panel.assets.length;
const t = panel.days.length;
const returns = dailyReturns(panel);

const kernels = (['ts_mean', 'ts_std', 'ts_rank', 'ts_corr'] as const).map((op) => {
  const out = new Float64Array(assets * t);
  const typescript = best(() => WINDOW[op](out, returns, returns, assets, t, 63));
  const rust = core().scope((s) => {
    const x = s.copy(returns);
    const o = s.space(assets * t);
    return best(() => core().exports.edge_kernel(KERNELS[op], o, x, x, assets, t, 63));
  });
  return { name: op, typescript, rust };
});

const program = compileOrThrow(
  'signal returns(close, 20) / std(returns(close), 63)\nportfolio {\n volatility 10%\n}',
);
const signal = evaluate(program, panel);
const targets = buildTargets(signal, panel, program.portfolio);
const simulators = [
  {
    name: 'Position sizing',
    typescript: best(() => oldTargets(signal, panel, program.portfolio)),
    rust: best(() => buildTargets(signal, panel, program.portfolio)),
  },
  {
    name: 'Fast simulator',
    typescript: best(() => oldSimulate(targets, panel, program.portfolio)),
    rust: best(() => simulate(targets, panel, program.portfolio)),
  },
];

const strategies = {
  'Mostly arithmetic':
    '(close / lag(close, 5) - 1) * (close / lag(close, 21) - 1) + abs(close / lag(close, 63) - 1) * (close / lag(close, 126) - 1) - (close / lag(close, 252) - 1) / 2',
  'Mostly windows': 'zscore(returns(close, 20), 252) * rank(std(returns(close), 63), 252)',
};
const backends = Object.entries(strategies).map(([name, text]) => {
  const p = compileOrThrow(`signal ${text}`);
  return {
    name,
    fused: best(() => evaluate(p, large, { backend: 'wasm' })),
    stepwise: best(() => evaluate(p, large, { backend: 'interpreter' })),
  };
});

const began = performance.now();
const search = runSearch(panel, { budget: 1000, seed: 1 });
const seconds = (performance.now() - began) / 1000;

write('speed.json', {
  machine: cpus()[0]?.model ?? 'unknown',
  node: process.version,
  panel: { assets, days: t },
  milliseconds: {
    kernels,
    simulators,
    backends: { assets: large.assets.length, days: large.days.length, rows: backends },
    eventBacktest: best(() => runBacktest(targets, panel, program.portfolio), 10),
  },
  search: { strategies: search.trials.length, seconds: Number(seconds.toFixed(2)) },
});
