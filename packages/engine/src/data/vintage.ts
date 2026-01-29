/** Point-in-time storage: remembers when each value became known, including revisions. */

export interface Vintage {
  /** The day the value describes. */
  effective: number;
  /** The day it could first be read. */
  known: number;
  value: number;
}

export class PointInTime {
  private rows: Vintage[] = [];
  private sorted = true;

  add(row: Vintage) {
    if (row.known < row.effective) throw new Error('a value cannot be known before its date');
    this.rows.push(row);
    this.sorted = false;
  }

  private order() {
    if (!this.sorted) {
      this.rows.sort((a, b) => a.known - b.known || a.effective - b.effective);
      this.sorted = true;
    }
    return this.rows;
  }

  /** The most recent value that could be read on `day`. */
  latest(day: number): number | undefined {
    let best: Vintage | undefined;
    for (const r of this.order()) {
      if (r.known > day) break;
      if (!best || r.effective >= best.effective) best = r;
    }
    return best?.value;
  }

  /** The history as it looked on `day`, with only the revisions published by then. */
  asOf(day: number): Map<number, number> {
    const out = new Map<number, number>();
    for (const r of this.order()) {
      if (r.known > day) break;
      out.set(r.effective, r.value);
    }
    return out;
  }
}
