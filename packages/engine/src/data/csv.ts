/** CSV import. Accepts one row per asset and day, or one column of closing prices per asset. */
import { type AssetInput, type BuildOptions, type BuildResult, buildPanel } from './build.ts';
import { ASSET_CLASSES, type AssetClass, toDay } from './panel.ts';
import { PointInTime } from './vintage.ts';

export class ImportError extends Error {}

/** Split CSV text into rows, with support for quoted cells. */
export function parseCsv(text: string): string[][] {
  if (text.charCodeAt(0) === 0xfeff) text = text.slice(1);
  if (!text.includes('"')) {
    return text
      .split(/\r?\n/)
      .filter((l) => l.trim())
      .map((l) => l.split(',').map((c) => c.trim()));
  }
  const rows: string[][] = [];
  let row: string[] = [];
  let cell = '';
  let quoted = false;
  const endRow = () => {
    row.push(cell.trim());
    if (row.some(Boolean)) rows.push(row);
    row = [];
    cell = '';
  };
  for (let i = 0; i < text.length; i++) {
    const c = text[i]!;
    if (quoted) {
      if (c === '"' && text[i + 1] === '"') {
        cell += '"';
        i++;
      } else if (c === '"') quoted = false;
      else cell += c;
    } else if (c === '"') quoted = true;
    else if (c === ',') {
      row.push(cell.trim());
      cell = '';
    } else if (c === '\n') endRow();
    else if (c !== '\r') cell += c;
  }
  endRow();
  return rows;
}

/** A timestamp counts as the trading day written in it, in its own time zone. */
function parseDay(text: string, line: number): number {
  const compact = /^(\d{4})(\d{2})(\d{2})$/.exec(text);
  const iso = compact ? `${compact[1]}-${compact[2]}-${compact[3]}` : text.slice(0, 10);
  if (
    /^\d{4}-\d{2}-\d{2}$/.test(iso) &&
    (compact || text.length === 10 || /[T ]/.test(text[10]!))
  ) {
    try {
      return toDay(iso);
    } catch {
      // Reported below with the line number.
    }
  }
  throw new ImportError(`Line ${line}: "${text}" is not a date. Use the form 2024-01-31.`);
}

function parseNumber(text: string | undefined, line: number, column: string): number {
  if (text === undefined || text === '' || /^(na|n\/a|nan|null|-)$/i.test(text)) return Number.NaN;
  const value = Number(text);
  if (Number.isNaN(value)) {
    throw new ImportError(`Line ${line}: ${column} is "${text}", which is not a number.`);
  }
  return value;
}

const ALIASES: Record<string, string> = {
  ticker: 'symbol',
  asset: 'symbol',
  datetime: 'date',
  timestamp: 'date',
  time: 'date',
  price: 'close',
  vol: 'volume',
  published: 'known',
};
const RESERVED = new Set(['date', 'symbol', 'class', 'name', 'split', 'dividend', 'known']);

export function importCsv(
  text: string,
  options: Partial<BuildOptions> & { name: string },
): BuildResult {
  const rows = parseCsv(text);
  if (rows.length < 3) throw new ImportError('The file needs a header and at least two rows.');
  const header = rows[0]!.map((h) => {
    const key = h.toLowerCase();
    return ALIASES[key] ?? key;
  });
  const dateAt = header.indexOf('date');
  if (dateAt < 0) {
    throw new ImportError(`No date column. The columns are: ${rows[0]!.join(', ')}.`);
  }
  const settings: BuildOptions = { id: `import-${options.name}`, source: 'import', ...options };
  const long = header.includes('close');
  const inputs = long ? readLong(rows, header, dateAt, settings) : readWide(rows, dateAt);
  return buildPanel(inputs, settings);
}

