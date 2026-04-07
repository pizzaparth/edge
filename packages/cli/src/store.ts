/** Experiments on disk: one folder per run, holding plain files. */
import {
  existsSync,
  mkdirSync,
  readdirSync,
  readFileSync,
  renameSync,
  rmSync,
  writeFileSync,
} from 'node:fs';
import { join } from 'node:path';
import { type Experiment, type Panel, readExperiment, renderReport } from '@edge/engine';

export class RunStore {
  readonly folder: string;
  constructor(folder: string) {
    this.folder = folder;
  }

  private path(id: string): string {
    // The id becomes part of a path, so nothing but the expected form is accepted.
    if (!/^[0-9a-f]{12}$/.test(id)) throw new Error(`"${id}" is not an experiment id.`);
    return join(this.folder, id);
  }

  save(e: Experiment, panel?: Panel): string {
    const folder = this.path(e.id);
    mkdirSync(folder, { recursive: true });
    const write = (name: string, text: string) => {
      // Writing to a temporary name first means a crash cannot leave half a file.
      writeFileSync(join(folder, `${name}.tmp`), text);
      renameSync(join(folder, `${name}.tmp`), join(folder, name));
    };
    write('experiment.json', JSON.stringify(e));
    write('strategy.edge', e.source);
    if (panel) write('report.html', renderReport(e, panel));
    return folder;
  }

  list(): Experiment[] {
    if (!existsSync(this.folder)) return [];
    const out: Experiment[] = [];
    for (const id of readdirSync(this.folder)) {
      const file = join(this.folder, id, 'experiment.json');
      if (!/^[0-9a-f]{12}$/.test(id) || !existsSync(file)) continue;
      try {
        out.push(readExperiment(readFileSync(file, 'utf8')));
      } catch {
        console.error(`Skipped ${file}, because it cannot be read.`);
      }
    }
    return out.sort((a, b) => (a.created < b.created ? 1 : -1));
  }

  /** Find a run by the start of its id. */
  find(prefix: string): Experiment {
    const all = this.list().filter((e) => e.id.startsWith(prefix));
    if (all.length === 1) return all[0]!;
    throw new Error(
      all.length
        ? `More than one run starts with "${prefix}".`
        : `No run starts with "${prefix}". See "edge runs".`,
    );
  }

  remove(id: string) {
    rmSync(this.path(id), { recursive: true, force: true });
  }
}
