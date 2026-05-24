/** Hosts the Rust engine away from the page, so that a search never freezes the screen. */

import wasm from './engine.wasm?url';

interface Exports {
  memory: WebAssembly.Memory;
  edge_alloc(length: number): number;
  edge_call(request: number, length: number): number;
  edge_free(answer: number): void;
  edge_log(x: number): number;
  edge_exp(x: number): number;
  edge_tanh(x: number): number;
  edge_pow(x: number, y: number): number;
  edge_kernel(...numbers: number[]): void;
}

export interface Call {
  id: number;
  request: object;
}

let engine: Exports;
let failure = '';

/** The functions that the engine asks of its host. */
const host = {
  now: () => performance.now(),
  report(at: number, length: number) {
    failure = new TextDecoder().decode(new Uint8Array(engine.memory.buffer, at, length));
  },
  /** Start a strategy that the engine compiled. It shares the memory of the engine. */
  run(at: number, length: number, block: number): number {
    try {
      const code = new Uint8Array(engine.memory.buffer, at, length).slice();
      const { exports } = new WebAssembly.Instance(new WebAssembly.Module(code), {
        edge: {
          memory: engine.memory,
          log: engine.edge_log,
          exp: engine.edge_exp,
          tanh: engine.edge_tanh,
          pow: engine.edge_pow,
          kernel: engine.edge_kernel,
        },
      });
      (exports.run as (block: number) => void)(block);
      return 1;
    } catch (error) {
      console.error(error);
      return 0;
    }
  },
};

async function start() {
  const response = await fetch(wasm);
  if (!response.ok) throw new Error(`The engine could not be loaded (${response.status}).`);
  const { instance } = await WebAssembly.instantiate(await response.arrayBuffer(), { host });
  engine = instance.exports as unknown as Exports;
}

function call(request: object): { ok?: unknown; error?: string } {
  const text = new TextEncoder().encode(JSON.stringify(request));
  const at = engine.edge_alloc(text.length);
  new Uint8Array(engine.memory.buffer, at, text.length).set(text);
  const answer = engine.edge_call(at, text.length);
  const length = new DataView(engine.memory.buffer).getUint32(answer, true);
  const json = new TextDecoder().decode(new Uint8Array(engine.memory.buffer, answer + 4, length));
  engine.edge_free(answer);
  return JSON.parse(json);
}

const ready = start();
self.onmessage = async ({ data }: MessageEvent<Call>) => {
  try {
    await ready;
    self.postMessage({ id: data.id, ...call(data.request) });
  } catch (error) {
    self.postMessage({ id: data.id, error: failure || (error as Error).message });
  }
};
