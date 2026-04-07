/** Finds the dataset a command asks for. */
import { existsSync, readFileSync } from 'node:fs';
import { basename } from 'node:path';
import {
  type BuildResult,
  type DatasetSpec,
  importCsv,
  loadMacro,
  type PlantedSignal,
  type SimulationOptions,
  simulateEquities,
} from '@edge/engine';

export interface Dataset extends BuildResult {
  spec: DatasetSpec;
}

const MACRO = new URL('../../../data/macro/macro.csv', import.meta.url);

/** "macro", "sim:SEED", "sim:SEED:momentum:0.03", or the path of a CSV file. */
export function openDataset(text = 'macro'): Dataset {
  if (text === 'macro')
    return { ...loadMacro(readFileSync(MACRO, 'utf8')), spec: { kind: 'macro' } };
  if (text === 'sim' || text.startsWith('sim:')) {
    const [, seed = '1', signal = 'none', strength = '0.03'] = text.split(':');
    if (!['none', 'momentum', 'reversal'].includes(signal)) {
      throw new Error('The planted signal must be none, momentum, or reversal.');
    }
    const options: SimulationOptions = { seed: Number(seed) };
    if (!Number.isInteger(options.seed)) throw new Error(`"${seed}" is not a whole number.`);
    if (signal !== 'none') {
      options.signal = signal as PlantedSignal;
      options.strength = Number(strength);
    }
    return { ...simulateEquities(options), spec: { kind: 'simulated', options } };
  }
  if (!existsSync(text)) {
    throw new Error(
      `There is no dataset or file called "${text}". Use macro, sim:1, or a CSV file.`,
    );
  }
  const name = basename(text);
  return { ...importCsv(readFileSync(text, 'utf8'), { name }), spec: { kind: 'import', name } };
}

/** Get the data of an earlier experiment again. Imported files have to be named by the user. */
export function reopen(spec: DatasetSpec, file?: string): Dataset {
  if (spec.kind === 'macro') return openDataset('macro');
  if (spec.kind === 'simulated') return { ...simulateEquities(spec.options), spec };
  if (!file) throw new Error(`This run used the file ${spec.name}. Add --data with its path.`);
  return openDataset(file);
}
