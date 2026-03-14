/** Checks that a signal cannot see the future, whatever produced it. */
import { type Panel, slicePanel } from '../data/panel.ts';

export interface LeakReport {
  clean: boolean;
  /** Share of compared values that changed. */
  changed: number;
  cuts: number;
}

/**
 * Hide everything after a day and compute the signal again. If a value before that day changes,
 * the signal was using data that did not exist yet. This works on any function, so it also
 * covers mistakes that the compiler cannot know about.
 */
export function detectLeak(
  signal: (panel: Panel) => Float64Array,
  panel: Panel,
  options: { cuts?: number; look?: number } = {},
): LeakReport {
  const { cuts = 4, look = 40 } = options;
  const t = panel.days.length;
  const full = signal(panel);
  let compared = 0;
  let changed = 0;
  for (let c = 1; c <= cuts; c++) {
    const cut = Math.floor((t * (c + 1)) / (cuts + 2));
    const short = signal(slicePanel(panel, 0, cut));
    for (let a = 0; a < panel.assets.length; a++) {
      for (let d = Math.max(0, cut - look); d < cut; d++) {
        const x = full[a * t + d]!;
        const y = short[a * cut + d]!;
        compared++;
        if (x !== x && y !== y) continue;
        if (!(Math.abs(x - y) <= 1e-9 * Math.max(1, Math.abs(x)))) changed++;
      }
    }
  }
  return { clean: changed === 0, changed: compared ? changed / compared : 0, cuts };
}
