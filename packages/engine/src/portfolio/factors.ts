/** Simple, well-known factors, and how much of a strategy they explain. */
import { simulate } from '../backtest/simulate.ts';
import { buildTargets } from '../backtest/targets.ts';
import type { Panel } from '../data/panel.ts';
import { compileOrThrow, evaluate } from '../lang/program.ts';
import { completeRows, defaultLags, ols } from '../math/regression.ts';

export interface Factor {
  key: string;
  name: string;
  returns: Float64Array;
}

const RISK = 'std(returns(close), 63)';
const FACTORS: [string, string, string][] = [
  ['market', 'Holding everything', `signal 1 / ${RISK}`],
  ['trend', '12-month trend', `signal (close / lag(close, 252) - 1) / (${RISK} * 16)`],
  ['momentum', 'Winners minus losers', 'signal rank(close / lag(close, 252)) - 0.5'],
  ['reversal', 'One-week reversal', `signal -(close / lag(close, 5) - 1) / ${RISK}`],
  ['calm', 'Calm minus volatile', `signal 0.5 - rank(${RISK})`],
];

/** Factor returns before costs, each scaled to about 10% volatility. */
export function buildFactors(panel: Panel): Factor[] {
  return FACTORS.map(([key, name, source]) => {
    const p = compileOrThrow(`${source}\nportfolio {\n volatility 10%\n cost 0\n}`);
    const targets = buildTargets(evaluate(p, panel), panel, p.portfolio);
    return { key, name, returns: simulate(targets, panel, p.portfolio).gross };
  });
}

export interface Exposure {
  /** Yearly return that the factors do not explain, and its t statistic. */
  alpha: number;
  alphaT: number;
  r2: number;
  betas: { key: string; name: string; beta: number; t: number }[];
}

/** Regression on the factors with errors that allow for autocorrelation. */
export function factorExposure(
  returns: ArrayLike<number>,
  factors: Factor[],
  from = 0,
  to = returns.length,
): Exposure {
  const cut = (x: ArrayLike<number>) => Float64Array.from(x).subarray(from, to);
  const used = factors.filter((f) => cut(f.returns).some((v) => v !== 0));
  const [y, ...x] = completeRows(cut(returns), ...used.map((f) => cut(f.returns)));
  const fit = ols(y!, x, { hac: defaultLags(y!.length) });
  return {
    alpha: fit.beta[0]! * 252,
    alphaT: fit.t[0]!,
    r2: fit.r2,
    betas: used.map((f, i) => ({
      key: f.key,
      name: f.name,
      beta: fit.beta[i + 1]!,
      t: fit.t[i + 1]!,
    })),
  };
}
