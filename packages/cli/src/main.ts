#!/usr/bin/env node
import { existsSync, readFileSync, writeFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { parseArgs, styleText } from 'node:util';
import {
  attemptsOn,
  compile,
  type Experiment,
  FAMILIES,
  finishSearch,
  hashPanel,
  inspect,
  leadLag,
  listing,
  renderReport,
  rerun,
  runExperiment,
  type SearchOptions,
  type Status,
  scanFeatures,
  scanPairs,
  search,
  sharpe,
  tradePair,
  wasmStats,
} from '@edge/engine';
import { type Dataset, openDataset, reopen } from './datasets.ts';
import { createLab } from './server.ts';
import { RunStore } from './store.ts';

const HELP = `Edge: a research lab for trading strategies. It never places a trade.

  edge search                 look for strategies and judge the best one
  edge test FILE              judge a strategy you wrote
  edge check FILE             compile a strategy and show the result
  edge data                   describe a dataset and its problems
  edge pairs                  look for pairs that move together
  edge scan                   look for variables that predict returns
  edge runs                   list past experiments, including failures
  edge show ID                show one experiment
  edge report ID              write its report as an HTML file
  edge rerun ID               repeat it and compare every number
  edge lab                    open the lab in your browser

Options
  --data NAME                 macro (default), sim:SEED, sim:SEED:momentum:0.03,
                              or a CSV file
  --budget N                  strategies to try in a search (default 1000)
  --families A,B              ${FAMILIES.map((f) => f.key).join(', ')}
  --seed N                    random seed (default 1)
  --attempts N                attempts made elsewhere, to count against the result
  --runs FOLDER               where experiments are kept (default ./runs)
  --out FILE                  where to write a report
  --port N                    port for the lab (default 4310)
`;

const { values, positionals } = parseArgs({
  allowPositionals: true,
  options: {
    data: { type: 'string' },
    budget: { type: 'string' },
    families: { type: 'string' },
    seed: { type: 'string' },
    attempts: { type: 'string' },
    runs: { type: 'string' },
    out: { type: 'string' },
    port: { type: 'string' },
    help: { type: 'boolean', short: 'h' },
  },
});

const store = new RunStore(resolve(values.runs ?? 'runs'));
const whole = (text: string | undefined, name: string, fallback: number, min = 0) => {
  if (text === undefined) return fallback;
  const n = Number(text);
  if (!Number.isInteger(n) || n < min)
    throw new Error(`--${name} needs a whole number of at least ${min}.`);
  return n;
};
const colour = (format: Parameters<typeof styleText>[0], text: string) => styleText(format, text);
const pad = (text: string, width: number) => text.padEnd(width);
const right = (text: string, width: number) => text.padStart(width);
const MARK: Record<Status, string> = {
  pass: colour('green', 'pass '),
  warn: colour('yellow', 'doubt'),
  fail: colour('red', 'fail '),
  skip: colour('gray', '  -  '),
};
const VERDICT = {
  survives: colour(['green', 'bold'], 'SURVIVES'),
  inconclusive: colour(['yellow', 'bold'], 'INCONCLUSIVE'),
  rejected: colour(['red', 'bold'], 'REJECTED'),
};

function needed(what: string): string {
  const value = positionals[1];
  if (!value) throw new Error(`This command needs ${what}.`);
  return value;
}

function show(e: Experiment) {
  const r = e.result;
  console.log(`\n${colour('bold', e.name)}  ${colour('gray', e.id)}\n\n${e.source.trim()}\n`);
  console.log(`${VERDICT[r.verdict]}  ${r.summary}\n`);
  for (const c of r.checks)
    console.log(`${MARK[c.status]}  ${pad(c.title, 34)} ${colour('gray', c.finding)}`);
  console.log(`\nAttempts counted: ${e.attempts.toLocaleString('en-US')}`);
}

function finish(e: Experiment, data: Dataset) {
  const folder = store.save(e, data.panel);
  show(e);
  console.log(`Saved to ${folder}`);
}

const earlier = (data: Dataset) =>
  whole(values.attempts, 'attempts', 0) + attemptsOn(store.list(), hashPanel(data.panel));

const commands: Record<string, () => void> = {
  search() {
    const data = openDataset(values.data);
    const options: SearchOptions = {
      budget: whole(values.budget, 'budget', 1000, 20),
      seed: whole(values.seed, 'seed', 1),
    };
    if (values.families) {
      options.families = values.families.split(',');
      const unknown = options.families.find((f) => !FAMILIES.some((x) => x.key === f));
      if (unknown) throw new Error(`There is no family called "${unknown}".`);
    }
    const before = earlier(data);
    const steps = search(data.panel, options);
    let step = steps.next();
    const live = process.stderr.isTTY;
    while (!step.done) {
      const p = step.value;
      if (live) {
        const best = p.best
          ? `best so far: Sharpe ${p.best.train.toFixed(2)}, ${p.best.signal}`
          : '';
        const line = `${right(String(p.done), 5)} / ${p.budget}  generation ${p.generation}  ${best}`;
        process.stderr.write(`\r\x1b[2K${line.slice(0, (process.stderr.columns ?? 100) - 1)}`);
      }
      step = steps.next();
    }
    if (live) process.stderr.write('\r\x1b[2K');
    const created = new Date().toISOString();
    finish(
      finishSearch(
        {
          panel: data.panel,
          spec: data.spec,
          options,
          seed: options.seed!,
          earlier: before,
          created,
        },
        step.value,
      ),
      data,
    );
  },
  test() {
    const source = readFileSync(needed('a strategy file'), 'utf8');
    const data = openDataset(values.data);
    if (!report(source, data)) return;
    finish(
      runExperiment({
        panel: data.panel,
        spec: data.spec,
        source,
        seed: whole(values.seed, 'seed', 1),
        earlier: earlier(data),
        created: new Date().toISOString(),
      }),
      data,
    );
  },
  check() {
    const source = readFileSync(needed('a strategy file'), 'utf8');
    const data = openDataset(values.data);
    const program = report(source, data);
    if (!program) return;
    const stats = wasmStats(program, data.panel);
    console.log(listing(program.nodes).join('\n'));
    console.log(
      `\n${program.operations.before} operations written, ${program.operations.after} after optimisation.` +
        `\n${stats.fused} run inside ${stats.loops} fused loop${stats.loops === 1 ? '' : 's'}, in ${stats.bytes} bytes of WebAssembly.` +
        `\nNeeds ${program.warmup} days of history.`,
    );
  },
  data() {
    const data = openDataset(values.data ?? positionals[1]);
    const q = inspect(data.panel, data.issues);
    console.log(
      `\n${colour('bold', data.panel.name)}\n${q.from} to ${q.to}, ${q.days} days, ${q.calendar} calendar\n`,
    );
    for (const a of q.assets) {
      console.log(
        `${pad(a.symbol, 10)} ${pad(a.name, 26)} ${pad(a.class, 10)} ${a.first} to ${a.last} ${right(`${(a.coverage * 100).toFixed(1)}%`, 7)}${a.delisted ? '  stopped trading' : ''}`,
      );
    }
    if (q.issues.length) console.log('\nProblems found');
    for (const i of q.issues)
      console.log(
        `${pad(i.asset, 10)} ${pad(i.kind, 13)} ${right(String(i.count), 4)}  ${colour('gray', i.detail)}`,
      );
    if (q.survivorship.warning) console.log(`\n${colour('yellow', q.survivorship.warning)}`);
    console.log(`\n${q.notes.join('\n')}`);
  },
  pairs() {
    const { panel } = openDataset(values.data);
    const locked = Math.floor(panel.days.length * 0.8);
    console.log(
      '\nPair                 p, adjusted   half-life   Sharpe before and after the lock',
    );
    for (const p of scanPairs(panel, locked).slice(0, 12)) {
      const trade = tradePair(panel, p.a, p.b);
      const s = (from: number, to: number) => sharpe(trade.returns.subarray(from, to)).toFixed(2);
      console.log(
        `${pad(`${p.a} / ${p.b}`, 20)} ${right(p.adjusted.toFixed(3), 11)} ${right(`${p.halfLife.toFixed(0)} days`, 11)}   ${right(s(252, locked), 6)} ${right(s(locked, panel.days.length), 6)}`,
      );
    }
  },
  scan() {
    const { panel } = openDataset(values.data);
    const locked = Math.floor(panel.days.length * 0.8);
    console.log('\nDoes it predict the next month?   rank correlation   information   p, adjusted');
    for (const f of scanFeatures(panel, locked)) {
      console.log(
        `${pad(f.name, 34)} ${right(f.rank.toFixed(3), 15)} ${right(f.information.toFixed(4), 13)} ${right(f.adjusted.toFixed(3), 13)}${f.nonlinear ? '  nonlinear' : ''}`,
      );
    }
    console.log('\nDoes one lead another by a day?   correlation   p, adjusted');
    for (const l of leadLag(panel, locked).slice(0, 8)) {
      console.log(
        `${pad(`${l.leader}, then ${l.follower}`, 34)} ${right(l.correlation.toFixed(3), 10)} ${right(l.adjusted.toExponential(1), 13)}`,
      );
    }
  },
  runs() {
    const all = store.list();
    if (!all.length) return console.log('No experiments yet. Start with "edge search".');
    for (const e of all) {
      console.log(
        `${e.id}  ${e.created.slice(0, 16).replace('T', ' ')}  ${pad(e.kind, 8)} ${pad(e.name.slice(0, 30), 31)} ${right(e.result.research.sharpe.toFixed(2), 6)} ${right(e.result.lockedMetrics.sharpe.toFixed(2), 6)}  ${VERDICT[e.result.verdict]}`,
      );
    }
  },
  show() {
    show(store.find(needed('an experiment id')));
  },
  report() {
    const e = store.find(needed('an experiment id'));
    const file = resolve(values.out ?? `${e.id}.html`);
    let panel: Dataset['panel'] | undefined;
    if (e.dataset.spec.kind !== 'import' || values.data)
      panel = reopen(e.dataset.spec, values.data).panel;
    writeFileSync(file, renderReport(e, panel));
    console.log(`Wrote ${file}`);
  },
  rerun() {
    const old = store.find(needed('an experiment id'));
    const { panel } = reopen(old.dataset.spec, values.data);
    const { same, reasons } = rerun(old, panel, new Date().toISOString());
    console.log(same ? colour('green', 'Every number matches.') : colour('red', reasons.join(' ')));
    if (!same) process.exitCode = 1;
  },
  lab() {
    const site = fileURLToPath(new URL('../../../apps/web/dist', import.meta.url));
    if (!existsSync(site)) throw new Error('The lab has not been built yet. Run "npm run lab".');
    const port = whole(values.port, 'port', 4310, 1);
    const server = createLab(site, store);
    server.on('error', (error: NodeJS.ErrnoException) => {
      console.error(
        error.code === 'EADDRINUSE'
          ? `Port ${port} is in use. Choose another with --port.`
          : error.message,
      );
      process.exitCode = 1;
    });
    server.listen(port, '127.0.0.1', () => {
      console.log(
        `The lab is at http://localhost:${port}/lab/\nExperiments are kept in ${store.folder}\nPress Ctrl+C to stop.`,
      );
    });
  },
};

/** Print compiler messages with the line they refer to. */
function report(source: string, data: Dataset) {
  const { program, diagnostics } = compile(source, data.panel.units);
  const lines = source.split('\n');
  for (const d of diagnostics) {
    const tone = d.severity === 'error' ? 'red' : 'yellow';
    const line = lines[d.line - 1] ?? '';
    const width = Math.max(1, Math.min(d.end, d.start + line.length - d.column + 1) - d.start);
    console.error(`${colour(tone, d.severity)}: ${d.message}`);
    console.error(
      `${right(String(d.line), 4)} | ${line}\n     | ${' '.repeat(d.column - 1)}${colour(tone, '^'.repeat(width))}`,
    );
    if (d.hint) console.error(`       ${d.hint}`);
  }
  if (!program) process.exitCode = 1;
  return program;
}

const [command] = positionals;
try {
  if (!command || values.help) console.log(HELP);
  else if (commands[command]) commands[command]();
  else throw new Error(`There is no command called "${command}". Run "edge --help".`);
} catch (error) {
  console.error((error as Error).message);
  process.exitCode = 1;
}
