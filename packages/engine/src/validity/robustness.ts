/** Does the result hold in other conditions, with other settings, and at other times? */
import { sharpe } from '../backtest/metrics.ts';
import { simulate } from '../backtest/simulate.ts';
import { buildTargets, dailyReturns } from '../backtest/targets.ts';
import { fromDay, type Panel } from '../data/panel.ts';
import type { Expr, PortfolioSpec, StrategyAst } from '../lang/ast.ts';
import { ResultCache } from '../lang/interpret.ts';
import { compileAst, evaluate } from '../lang/program.ts';
import { Random } from '../math/random.ts';
import { quantile } from '../math/stats.ts';

export interface Slice {
  name: string;
  days: number;
  sharpe: number;
  /** Share of the total profit earned here. */
  profit: number;
}

/** Yearly volatility of an equal-weighted market over the last quarter. */
export function marketVolatility(panel: Panel): { market: Float64Array; volatility: Float64Array } {
  const t = panel.days.length;
  const n = panel.assets.length;
  const r = dailyReturns(panel);
  const market = new Float64Array(t);
  for (let a = 0; a < n; a++) for (let d = 0; d < t; d++) market[d]! += r[a * t + d]! / n;
  const volatility = new Float64Array(t).fill(Number.NaN);
  let s = 0;
  for (let d = 0; d < t; d++) {
    s += market[d]! ** 2;
    if (d >= 63) s -= market[d - 63]! ** 2;
    // The value for a day uses only the days before it.
    if (d >= 62 && d + 1 < t) volatility[d + 1] = Math.sqrt((Math.max(0, s) / 63) * 252);
  }
  return { market, volatility };
}

export interface Regimes {
  conditions: Slice[];
  periods: Slice[];
}

export function regimes(returns: Float64Array, panel: Panel, from: number, to: number): Regimes {
  const { volatility } = marketVolatility(panel);
  const range = Array.from({ length: to - from }, (_, i) => from + i);
  const total = range.reduce((s, d) => s + returns[d]!, 0);
  const slice = (name: string, days: number[]): Slice => {
    const r = Float64Array.from(days, (d) => returns[d]!);
    return {
      name,
      days: days.length,
      sharpe: r.length > 20 ? sharpe(r) : 0,
      profit: total !== 0 ? r.reduce((s, v) => s + v, 0) / Math.abs(total) : 0,
    };
  };
  const seen = range.map((d) => volatility[d]!).filter((v) => v === v);
  const low = quantile(seen, 1 / 3);
  const high = quantile(seen, 2 / 3);
  const quarter = (range.length + 1) / 4;
  return {
    conditions: [
      slice(
        'Calm markets',
        range.filter((d) => volatility[d]! <= low),
      ),
      slice(
        'Normal markets',
        range.filter((d) => volatility[d]! > low && volatility[d]! <= high),
      ),
      slice(
        'Turbulent markets',
        range.filter((d) => volatility[d]! > high),
      ),
    ],
    periods: [0, 1, 2, 3].map((q) => {
      const days = range.slice(Math.floor(q * quarter), Math.floor((q + 1) * quarter));
      const year = (d: number | undefined) => fromDay(panel.days[d ?? from]!).slice(0, 4);
      return slice(`${year(days[0])} to ${year(days.at(-1))}`, days);
    }),
  };
}

export interface Neighbour {
  /** What was changed, such as "20 to 24". */
  change: string;
  sharpe: number;
}

/** Copies of a strategy with one number moved up or down by about a fifth. */
export function neighbours(ast: StrategyAst): { change: string; ast: StrategyAst }[] {
  const out: { change: string; ast: StrategyAst }[] = [];
  const roots = [...ast.lets.map((l) => l.value), ast.signal];
  let total = 0;
  const count = (e: Expr) => {
    if (e.kind === 'number') total++;
    for (const c of children(e)) count(c);
  };
  roots.forEach(count);
  for (let target = 0; target < total; target++) {
    for (const factor of [0.8, 1.2]) {
      let position = 0;
      let change = '';
      const walk = (e: Expr): Expr => {
        if (e.kind === 'number') {
          if (position++ !== target) return e;
          // Zero and one are usually structure, as in "x / lag(x, 5) - 1", and not settings.
          if (e.value === 0 || Math.abs(e.value) === 1) return e;
          const whole = Number.isInteger(e.value) && Math.abs(e.value) >= 2;
          const moved = whole
            ? Math.max(
                2,
                Math.round(e.value * factor) + (Math.abs(e.value) < 3 && factor > 1 ? 1 : 0),
              )
            : e.value * factor;
          if (moved === e.value) return e;
          change = `${Number(e.value.toPrecision(4))} to ${Number(moved.toPrecision(4))}`;
          return { ...e, value: moved };
        }
        if (e.kind === 'unary') return { ...e, arg: walk(e.arg) };
        if (e.kind === 'binary') return { ...e, left: walk(e.left), right: walk(e.right) };
        if (e.kind === 'call') return { ...e, args: e.args.map(walk) };
        return e;
      };
      const lets = ast.lets.map((l) => ({ ...l, value: walk(l.value) }));
      const signal = walk(ast.signal);
      if (change) out.push({ change, ast: { ...ast, lets, signal } });
    }
  }
  return out;
}

function children(e: Expr): Expr[] {
  if (e.kind === 'unary') return [e.arg];
  if (e.kind === 'binary') return [e.left, e.right];
  return e.kind === 'call' ? e.args : [];
}

export function sensitivity(ast: StrategyAst, panel: Panel, to: number): Neighbour[] {
  const cache = new ResultCache(32);
  try {
    return neighbours(ast).flatMap(({ change, ast: next }) => {
      const program = compileAst(next, panel.units);
      if (!program) return [];
      const signal = evaluate(program, panel, { backend: 'interpreter', cache });
      const s = simulate(buildTargets(signal, panel, next.portfolio), panel, next.portfolio);
      return [{ change, sharpe: s.start < to ? sharpe(s.returns.subarray(s.start, to)) : 0 }];
    });
  } finally {
    cache.dispose();
  }
}

/**
 * Move the whole signal to the wrong dates and trade it again. A signal with real timing should
 * do much worse. One that earns the same is only collecting the return of its average position.
 */
export function wrongDates(
  signal: Float64Array,
  panel: Panel,
  spec: PortfolioSpec,
  observed: number,
  options: { runs?: number; seed?: number; from: number; to: number },
): { p: number; typical: number; results: number[] } {
  const { runs = 60, seed = 1, from, to } = options;
  const rng = new Random(seed);
  const t = panel.days.length;
  const length = to - from;
  const free = { ...spec, cost: 0, impact: 0, borrow: 0 };
  const moved = new Float64Array(signal.length);
  const returns = dailyReturns(panel);
  const results: number[] = [];
  for (let r = 0; r < runs; r++) {
    const shift = Math.floor(length * (0.05 + 0.9 * rng.uniform()));
    moved.fill(Number.NaN);
    for (let a = 0; a < panel.assets.length; a++) {
      for (let d = 0; d < length; d++) {
        moved[a * t + from + d] = signal[a * t + from + ((d + shift) % length)]!;
      }
    }
    const s = simulate(buildTargets(moved, panel, free, returns), panel, free);
    results.push(sharpe(s.returns.subarray(Math.min(s.start, to - 2), to)));
  }
  return {
    p: (results.filter((s) => s >= observed).length + 1) / (runs + 1),
    typical: quantile(results, 0.5),
    results,
  };
}
