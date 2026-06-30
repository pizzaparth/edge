/**
 * Where experiments are kept. The lab that runs from `edge lab` saves them to disk through its
 * local server. Everywhere else they stay in the browser.
 */
import type { Entry, Experiment } from '../engine/types.ts';

export interface Storage {
  /** Shown to the person, so that they know where their work is. */
  place: string;
  list(): Promise<Experiment[]>;
  save(e: Experiment): Promise<void>;
  remove(id: string): Promise<void>;
  /** Everything that was tried. Lines are only ever added. */
  ledger(): Promise<Entry[]>;
  log(entry: Entry): Promise<void>;
}

const HEADERS = { 'x-edge': '1' };

async function check(response: Response) {
  if (response.ok) return response;
  const body = await response.json().catch(() => ({}));
  throw new Error(body.error ?? 'The local lab did not answer.');
}

function disk(folder: string): Storage {
  const at = (id: string) => `/api/experiments/${id}`;
  return {
    place: `the folder ${folder} on this computer`,
    list: async () => (await check(await fetch('/api/experiments'))).json(),
    save: async (e) => {
      await check(
        await fetch(at(e.id), { method: 'PUT', headers: HEADERS, body: JSON.stringify(e) }),
      );
    },
    remove: async (id) => {
      await check(await fetch(at(id), { method: 'DELETE', headers: HEADERS }));
    },
    ledger: async () => (await check(await fetch('/api/ledger'))).json(),
    log: async (entry) => {
      await check(
        await fetch('/api/ledger', {
          method: 'POST',
          headers: HEADERS,
          body: JSON.stringify(entry),
        }),
      );
    },
  };
}

const STORE = 'experiments';
const LEDGER = 'ledger';

function browser(): Storage {
  const open = new Promise<IDBDatabase>((resolve, reject) => {
    const request = indexedDB.open('edge', 2);
    request.onupgradeneeded = ({ oldVersion }) => {
      if (oldVersion < 1) request.result.createObjectStore(STORE, { keyPath: 'id' });
      if (oldVersion < 2) request.result.createObjectStore(LEDGER, { autoIncrement: true });
    };
    request.onblocked = () => reject(new Error('Close the other tabs of the lab, then reload.'));
    request.onsuccess = () => {
      // A newer version of the lab in another tab may need to change the store.
      request.result.onversionchange = () => request.result.close();
      resolve(request.result);
    };
    request.onerror = () => reject(new Error('This browser does not allow the lab to store data.'));
  });
  // The caller reports the failure when it first uses the store.
  open.catch(() => {});
  const run = async <T>(
    mode: IDBTransactionMode,
    work: (s: IDBObjectStore) => IDBRequest<T>,
    name = STORE,
  ) => {
    const db = await open;
    return new Promise<T>((resolve, reject) => {
      const change = db.transaction(name, mode);
      const request = work(change.objectStore(name));
      change.oncomplete = () => resolve(request.result);
      change.onabort = () =>
        reject(new Error('There is no room left to save this. Remove some experiments first.'));
    });
  };
  return {
    place: 'this browser',
    list: () => run<Experiment[]>('readonly', (s) => s.getAll()),
    save: async (e) => {
      await run('readwrite', (s) => s.put(e));
    },
    remove: async (id) => {
      await run('readwrite', (s) => s.delete(id));
    },
    ledger: () => run<Entry[]>('readonly', (s) => s.getAll(), LEDGER),
    log: async (entry) => {
      await run('readwrite', (s) => s.add(entry), LEDGER);
    },
  };
}

/** Use the disk when the local server is there, and the browser otherwise. */
export async function openStorage(): Promise<Storage> {
  if (['localhost', '127.0.0.1'].includes(location.hostname)) {
    try {
      const health = await (await fetch('/api/health')).json();
      if (health.edge) return disk(health.folder);
    } catch {
      // Another server, such as the one for development, answers with a page.
    }
  }
  return browser();
}
