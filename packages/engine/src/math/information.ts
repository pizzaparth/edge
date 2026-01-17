/** Information theory. Results are in nats. */
import { Random } from './random.ts';
import { digamma } from './special.ts';
import { ranks } from './stats.ts';

/** Entropy of a set of counts, with the Miller-Madow correction for small samples. */
export function entropy(counts: ArrayLike<number>, corrected = true): number {
  let n = 0;
  let used = 0;
  for (let i = 0; i < counts.length; i++) {
    n += counts[i]!;
    if (counts[i]! > 0) used++;
  }
  let h = 0;
  for (let i = 0; i < counts.length; i++) {
    if (counts[i]! > 0) h -= (counts[i]! / n) * Math.log(counts[i]! / n);
  }
  return corrected ? h + (used - 1) / (2 * n) : h;
}

/** Bin values so that each bin holds about the same number of points. */
export function quantileBins(x: ArrayLike<number>, bins: number): Int32Array {
  const r = ranks(x);
  let n = 0;
  for (const v of r) if (v === v) n++;
  return Int32Array.from(r, (v) =>
    v === v ? Math.min(bins - 1, Math.floor(((v - 0.5) / n) * bins)) : -1,
  );
}

/** Mutual information between two series from equal-frequency bins. */
export function mutualInformation(x: ArrayLike<number>, y: ArrayLike<number>, bins = 8): number {
  return binnedInformation(quantileBins(x, bins), quantileBins(y, bins), bins);
}

function binnedInformation(a: Int32Array, b: Int32Array, bins: number): number {
  const joint = new Float64Array(bins * bins);
  const pa = new Float64Array(bins);
  const pb = new Float64Array(bins);
  for (let i = 0; i < a.length; i++) {
    if (a[i]! < 0 || b[i]! < 0) continue;
    joint[a[i]! * bins + b[i]!]!++;
    pa[a[i]!]!++;
    pb[b[i]!]!++;
  }
  return Math.max(0, entropy(pa) + entropy(pb) - entropy(joint));
}

/** Nearest-neighbour mutual information (Kraskov, algorithm 1). Slower, with little bias. */
export function kraskovInformation(x: ArrayLike<number>, y: ArrayLike<number>, k = 3): number {
  const n = x.length;
  let sum = 0;
  const near = new Float64Array(k);
  for (let i = 0; i < n; i++) {
    near.fill(Number.POSITIVE_INFINITY);
    for (let j = 0; j < n; j++) {
      if (j === i) continue;
      const d = Math.max(Math.abs(x[i]! - x[j]!), Math.abs(y[i]! - y[j]!));
      if (d >= near[k - 1]!) continue;
      let p = k - 1;
      while (p > 0 && near[p - 1]! > d) {
        near[p] = near[p - 1]!;
        p--;
      }
      near[p] = d;
    }
    let nx = 0;
    let ny = 0;
    for (let j = 0; j < n; j++) {
      if (j === i) continue;
      if (Math.abs(x[i]! - x[j]!) < near[k - 1]!) nx++;
      if (Math.abs(y[i]! - y[j]!) < near[k - 1]!) ny++;
    }
    sum += digamma(nx + 1) + digamma(ny + 1);
  }
  return digamma(k) + digamma(n) - sum / n;
}

/** Compare a dependence measure with what shuffled data gives. */
export function informationTest(
  x: ArrayLike<number>,
  y: ArrayLike<number>,
  options: { bins?: number; shuffles?: number; seed?: number } = {},
): { information: number; p: number; excess: number } {
  const { bins = 8, shuffles = 200, seed = 1 } = options;
  const keep: number[] = [];
  for (let i = 0; i < x.length; i++) if (x[i] === x[i] && y[i] === y[i]) keep.push(i);
  const a = quantileBins(
    keep.map((i) => x[i]!),
    bins,
  );
  const b = quantileBins(
    keep.map((i) => y[i]!),
    bins,
  );
  const information = binnedInformation(a, b, bins);
  const rng = new Random(seed);
  let above = 0;
  let sum = 0;
  const n = a.length;
  const shifted = new Int32Array(n);
  for (let s = 0; s < shuffles; s++) {
    // Rotating keeps the autocorrelation of each series, which a plain shuffle would destroy.
    const shift = 1 + rng.int(Math.max(1, n - 1));
    for (let i = 0; i < n; i++) shifted[i] = b[(i + shift) % n]!;
    const v = binnedInformation(a, shifted, bins);
    sum += v;
    if (v >= information) above++;
  }
  return { information, p: (above + 1) / (shuffles + 1), excess: information - sum / shuffles };
}

/** Transfer entropy: how much the past of x says about the next y beyond the past of y. */
export function transferEntropy(x: ArrayLike<number>, y: ArrayLike<number>, bins = 3): number {
  const a = quantileBins(x, bins);
  const b = quantileBins(y, bins);
  const cube = new Float64Array(bins ** 3);
  const nextPast = new Float64Array(bins * bins);
  const pastBoth = new Float64Array(bins * bins);
  const past = new Float64Array(bins);
  for (let t = 1; t < a.length; t++) {
    const next = b[t]!;
    const own = b[t - 1]!;
    const other = a[t - 1]!;
    if (next < 0 || own < 0 || other < 0) continue;
    cube[(next * bins + own) * bins + other]!++;
    nextPast[next * bins + own]!++;
    pastBoth[own * bins + other]!++;
    past[own]!++;
  }
  return Math.max(0, entropy(nextPast) + entropy(pastBoth) - entropy(cube) - entropy(past));
}
