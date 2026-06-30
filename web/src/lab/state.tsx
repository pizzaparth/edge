/** What all views share: the open dataset, the notebook, and the log of attempts. */
import {
  createContext,
  type ReactNode,
  useCallback,
  useContext,
  useEffect,
  useMemo,
  useRef,
  useState,
} from 'react';
import { engine, macroText } from '../engine/client.ts';
import type { DatasetInfo, Entry, Experiment, Origin, Past } from '../engine/types.ts';
import { openStorage, type Storage } from './storage.ts';

export interface Open {
  key: string;
  origin: Origin;
  info: DatasetInfo;
}

interface Lab {
  data: Open | null;
  opening: boolean;
  experiments: Experiment[];
  /** Everything that was ever tried, also what was removed since. */
  ledger: Entry[];
  /** What was done to the open market before. */
  past: Past;
  log: (entry: Entry) => Promise<void>;
  place: string;
  problem: string;
  setProblem: (text: string) => void;
  open: (origin: Origin, text?: string) => Promise<void>;
  save: (e: Experiment) => Promise<void>;
  remove: (id: string) => Promise<void>;
  /** Source text waiting in the editor. */
  draft: string;
  setDraft: (source: string) => void;
}

const Context = createContext<Lab | null>(null);
export const useLab = () => useContext(Context)!;

const NOTHING: Past = { attempts: 0, opened: [], tried: {} };

const START = `strategy "My idea"
because "Say why this should work, before you look at the result."

let move = returns(close, 60)
let risk = std(returns(close), 60)

signal move / risk

portfolio {
  volatility 10%
  max_weight 100%
  rebalance weekly
  cost 2bps
}
`;

/** Read a value kept from the last visit. */
function remembered<T>(name: string, usual: T): T {
  try {
    return (JSON.parse(localStorage.getItem(name) ?? 'null') as T | null) ?? usual;
  } catch {
    return usual;
  }
}
function remember(name: string, value: unknown) {
  try {
    localStorage.setItem(name, JSON.stringify(value));
  } catch {
    // Private windows may refuse. Nothing is lost except convenience.
  }
}

export function Provider({ children }: { children: ReactNode }) {
  const [data, setData] = useState<Open | null>(null);
  const [opening, setOpening] = useState(true);
  const [experiments, setExperiments] = useState<Experiment[]>([]);
  const [ledger, setLedger] = useState<Entry[]>([]);
  const [past, setPast] = useState(NOTHING);
  const [problem, setProblem] = useState('');
  const [draft, setText] = useState(() => remembered('edge.draft', START));
  const [place, setPlace] = useState('');
  const storage = useRef<Storage | null>(null);
  const count = useRef(0);

  const open = useCallback(async (origin: Origin, text?: string) => {
    setOpening(true);
    setProblem('');
    try {
      const key = `d${++count.current}`;
      const csv = text ?? (origin.kind === 'macro' ? await macroText() : '');
      const info = await engine.open(key, origin, csv);
      setData({ key, origin, info });
      if (origin.kind !== 'import') remember('edge.origin', origin);
    } catch (e) {
      setProblem((e as Error).message);
    } finally {
      setOpening(false);
    }
  }, []);

  useEffect(() => {
    open(remembered<Origin>('edge.origin', { kind: 'macro' }));
    openStorage()
      .then(async (s) => {
        storage.current = s;
        setPlace(s.place);
        const all = await s.list();
        setExperiments(all.sort((a, b) => b.created.localeCompare(a.created)));
        // Experiments from before there was a log get their line now.
        const lines = await s.ledger();
        const known = new Set(lines.map((l) => l.id));
        for (const e of all) {
          if (known.has(e.id)) continue;
          const entry = await engine.entry(e);
          lines.push(entry);
          await s.log(entry);
        }
        setLedger((now) => [...lines, ...now]);
      })
      .catch((e: Error) => setProblem(e.message));
  }, [open]);

  const market = data?.info.market;
  useEffect(() => {
    if (!market) return;
    let current = true;
    engine.past(ledger, market).then(
      (p) => current && setPast(p),
      () => {},
    );
    return () => {
      current = false;
    };
  }, [ledger, market]);

  const log = useCallback(async (entry: Entry) => {
    setLedger((all) => [...all, entry]);
    try {
      await storage.current?.log(entry);
    } catch (error) {
      setProblem((error as Error).message);
    }
  }, []);
  const save = useCallback(
    async (e: Experiment) => {
      setExperiments((all) => [e, ...all.filter((x) => x.id !== e.id)]);
      try {
        // The log comes first. If there is no room for the experiment, the attempt still counts.
        await log(await engine.entry(e));
        await storage.current?.save(e);
      } catch (error) {
        setProblem((error as Error).message);
      }
    },
    [log],
  );
  const remove = useCallback(async (id: string) => {
    try {
      await storage.current?.remove(id);
      setExperiments((all) => all.filter((x) => x.id !== id));
    } catch (error) {
      setProblem((error as Error).message);
    }
  }, []);
  const setDraft = useCallback((source: string) => {
    setText(source);
    remember('edge.draft', source);
  }, []);

  const value = useMemo(
    () => ({
      data,
      opening,
      experiments,
      ledger,
      past,
      log,
      place,
      problem,
      setProblem,
      open,
      save,
      remove,
      draft,
      setDraft,
    }),
    [
      data,
      opening,
      experiments,
      ledger,
      past,
      log,
      place,
      problem,
      open,
      save,
      remove,
      draft,
      setDraft,
    ],
  );
  return <Context value={value}>{children}</Context>;
}

/** The part of the address after the hash, such as "run/1a2b3c". */
const read = () => location.hash.replace(/^#\/?/, '');

export function useRoute(): [string, string] {
  const [route, set] = useState(read);
  useEffect(() => {
    const change = () => {
      set(read());
      window.scrollTo(0, 0);
    };
    window.addEventListener('hashchange', change);
    return () => window.removeEventListener('hashchange', change);
  }, []);
  const [view = '', id = ''] = route.split('/');
  return [view || 'strategy', id];
}
export const go = (route: string) => {
  location.hash = `/${route}`;
};

/** Ask the engine when the inputs change, and drop answers that arrive too late. */
export function useAnswer<T>(
  ask: (() => Promise<T>) | null,
  inputs: (string | number | boolean | undefined)[],
) {
  const [state, set] = useState<{ value: T | null; error: string; busy: boolean }>({
    value: null,
    error: '',
    busy: false,
  });
  // biome-ignore lint/correctness/useExhaustiveDependencies: the caller lists the inputs
  useEffect(() => {
    if (!ask) return;
    let current = true;
    set((s) => ({ ...s, busy: true, error: '' }));
    ask()
      .then((value) => current && set({ value, error: '', busy: false }))
      .catch((e: Error) => current && set({ value: null, error: e.message, busy: false }));
    return () => {
      current = false;
    };
  }, [inputs.join()]);
  return state;
}
