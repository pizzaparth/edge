import { createHash } from 'node:crypto';
import { readdirSync, readFileSync } from 'node:fs';

/** Fingerprint of the Rust sources. A test uses it to notice a core that was not rebuilt. */
export function hashSources(): string {
  const folder = new URL('../crates/edge-core/src/', import.meta.url);
  const hash = createHash('sha256');
  for (const name of readdirSync(folder).sort())
    hash.update(name).update(readFileSync(new URL(name, folder)));
  return hash.digest('hex').slice(0, 16);
}
