import { mkdirSync, readFileSync, writeFileSync } from 'node:fs';
import { loadMacro } from '@edge/engine';

const folder = new URL('./results/', import.meta.url);

export function write(name: string, value: unknown, indent = 2) {
  mkdirSync(folder, { recursive: true });
  writeFileSync(new URL(name, folder), `${JSON.stringify(value, null, indent)}\n`);
}

export const macro = () =>
  loadMacro(readFileSync(new URL('../data/macro/macro.csv', import.meta.url), 'utf8')).panel;