function readWide(rows: string[][], dateAt: number): AssetInput[] {
  const symbols = rows[0]!;
  const inputs: AssetInput[] = [];
  const days = rows.slice(1).map((r, i) => parseDay(r[dateAt]!, i + 2));
  noRepeats(days, (d) => String(d), 'date');
  symbols.forEach((symbol, c) => {
    if (c === dateAt || !symbol) return;
    const observations = rows.slice(1).flatMap((r, i) => {
      const close = parseNumber(r[c], i + 2, symbol);
      return Number.isNaN(close) ? [] : [{ day: days[i]!, values: { close } }];
    });
    if (observations.length) inputs.push({ symbol, observations });
  });
  return inputs;
}

function noRepeats<T>(items: T[], key: (item: T) => string, what: string) {
  const seen = new Set<string>();
  items.forEach((item, i) => {
    const k = key(item);
    if (seen.has(k)) throw new ImportError(`Line ${i + 2}: this ${what} appears twice.`);
    seen.add(k);
  });
}

function readLong(
  rows: string[][],
  header: string[],
  dateAt: number,
  settings: BuildOptions,
): AssetInput[] {
  const at = (name: string) => header.indexOf(name);
  const symbolAt = at('symbol');
  const extra = header.filter((h) => h && !RESERVED.has(h));
  for (const h of extra) {
    if (!/^[a-z_][a-z0-9_]*$/.test(h)) {
      throw new ImportError(`Column "${h}" needs a simple name, such as "book_value".`);
    }
  }
  const knownAt = at('known');
  const market = new Set(['open', 'high', 'low', 'close', 'volume']);
  const late = knownAt < 0 ? [] : extra.filter((h) => !market.has(h));
  const inputs = new Map<string, AssetInput>();
  const store = new Map<string, PointInTime>();
  const body = rows.slice(1);
  const seen = new Set<string>();
  body.forEach((r, i) => {
    const line = i + 2;
    const symbol = symbolAt < 0 ? settings.name : r[symbolAt]!;
    if (!symbol) throw new ImportError(`Line ${line}: the symbol is empty.`);
    const day = parseDay(r[dateAt]!, line);
    const known = knownAt < 0 || !r[knownAt] ? day : parseDay(r[knownAt]!, line);
    const key = `${symbol} ${day} ${knownAt < 0 ? '' : known}`;
    if (seen.has(key)) throw new ImportError(`Line ${line}: ${symbol} has this date twice.`);
    seen.add(key);
    if (known < day)
      throw new ImportError(`Line ${line}: a value cannot be known before its date.`);
    let input = inputs.get(symbol);
    if (!input) {
      const cls = (r[at('class')] ?? 'other').toLowerCase() as AssetClass;
      if (at('class') >= 0 && !ASSET_CLASSES.includes(cls)) {
        throw new ImportError(`Line ${line}: class must be one of ${ASSET_CLASSES.join(', ')}.`);
      }
      input = {
        symbol,
        name: r[at('name')] || symbol,
        class: at('class') >= 0 ? cls : 'other',
        observations: [],
        actions: [],
      };
      inputs.set(symbol, input);
    }
    const values: Record<string, number> = {};
    for (const h of extra) {
      const v = parseNumber(r[at(h)], line, h);
      if (Number.isNaN(v)) continue;
      if (late.includes(h)) {
        const id = `${symbol}|${h}`;
        if (!store.has(id)) store.set(id, new PointInTime());
        store.get(id)!.add({ effective: day, known, value: v });
      } else values[h] = v;
    }
    if (Object.keys(values).length) input.observations.push({ day, values });
    for (const kind of ['split', 'dividend'] as const) {
      const v = parseNumber(r[at(kind)], line, kind);
      if (v > 0) input.actions!.push({ day, kind, value: v });
    }
  });
  // Late-published values enter the panel on the day they became known, not the day they describe.
  for (const [id, pit] of store) {
    const [symbol, field] = id.split('|') as [string, string];
    for (const o of inputs.get(symbol)!.observations) {
      const v = pit.latest(o.day);
      if (v !== undefined) o.values[field] = v;
    }
  }
  return [...inputs.values()].filter((i) => i.observations.length);
}
