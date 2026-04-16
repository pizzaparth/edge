// The first version of this code, kept to check the Rust core against. Not used by the app.
/**
 * Window and cross-asset kernels, shared by the interpreter and the compiled backend.
 *
 * Arrays hold `assets` runs of `t` days. A window that contains a missing value gives a missing
 * result. Running sums are rebuilt from scratch every 128 days so that rounding cannot build up.
 * Rebuilds happen at fixed positions, so a result never depends on how much data follows it.
 */
import type { CrossOp, WindowOp } from '../../packages/engine/src/lang/ir.ts';

const REBUILD = 128;
/** When a running sum falls this far below its peak, mostly rounding is left. Start again. */
const CANCELLED = 1e-9;
const { NaN: MISSING } = Number;

type Kernel = (
  out: Float64Array,
  x: Float64Array,
  y: Float64Array,
  assets: number,
  t: number,
  n: number,
) => void;

/** Position after the last missing value, so that a full window can be recognised cheaply. */
function eachWindow(
  x: Float64Array,
  y: Float64Array | null,
  base: number,
  t: number,
  n: number,
  out: Float64Array,
  step: (d: number, fresh: boolean) => number,
) {
  let run = 0;
  for (let d = 0; d < t; d++) {
    const i = base + d;
    if (x[i] !== x[i] || (y && y[i] !== y[i])) {
      run = 0;
      out[i] = MISSING;
      continue;
    }
    run++;
    if (run < n) out[i] = MISSING;
    else out[i] = step(d, run === n || d % REBUILD === 0);
  }
}

const mean: Kernel = (out, x, _, assets, t, n) => {
  for (let a = 0; a < assets; a++) {
    const base = a * t;
    let sum = 0;
    eachWindow(x, null, base, t, n, out, (d, fresh) => {
      const i = base + d;
      if (fresh) {
        sum = 0;
        for (let k = i - n + 1; k <= i; k++) sum += x[k]!;
      } else sum += x[i]! - x[i - n]!;
      return sum / n;
    });
  }
};

const total: Kernel = (out, x, y, assets, t, n) => {
  mean(out, x, y, assets, t, n);
  for (let i = 0; i < assets * t; i++) out[i]! *= n;
};

const deviation: Kernel = (out, x, _, assets, t, n) => {
  let m = 0;
  let s = 0;
  let peak = 0;
  const rebuild = (i: number) => {
    m = 0;
    for (let k = i - n + 1; k <= i; k++) m += x[k]!;
    m /= n;
    s = 0;
    for (let k = i - n + 1; k <= i; k++) s += (x[k]! - m) ** 2;
    peak = s;
  };
  for (let a = 0; a < assets; a++) {
    const base = a * t;
    eachWindow(x, null, base, t, n, out, (d, fresh) => {
      const i = base + d;
      if (fresh) rebuild(i);
      else {
        const add = x[i]!;
        const drop = x[i - n]!;
        const next = m + (add - drop) / n;
        s += (add - drop) * (add - next + drop - m);
        m = next;
        if (s > peak) peak = s;
        else if (s < CANCELLED * peak) rebuild(i);
      }
      const v = s / (n - 1);
      return v > 1e-14 * m * m ? Math.sqrt(v) : 0;
    });
  }
};

function extreme(sign: 1 | -1): Kernel {
  return (out, x, _, assets, t, n) => {
    const queue = new Int32Array(t);
    for (let a = 0; a < assets; a++) {
      const base = a * t;
      let head = 0;
      let tail = 0;
      let run = 0;
      for (let d = 0; d < t; d++) {
        const v = x[base + d]!;
        if (v !== v) {
          run = 0;
          head = tail = 0;
          out[base + d] = MISSING;
          continue;
        }
        while (tail > head && sign * x[base + queue[tail - 1]!]! <= sign * v) tail--;
        queue[tail++] = d;
        if (queue[head]! <= d - n) head++;
        out[base + d] = ++run >= n ? x[base + queue[head]!]! : MISSING;
      }
    }
  };
}

