/** Talks to the engine in its worker. Every method returns a promise. */
import macroUrl from '../../../data/macro/macro.csv?url';
import type * as T from './types.ts';

type Waiting = { resolve: (value: unknown) => void; reject: (error: Error) => void };

const waiting = new Map<number, Waiting>();
let worker: Worker | undefined;
let count = 0;

function connect(): Worker {
  if (worker) return worker;
  worker = new Worker(new URL('./worker.ts', import.meta.url), { type: 'module' });
  worker.onmessage = ({ data }: MessageEvent<{ id: number; ok?: unknown; error?: string }>) => {
    const w = waiting.get(data.id);
    waiting.delete(data.id);
    if (data.error === undefined) w?.resolve(data.ok);
    else w?.reject(new Error(data.error));
  };
  worker.onerror = () => {
    for (const w of waiting.values()) w.reject(new Error('The engine could not start.'));
    waiting.clear();
  };
  return worker;
}

export function ask<R>(request: { op: string } & Record<string, unknown>): Promise<R> {
  return new Promise((resolve, reject) => {
    const id = ++count;
    waiting.set(id, { resolve: resolve as Waiting['resolve'], reject });
    connect().postMessage({ id, request });
  });
}

const now = () => new Date().toISOString();

export const engine = {
  open: (key: string, origin: T.Origin, text = '') =>
    ask<T.DatasetInfo>({ op: 'open', key, origin, text }),
  language: () => ask<T.Language>({ op: 'language' }),
  compile: (source: string, key: string | null) =>
    ask<{ diagnostics: T.Diagnostic[]; program: T.Compiled | null }>({
      op: 'compile',
      key,
      source,
    }),
  race: (key: string, source: string) => ask<T.Race>({ op: 'race', key, source }),
  preview: (key: string, source: string, attempts: number) =>
    ask<T.Preview>({ op: 'preview', key, source, attempts }),
  test: (key: string, source: string, past: T.Past, seed = 1) =>
    ask<T.Experiment>({ op: 'test', key, source, seed, past, created: now() }),
  searchStart: (key: string, options: Partial<T.SearchOptions>) =>
    ask<null>({ op: 'searchStart', key, options }),
  searchStep: (key: string) => ask<T.SearchStep>({ op: 'searchStep', key }),
  /** The line in the log for a search that has shown its attempts so far. */
  searchStop: (key: string) => ask<T.Entry>({ op: 'searchStop', key, created: now() }),
  searchFinish: (key: string, past: T.Past, seed: number, choice = 0) =>
    ask<{ experiment: T.Experiment; finalists: number[] }>({
      op: 'searchFinish',
      key,
      seed,
      past,
      created: now(),
      choice,
    }),
  series: (r: T.Outcome, seed: number) =>
    ask<T.SeriesView>({
      op: 'series',
      returns: r.returns,
      days: r.days,
      locked: r.range.locked - r.range.start,
      seed,
    }),
  walkForward: (key: string, source: string) => ask<T.WalkView>({ op: 'walkForward', key, source }),
  explore: (key: string, asset: number) => ask<T.AssetView>({ op: 'explore', key, asset }),
  relations: <R>(key: string, kind: string) => ask<R>({ op: 'relations', key, kind }),
  pair: (key: string, a: string, b: string) => ask<T.PairView>({ op: 'pair', key, a, b }),
  allocate: (
    series: { name: string; days: number[]; returns: number[] }[],
    drawdownLimit: number | null,
  ) => ask<T.AllocationView>({ op: 'allocate', series, drawdownLimit }),
  entry: (experiment: T.Experiment) => ask<T.Entry>({ op: 'entry', experiment }),
  past: (entries: T.Entry[], market: string) => ask<T.Past>({ op: 'past', entries, market }),
  read: (text: string) => ask<T.Experiment>({ op: 'read', text }),
  report: (experiment: T.Experiment) => ask<string>({ op: 'report', experiment }),
  rerun: (key: string, experiment: T.Experiment) =>
    ask<{ same: boolean; reasons: string[] }>({ op: 'rerun', key, experiment }),
};

let macro: Promise<string> | undefined;

/** The bundled dataset, as text. Loaded once, and only when something needs it. */
export function macroText(): Promise<string> {
  macro ??= fetch(macroUrl)
    .then((r) => {
      if (!r.ok) throw new Error('The dataset could not be loaded.');
      return r.text();
    })
    .catch((error) => {
      macro = undefined;
      throw error;
    });
  return macro;
}
