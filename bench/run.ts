/** Regenerates every published number. Studies run side by side; timing runs alone at the end. */
import { execFile } from 'node:child_process';
import { availableParallelism } from 'node:os';
import { fileURLToPath } from 'node:url';
import { promisify } from 'node:util';
import { write } from './shared.ts';

const run = promisify(execFile);
const script = (name: string) => fileURLToPath(new URL(name, import.meta.url));

interface Row {
  strength: number;
  verdict: string;
  naive: boolean;
  sharpe: number;
  later: number;
}

/** [signal strength, markets]. Zero means that no signal was planted. */
const PLAN: [number, number][] = [
  [0, 400],
  [0.01, 80],
  [0.02, 80],
  [0.03, 80],
  [0.04, 80],
  [0.06, 80],
];
const BATCH = 40;
const jobs = PLAN.flatMap(([strength, markets]) =>
  Array.from({ length: markets / BATCH }, (_, i) => [strength, BATCH, 1000 + i * BATCH]),
);
const rows: Row[] = [];
const queue = jobs.slice();
const worker = async () => {
  for (let job = queue.shift(); job; job = queue.shift()) {
    const { stdout } = await run('node', [script('calibrate.ts'), ...job.map(String)], {
      maxBuffer: 1e8,
    });
    for (const line of stdout.trim().split('\n')) rows.push(JSON.parse(line));
  }
};
const lanes = Math.max(1, Math.min(8, availableParallelism() - 2));
await Promise.all([
  ...Array.from({ length: lanes }, worker),
  run('node', [script('showcase.ts')], { maxBuffer: 1e8 }),
]);

/** 95% range for a share, by Wilson's method. */
function range(hits: number, n: number): [number, number] {
  const z = 1.96;
  const p = hits / n;
  const middle = (p + (z * z) / (2 * n)) / (1 + (z * z) / n);
  const half = (z * Math.sqrt((p * (1 - p)) / n + (z * z) / (4 * n * n))) / (1 + (z * z) / n);
  return [Number(Math.max(0, middle - half).toFixed(4)), Number((middle + half).toFixed(4))];
}

const share = (list: Row[], test: (r: Row) => boolean) => {
  const hits = list.filter(test).length;
  return { share: Number((hits / list.length).toFixed(4)), range: range(hits, list.length) };
};
const average = (list: Row[], get: (r: Row) => number) =>
  Number((list.reduce((s, r) => s + get(r), 0) / list.length).toFixed(3));

write('calibration.json', {
  note: 'Best of 150 searched strategies on simulated markets of 40 stocks over 10 years.',
  rows: PLAN.map(([strength]) => {
    const list = rows.filter((r) => r.strength === strength);
    return {
      strength,
      markets: list.length,
      survives: share(list, (r) => r.verdict === 'survives'),
      inconclusive: share(list, (r) => r.verdict === 'inconclusive'),
      naive: share(list, (r) => r.naive),
      sharpe: average(list, (r) => r.sharpe),
      later: average(list, (r) => r.later),
    };
  }),
});
await run('node', [script('speed.ts')]);
console.log('Results are in bench/results.');