/** Keeps the window sorted. `read` turns the sorted window and the newest value into a result. */
function sorted(read: (window: Float64Array, n: number, value: number) => number): Kernel {
  return (out, x, _, assets, t, n) => {
    const w = new Float64Array(n + 1);
    const find = (size: number, v: number) => {
      let lo = 0;
      let hi = size;
      while (lo < hi) {
        const mid = (lo + hi) >> 1;
        if (w[mid]! < v) lo = mid + 1;
        else hi = mid;
      }
      return lo;
    };
    for (let a = 0; a < assets; a++) {
      const base = a * t;
      let size = 0;
      for (let d = 0; d < t; d++) {
        const v = x[base + d]!;
        if (v !== v) {
          size = 0;
          out[base + d] = MISSING;
          continue;
        }
        if (size === n) {
          const gone = find(size, x[base + d - n]!);
          w.copyWithin(gone, gone + 1, size);
          size--;
        }
        const at = find(size, v);
        w.copyWithin(at + 1, at, size);
        w[at] = v;
        size++;
        out[base + d] = size === n ? read(w, n, v) : MISSING;
      }
    }
  };
}

const rank = sorted((w, n, v) => {
  let lo = 0;
  let hi = n;
  while (lo < hi) {
    const mid = (lo + hi) >> 1;
    if (w[mid]! < v) lo = mid + 1;
    else hi = mid;
  }
  let end = lo;
  while (end < n && w[end] === v) end++;
  return n === 1 ? 0.5 : (lo + end - 1) / 2 / (n - 1);
});

const median = sorted((w, n) => (n % 2 ? w[n >> 1]! : (w[n / 2 - 1]! + w[n / 2]!) / 2));

const ema: Kernel = (out, x, _, assets, t, n) => {
  const k = 2 / (n + 1);
  for (let a = 0; a < assets; a++) {
    const base = a * t;
    let run = 0;
    let value = 0;
    for (let d = 0; d < t; d++) {
      const v = x[base + d]!;
      if (v !== v) {
        run = 0;
        out[base + d] = MISSING;
        continue;
      }
      value = run++ ? value + k * (v - value) : v;
      out[base + d] = run >= n ? value : MISSING;
    }
  }
};

const slope: Kernel = (out, x, _, assets, t, n) => {
  const centre = (n - 1) / 2;
  const spread = (n * (n * n - 1)) / 12;
  for (let a = 0; a < assets; a++) {
    const base = a * t;
    let sum = 0;
    let moment = 0;
    eachWindow(x, null, base, t, n, out, (d, fresh) => {
      const i = base + d;
      if (fresh) {
        sum = 0;
        moment = 0;
        for (let k = 0; k < n; k++) {
          const v = x[i - n + 1 + k]!;
          sum += v;
          moment += k * v;
        }
      } else {
        const drop = x[i - n]!;
        moment += drop - sum + (n - 1) * x[i]!;
        sum += x[i]! - drop;
      }
      return (moment - centre * sum) / spread;
    });
  }
};

