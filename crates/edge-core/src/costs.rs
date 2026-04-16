//! Trading cost model, shared by both simulators.

use crate::{Market, Spec, daily_returns};

/// Account size in dollars. It only matters for market impact.
pub const CAPITAL: f64 = 1_000_000.0;

pub struct Costs {
    rate: f64,
    impact: f64,
    volatility: Vec<f64>,
    money: Vec<f64>,
}

impl Costs {
    /// `price` is the close used for the value of daily volume.
    pub fn new(market: &Market, spec: &Spec) -> Costs {
        let mut out = Costs { rate: spec.cost, impact: 0.0, volatility: vec![], money: vec![] };
        let Some(volume) = market.volume.filter(|_| spec.impact > 0.0) else {
            return out;
        };
        let days = market.days;
        out.impact = spec.impact;
        out.volatility = vec![0.0; market.close.len()];
        out.money = vec![0.0; market.close.len()];
        let mut returns = vec![0.0; market.close.len()];
        daily_returns(market.close, days, &mut returns);
        let dollars = |i: usize| {
            let v = market.close[i] * volume[i];
            if v.is_nan() { 0.0 } else { v }
        };
        // Averages over the 20 days before the trade, so that the day itself is not used.
        for a in 0..market.assets {
            let (mut v, mut m) = (0.0, 0.0);
            for d in 0..days {
                let i = a * days + d;
                let n = d.min(20) as f64;
                out.volatility[i] = if d > 0 { (f64::max(0.0, v) / n).sqrt() } else { 0.02 };
                out.money[i] = if d > 0 { m / n } else { 0.0 };
                v += returns[i] * returns[i];
                m += dollars(i);
                if d >= 20 {
                    v -= returns[i - 20] * returns[i - 20];
                    m -= dollars(i - 20);
                }
            }
        }
        out
    }

    /// Cost of a trade as a share of its value. Impact grows with the square root of the share of
    /// daily volume, which is the usual empirical rule.
    pub fn share(&self, index: usize, dollars: f64) -> f64 {
        if self.impact == 0.0 {
            return self.rate;
        }
        let money = self.money[index];
        let part = if money > 0.0 { (dollars / money).min(1.0) } else { 1.0 };
        self.rate + self.impact * self.volatility[index] * part.sqrt()
    }
}
