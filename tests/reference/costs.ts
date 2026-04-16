// The first version of this code, kept to check the Rust core against. Not used by the app.
/** Trading cost model, shared by both simulators. */
import type { Panel } from '../../packages/engine/src/data/panel.ts';
import type { PortfolioSpec } from '../../packages/engine/src/lang/ast.ts';
import { dailyReturns } from './targets.ts';

/** Account size in dollars. It only matters for market impact. */
export const CAPITAL = 1_000_000;

export class CostModel {
  private readonly rate: number;
  private readonly impact: number;
  private readonly volatility: Float64Array | null = null;
  private readonly money: Float64Array | null = null;

  constructor(panel: Panel, spec: PortfolioSpec) {
    this.rate = spec.cost;
    this.impact = panel.fields.volume ? spec.impact : 0;
    if (!this.impact) return;
    const t = panel.days.length;
    const size = panel.assets.length * t;
    const returns = dailyReturns(panel);
    const close = panel.fields.close!;
    const volume = panel.fields.volume!;
    this.volatility = new Float64Array(size);
    this.money = new Float64Array(size);
    // Averages over the 20 days before the trade, so that the day itself is not used.
    for (let a = 0; a < panel.assets.length; a++) {
      let v = 0;
      let m = 0;
      for (let d = 0; d < t; d++) {
        const i = a * t + d;
        const n = Math.min(d, 20);
        this.volatility[i] = n ? Math.sqrt(Math.max(0, v) / n) : 0.02;
        this.money[i] = n ? m / n : 0;
        v += returns[i]! ** 2;
        m += close[i]! * volume[i]! || 0;
        if (d >= 20) {
          v -= returns[i - 20]! ** 2;
          m -= close[i - 20]! * volume[i - 20]! || 0;
        }
      }
    }
  }

  /**
   * Cost of a trade as a share of its value. Impact grows with the square root of the share of
   * daily volume, which is the usual empirical rule.
   */
  share(index: number, dollars: number): number {
    if (!this.impact) return this.rate;
    const money = this.money![index]!;
    const part = money > 0 ? Math.min(1, dollars / money) : 1;
    return this.rate + this.impact * this.volatility![index]! * Math.sqrt(part);
  }
}
