/**
 * Loads the Rust core and manages its memory.
 *
 * The core is started on first use. Datasets are copied into its memory once and stay there
 * until newer ones need the space. Everything else is copied in and out for each call.
 */
import { BINARY } from './binary.ts';

export interface CoreExports {
  memory: WebAssembly.Memory;
  edge_alloc(bytes: number): number;
  edge_free(at: number, bytes: number): void;
  edge_log(x: number): number;
  edge_exp(x: number): number;
  edge_tanh(x: number): number;
  edge_pow(x: number, y: number): number;
  edge_kernel(
    kind: number,
    out: number,
    x: number,
    y: number,
    assets: number,
    days: number,
    n: number,
  ): void;
  edge_point(
    op: number,
    out: number,
    size: number,
    a: number,
    a0: number,
    b: number,
    b0: number,
    c: number,
    c0: number,
  ): void;
  edge_lag(out: number, x: number, assets: number, days: number, n: number): void;
  edge_returns(out: number, close: number, assets: number, days: number): void;
  edge_targets(...pointers: number[]): number;
  edge_simulate(...pointers: number[]): number;
  edge_backtest(...pointers: number[]): number;
  edge_report_count(report: number, part: number): number;
  edge_report_take(report: number, out: number, length: number): void;
  edge_monte_carlo(...numbers: number[]): void;
  edge_split_count(blocks: number): number;
  edge_cross_validate(...numbers: number[]): void;
  edge_superior_ability(...numbers: number[]): void;
  edge_average_correlation(trials: number, count: number, length: number, step: number): number;
}

type Numbers = Float64Array | Float32Array | Int32Array | Uint8Array;

/** Datasets kept in the memory of the core, in bytes. */
const PINNED_LIMIT = 96 * 1024 * 1024;

function decode(text: string): Uint8Array<ArrayBuffer> {
  const binary = atob(text);
  const out = new Uint8Array(binary.length);
  for (let i = 0; i < out.length; i++) out[i] = binary.charCodeAt(i);
  return out;
}

export class Core {
  readonly exports: CoreExports;
  private readonly pinned = new Map<Numbers, number>();
  private pinnedBytes = 0;

  constructor() {
    const module = new WebAssembly.Module(decode(BINARY));
    this.exports = new WebAssembly.Instance(module).exports as unknown as CoreExports;
  }

  alloc(bytes: number): number {
    const at = this.exports.edge_alloc(bytes);
    if (!at) throw new Error('Out of memory. Try a smaller dataset or search.');
    return at;
  }

  free(at: number, bytes: number) {
    this.exports.edge_free(at, bytes);
  }

  /** A window onto the memory. Growing the memory ends its life, so read it straight away. */
  view(at: number, length: number): Float64Array {
    return new Float64Array(this.exports.memory.buffer, at, length);
  }

  write(at: number, data: Numbers) {
    const bytes = new Uint8Array(data.buffer, data.byteOffset, data.byteLength);
    new Uint8Array(this.exports.memory.buffer, at, bytes.length).set(bytes);
  }

  /**
   * Address of an array that does not change, such as a column of prices. It is copied only the
   * first time. Addresses stay valid until the next call to `tidy`.
   */
  pin(data: Numbers): number {
    const known = this.pinned.get(data);
    if (known !== undefined) {
      this.pinned.delete(data);
      this.pinned.set(data, known);
      return known;
    }
    const at = this.alloc(data.byteLength);
    this.write(at, data);
    this.pinned.set(data, at);
    this.pinnedBytes += data.byteLength;
    return at;
  }

  /** Let go of the datasets that were used least recently, if there are too many. */
  tidy() {
    for (const [data, at] of this.pinned) {
      if (this.pinnedBytes <= PINNED_LIMIT) break;
      this.free(at, data.byteLength);
      this.pinned.delete(data);
      this.pinnedBytes -= data.byteLength;
    }
  }

  /** Run `work` with temporary memory that is released afterwards. */
  scope<T>(work: (scope: Scope) => T): T {
    this.tidy();
    const scope = new Scope(this);
    try {
      return work(scope);
    } finally {
      scope.release();
    }
  }
}

export class Scope {
  private readonly blocks: [number, number][] = [];
  private readonly core: Core;
  constructor(core: Core) {
    this.core = core;
  }

  /** Memory for `length` numbers of eight bytes. */
  space(length: number): number {
    const at = this.core.alloc(length * 8);
    this.blocks.push([at, length * 8]);
    return at;
  }

  copy(data: Numbers): number {
    const at = this.core.alloc(data.byteLength);
    this.blocks.push([at, data.byteLength]);
    this.core.write(at, data);
    return at;
  }

  release() {
    for (const [at, bytes] of this.blocks) this.core.free(at, bytes);
  }
}

let shared: Core | undefined;
export const core = (): Core => (shared ??= new Core());