function comoment(read: (xx: number, yy: number, xy: number) => number): Kernel {
  return (out, x, y, assets, t, n) => {
    let mx = 0;
    let my = 0;
    let xx = 0;
    let yy = 0;
    let xy = 0;
    let peakX = 0;
    let peakY = 0;
    const rebuild = (i: number) => {
      mx = my = xx = yy = xy = 0;
      for (let k = i - n + 1; k <= i; k++) {
        mx += x[k]!;
        my += y[k]!;
      }
      mx /= n;
      my /= n;
      for (let k = i - n + 1; k <= i; k++) {
        const u = x[k]! - mx;
        const v = y[k]! - my;
        xx += u * u;
        yy += v * v;
        xy += u * v;
      }
      peakX = xx;
      peakY = yy;
    };
    const flat = 1e-14 * n;
    for (let a = 0; a < assets; a++) {
      const base = a * t;
      eachWindow(x, y, base, t, n, out, (d, fresh) => {
        const i = base + d;
        if (fresh) rebuild(i);
        else {
          const u = x[i]!;
          const v = y[i]!;
          const u0 = x[i - n]!;
          const v0 = y[i - n]!;
          const nx = mx + (u - u0) / n;
          const ny = my + (v - v0) / n;
          xx += (u - u0) * (u - nx + u0 - mx);
          yy += (v - v0) * (v - ny + v0 - my);
          xy += (u - nx) * (v - my) - (u0 - nx) * (v0 - my);
          mx = nx;
          my = ny;
          if (xx > peakX) peakX = xx;
          if (yy > peakY) peakY = yy;
          if (xx < CANCELLED * peakX || yy < CANCELLED * peakY) rebuild(i);
        }
        if (!(xx > flat * mx * mx) || !(yy > flat * my * my)) return MISSING;
        return read(xx, yy, xy);
      });
    }
  };
}

export const WINDOW: Record<WindowOp, Kernel> = {
  ts_mean: mean,
  ts_sum: total,
  ts_std: deviation,
  ts_min: extreme(-1),
  ts_max: extreme(1),
  ts_rank: rank,
  ts_median: median,
  ts_ema: ema,
  ts_slope: slope,
  ts_corr: comoment((xx, yy, xy) => Math.max(-1, Math.min(1, xy / Math.sqrt(xx * yy)))),
  /** Slope of the first input on the second. */
  ts_beta: comoment((_, yy, xy) => xy / yy),
};

export const CROSS: Record<
  CrossOp,
  (out: Float64Array, x: Float64Array, assets: number, t: number) => void
> = {
  cs_mean(out, x, assets, t) {
    const sum = new Float64Array(t);
    const count = new Int32Array(t);
    for (let a = 0; a < assets; a++) {
      for (let d = 0; d < t; d++) {
        const v = x[a * t + d]!;
        if (v === v) {
          sum[d]! += v;
          count[d]!++;
        }
      }
    }
    for (let d = 0; d < t; d++) sum[d] = count[d] ? sum[d]! / count[d]! : MISSING;
    for (let a = 0; a < assets; a++) out.set(sum, a * t);
  },
  cs_std(out, x, assets, t) {
    const m = new Float64Array(t);
    const s = new Float64Array(t);
    const count = new Int32Array(t);
    for (let a = 0; a < assets; a++) {
      for (let d = 0; d < t; d++) {
        const v = x[a * t + d]!;
        if (v !== v) continue;
        const delta = v - m[d]!;
        m[d]! += delta / ++count[d]!;
        s[d]! += delta * (v - m[d]!);
      }
    }
    for (let d = 0; d < t; d++) s[d] = count[d]! > 1 ? Math.sqrt(s[d]! / (count[d]! - 1)) : MISSING;
    for (let a = 0; a < assets; a++) out.set(s, a * t);
  },
  /** 0 for the lowest asset and 1 for the highest. Ties share their average position. */
  cs_rank(out, x, assets, t) {
    const value = new Float64Array(assets);
    const who = new Int32Array(assets);
    for (let d = 0; d < t; d++) {
      let n = 0;
      for (let a = 0; a < assets; a++) {
        const v = x[a * t + d]!;
        if (v !== v) {
          out[a * t + d] = MISSING;
          continue;
        }
        let k = n++;
        while (k > 0 && value[k - 1]! > v) {
          value[k] = value[k - 1]!;
          who[k] = who[k - 1]!;
          k--;
        }
        value[k] = v;
        who[k] = a;
      }
      for (let i = 0; i < n; ) {
        let j = i;
        while (j + 1 < n && value[j + 1] === value[i]) j++;
        const r = n === 1 ? 0.5 : (i + j) / 2 / (n - 1);
        for (let k = i; k <= j; k++) out[who[k]! * t + d] = r;
        i = j + 1;
      }
    }
  },
};
