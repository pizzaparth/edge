/** Small derivative-free optimisers. */

export interface Minimum {
  x: number[];
  value: number;
  iterations: number;
}

/** Nelder-Mead simplex search, restarted once from the first solution. */
export function minimize(
  f: (x: number[]) => number,
  start: number[],
  options: { step?: number | number[]; tolerance?: number; maxIterations?: number } = {},
): Minimum {
  const tolerance = options.tolerance ?? 1e-10;
  const maxIterations = options.maxIterations ?? 400 * start.length;
  const step = options.step ?? 0.1;
  const n = start.length;
  const safe = (x: number[]) => {
    const v = f(x);
    return Number.isNaN(v) ? Number.POSITIVE_INFINITY : v;
  };
  let best = start.slice();
  let iterations = 0;
  for (let round = 0; round < 2; round++) {
    const points = [best];
    for (let i = 0; i < n; i++) {
      const p = best.slice();
      p[i]! += typeof step === 'number' ? step * (Math.abs(p[i]!) || 1) : step[i]!;
      points.push(p);
    }
    let simplex = points.map((x) => ({ x, v: safe(x) }));
    for (let k = 0; k < maxIterations; k++, iterations++) {
      simplex.sort((a, b) => a.v - b.v);
      const low = simplex[0]!;
      const high = simplex[n]!;
      const spread = Math.max(...low.x.map((v, i) => Math.abs(v - high.x[i]!)));
      if (Math.abs(high.v - low.v) <= tolerance * (Math.abs(low.v) + tolerance) && spread < 1e-7) {
        break;
      }
      const centre = low.x.map((_, i) => simplex.slice(0, n).reduce((s, p) => s + p.x[i]!, 0) / n);
      const along = (t: number) => {
        const x = centre.map((c, i) => c + t * (high.x[i]! - c));
        return { x, v: safe(x) };
      };
      const reflected = along(-1);
      if (reflected.v < low.v) {
        const expanded = along(-2);
        simplex[n] = expanded.v < reflected.v ? expanded : reflected;
      } else if (reflected.v < simplex[n - 1]!.v) {
        simplex[n] = reflected;
      } else {
        const contracted = along(reflected.v < high.v ? -0.5 : 0.5);
        if (contracted.v < Math.min(high.v, reflected.v)) {
          simplex[n] = contracted;
        } else {
          simplex = simplex.map((p, i) => {
            if (i === 0) return p;
            const x = p.x.map((v, j) => low.x[j]! + 0.5 * (v - low.x[j]!));
            return { x, v: safe(x) };
          });
        }
      }
    }
    simplex.sort((a, b) => a.v - b.v);
    best = simplex[0]!.x;
  }
  return { x: best, value: safe(best), iterations };
}

/** Golden-section search on an interval. */
export function minimizeScalar(f: (x: number) => number, lo: number, hi: number): number {
  const g = (Math.sqrt(5) - 1) / 2;
  let a = hi - g * (hi - lo);
  let b = lo + g * (hi - lo);
  let fa = f(a);
  let fb = f(b);
  for (let i = 0; i < 200 && hi - lo > 1e-10 * (1 + Math.abs(lo)); i++) {
    if (fa < fb) {
      hi = b;
      b = a;
      fb = fa;
      a = hi - g * (hi - lo);
      fa = f(a);
    } else {
      lo = a;
      a = b;
      fa = fb;
      b = lo + g * (hi - lo);
      fb = f(b);
    }
  }
  return (lo + hi) / 2;
}
