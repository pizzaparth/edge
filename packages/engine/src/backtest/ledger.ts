/** Cash and positions, in shares and dollars, as a broker statement would show them. */

export interface Trade {
  day: number;
  asset: number;
  shares: number;
  price: number;
  cost: number;
  /** Trading days between the decision and the fill. */
  delay: number;
}

export class Ledger {
  cash: number;
  readonly shares: Float64Array;
  /** Last price seen for each asset. */
  readonly price: Float64Array;
  readonly trades: Trade[] = [];
  /** Profit per asset after costs. */
  readonly profit: Float64Array;
  costs = 0;
  dividends = 0;
  borrowing = 0;

  constructor(assets: number, cash: number) {
    this.cash = cash;
    this.shares = new Float64Array(assets);
    this.price = new Float64Array(assets).fill(Number.NaN);
    this.profit = new Float64Array(assets);
  }

  value(asset: number): number {
    const s = this.shares[asset]!;
    return s === 0 ? 0 : s * this.price[asset]!;
  }

  equity(): number {
    let sum = this.cash;
    for (let a = 0; a < this.shares.length; a++) sum += this.value(a);
    return sum;
  }

  mark(asset: number, price: number) {
    const s = this.shares[asset]!;
    if (s !== 0) this.profit[asset]! += s * (price - this.price[asset]!);
    this.price[asset] = price;
  }

  split(asset: number, ratio: number) {
    this.shares[asset]! *= ratio;
    this.price[asset]! /= ratio;
  }

  /** Holders receive the dividend and short sellers pay it. */
  dividend(asset: number, cash: number) {
    const amount = this.shares[asset]! * cash;
    this.cash += amount;
    this.dividends += amount;
    this.profit[asset]! += amount;
  }

  borrow(rate: number) {
    for (let a = 0; a < this.shares.length; a++) {
      const v = this.value(a);
      if (v >= 0) continue;
      this.cash += v * rate;
      this.borrowing -= v * rate;
      this.profit[a]! += v * rate;
    }
  }

  trade(t: Trade) {
    this.shares[t.asset]! += t.shares;
    this.cash -= t.shares * t.price + t.cost;
    this.costs += t.cost;
    this.profit[t.asset]! -= t.cost;
    this.trades.push(t);
  }
}
