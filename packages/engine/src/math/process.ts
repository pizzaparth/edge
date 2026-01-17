/** Stochastic processes: simulation and estimation. Time is measured in years. */
import type { Random } from './random.ts';
import { ols } from './regression.ts';
import { mean, moments, variance } from './stats.ts';

export function geometricBrownian(
  rng: Random,
  n: number,
  o: { start?: number; drift: number; volatility: number; dt?: number },
): Float64Array {
  const dt = o.dt ?? 1 / 252;
  const out = new Float64Array(n);
  let x = Math.log(o.start ?? 100);
  for (let i = 0; i < n; i++) {
    out[i] = Math.exp(x);
    x += (o.drift - o.volatility ** 2 / 2) * dt + o.volatility * Math.sqrt(dt) * rng.normal();
  }
  return out;
}

/** Ornstein-Uhlenbeck process, stepped with its exact transition. */
export function ornsteinUhlenbeck(
  rng: Random,
  n: number,
  o: { start?: number; speed: number; level: number; volatility: number; dt?: number },
): Float64Array {
  const dt = o.dt ?? 1 / 252;
  const a = Math.exp(-o.speed * dt);
  const sd = o.volatility * Math.sqrt((1 - a * a) / (2 * o.speed));
  const out = new Float64Array(n);
  let x = o.start ?? o.level;
  for (let i = 0; i < n; i++) {
    out[i] = x;
    x = o.level + a * (x - o.level) + sd * rng.normal();
  }
  return out;
}

/** Merton jump diffusion. */
export function jumpDiffusion(
  rng: Random,
  n: number,
  o: {
    start?: number;
    drift: number;
    volatility: number;
    jumpsPerYear: number;
    jumpMean: number;
    jumpStd: number;
    dt?: number;
  },
): Float64Array {
  const dt = o.dt ?? 1 / 252;
  const compensation = o.jumpsPerYear * (Math.exp(o.jumpMean + o.jumpStd ** 2 / 2) - 1);
  const out = new Float64Array(n);
  let x = Math.log(o.start ?? 100);
  for (let i = 0; i < n; i++) {
    out[i] = Math.exp(x);
    const jumps = rng.poisson(o.jumpsPerYear * dt);
    x += (o.drift - o.volatility ** 2 / 2 - compensation) * dt;
    x += o.volatility * Math.sqrt(dt) * rng.normal();
    if (jumps) x += jumps * o.jumpMean + Math.sqrt(jumps) * o.jumpStd * rng.normal();
  }
  return out;
}

export interface OuFit {
  speed: number;
  level: number;
  volatility: number;
  /** Days for a gap to close by half. Infinite when the series does not revert. */
  halfLife: number;
}

/** Fit an Ornstein-Uhlenbeck process through its AR(1) form. */
export function fitOrnsteinUhlenbeck(x: ArrayLike<number>, dt = 1 / 252): OuFit {
  const y = Float64Array.from(x).subarray(1);
  const lagged = Float64Array.from(x).subarray(0, x.length - 1);
  const fit = ols(y, [lagged]);
  const a = fit.beta[1]!;
  if (a >= 1 || a <= 0) {
    return {
      speed: a >= 1 ? 0 : Number.POSITIVE_INFINITY,
      level: mean(x),
      volatility: Math.sqrt(fit.sigma2 / dt),
      halfLife: a >= 1 ? Number.POSITIVE_INFINITY : 0,
    };
  }
  const speed = -Math.log(a) / dt;
  return {
    speed,
    level: fit.beta[0]! / (1 - a),
    volatility: Math.sqrt((fit.sigma2 * 2 * speed) / (1 - a * a)),
    halfLife: Math.log(2) / (speed * dt),
  };
}

/** Annual drift and volatility from daily returns, with the evidence for jumps. */
export function fitDiffusion(returns: ArrayLike<number>, dt = 1 / 252) {
  const m = moments(returns);
  let bipower = 0;
  for (let i = 1; i < returns.length; i++) {
    bipower += Math.abs(returns[i]!) * Math.abs(returns[i - 1]!);
  }
  bipower *= Math.PI / 2 / (returns.length - 1);
  return {
    drift: m.mean / dt,
    volatility: m.std / Math.sqrt(dt),
    kurtosis: m.kurtosis,
    /** Share of variance that comes from jumps, by bipower variation. */
    jumpShare: Math.max(0, 1 - bipower / variance(returns)),
  };
}
