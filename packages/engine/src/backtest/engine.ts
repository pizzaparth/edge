/**
 * Event-driven backtest. It trades shares at the prices that were quoted, pays dividends in
 * cash, applies splits, and closes positions in companies that stop trading. The event queue
 * and the ledger are in `engine.rs`.
 */
import { core } from '../core/core.ts';
import { column, delistedDays, specNumbers } from '../core/market.ts';
import type { Panel } from '../data/panel.ts';
import type { PortfolioSpec } from '../lang/ast.ts';
import type { Targets } from './targets.ts';

/** Account size in dollars. It only matters for market impact. */
export const CAPITAL = 1_000_000;

export interface Trade {
  day: number;
  asset: number;
  shares: number;
  price: number;
  cost: number;
  /** Trading days between the decision and the fill. */
  delay: number;
}

export interface Backtest {
  equity: Float64Array;
  returns: Float64Array;
  gross: Float64Array;
  turnover: Float64Array;
  /** Long plus short exposure, and long minus short, as shares of equity. */
  grossExposure: Float64Array;
  netExposure: Float64Array;
  /** End-of-day weights by asset and day. */
  weights: Float64Array;
  trades: Trade[];
  /** Profit by asset, as a share of starting capital. */
  profit: number[];
  costs: number;
  dividends: number;
  borrowing: number;
  /** Fills that had to wait because no price was quoted. */
  delayed: number;
  /** Days on which the drawdown limit was hit. */
  stops: number[];
  start: number;
}

export function runBacktest(targets: Targets, panel: Panel, spec: PortfolioSpec): Backtest {
  const assets = panel.assets.length;
  const t = panel.days.length;
  const quoted = panel.raw ?? panel.fields;
  const c = core();
  return c.scope((scope) => {
    const report = c.exports.edge_backtest(
      scope.copy(targets.weights),
      scope.copy(targets.rebalance),
      assets,
      t,
      column(quoted.close),
      column(quoted.open),
      column(panel.fields.close),
      column(panel.fields.volume),
      c.pin(panel.fresh),
      c.pin(delistedDays(panel)),
      scope.copy(
        Float64Array.from(
          panel.actions.flatMap((a) => [a.asset, a.day, Number(a.kind === 'split'), a.value]),
        ),
      ),
      panel.actions.length,
      scope.copy(specNumbers(spec)),
    );
    const tradeCount = c.exports.edge_report_count(report, 0);
    const stopCount = c.exports.edge_report_count(report, 1);
    const length = 4 + 6 * t + assets * t + assets + 6 * tradeCount + stopCount;
    const at = scope.space(length);
    c.exports.edge_report_take(report, at, length);

    const all = c.view(at, length);
    let position = 0;
    const take = (n: number) => all.slice(position, (position += n));
    const [start, costs, dividends, borrowing] = take(4) as unknown as [
      number,
      number,
      number,
      number,
    ];
    const [equity, returns, gross, turnover, grossExposure, netExposure] = Array.from(
      { length: 6 },
      () => take(t),
    ) as [Float64Array, Float64Array, Float64Array, Float64Array, Float64Array, Float64Array];
    const weights = take(assets * t);
    const profit = Array.from(take(assets), (p) => p / CAPITAL);
    const trades = Array.from({ length: tradeCount }, (): Trade => {
      const [day, asset, shares, price, cost, delay] = take(6) as unknown as number[];
      return {
        day: day!,
        asset: asset!,
        shares: shares!,
        price: price!,
        cost: cost!,
        delay: delay!,
      };
    });
    return {
      equity,
      returns,
      gross,
      turnover,
      grossExposure,
      netExposure,
      weights,
      trades,
      profit,
      costs: costs / CAPITAL,
      dividends: dividends / CAPITAL,
      borrowing: borrowing / CAPITAL,
      delayed: trades.filter((x) => x.delay > 1).length,
      stops: Array.from(take(stopCount)),
      start,
    };
  });
}
