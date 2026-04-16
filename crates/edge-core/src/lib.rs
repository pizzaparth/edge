//! Numeric core of Edge.
//!
//! Everything that runs in a hot loop lives here: window kernels, position sizing, both
//! simulators, and the resampling tests. The crate has no dependencies. It is used as
//! WebAssembly by the browser and the command line, and as a normal library by its own tests.
//!
//! Data is laid out asset by asset: the value of asset `a` on day `d` is at `a * days + d`.
//! Missing values are NaN.

pub mod costs;
pub mod engine;
pub mod ffi;
pub mod kernels;
pub mod overfit;
pub mod point;
pub mod random;
pub mod resample;
pub mod simulate;
pub mod targets;

/// Prices and quotes for a set of assets.
#[derive(Clone, Copy)]
pub struct Market<'a> {
    pub assets: usize,
    pub days: usize,
    pub close: &'a [f64],
    /// Orders fill at the open when there is one, and at the close otherwise.
    pub open: Option<&'a [f64]>,
    pub volume: Option<&'a [f64]>,
    /// 1 where a price was really quoted.
    pub fresh: &'a [u8],
    /// Last trading day of each asset, or a negative number if it never stopped trading.
    pub delisted: &'a [i32],
}

impl Market<'_> {
    /// Has this asset stopped trading before day `d`?
    pub fn gone(&self, asset: usize, d: usize) -> bool {
        let last = self.delisted[asset];
        last >= 0 && d > last as usize
    }
}

/// How a signal becomes positions, and what trading costs.
#[derive(Clone, Copy, Debug)]
pub struct Spec {
    pub weights: Weights,
    pub neutral: bool,
    pub long_only: bool,
    /// Yearly volatility to aim for.
    pub volatility: Option<f64>,
    /// Largest sum of absolute weights.
    pub leverage: f64,
    pub max_weight: f64,
    pub cost: f64,
    pub impact: f64,
    pub borrow: f64,
    pub max_drawdown: Option<f64>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Weights {
    Proportional,
    Rank,
    Equal,
}

impl Spec {
    /// Read the ten numbers that JavaScript passes. NaN stands for "none".
    pub fn from_numbers(n: &[f64]) -> Spec {
        let optional = |v: f64| (!v.is_nan()).then_some(v);
        Spec {
            weights: match n[0] as u8 {
                1 => Weights::Rank,
                2 => Weights::Equal,
                _ => Weights::Proportional,
            },
            neutral: n[1] != 0.0,
            long_only: n[2] != 0.0,
            volatility: optional(n[3]),
            leverage: n[4],
            max_weight: n[5],
            cost: n[6],
            impact: n[7],
            borrow: n[8],
            max_drawdown: optional(n[9]),
        }
    }
}

/// Close-to-close returns, with zero where a price is missing.
pub fn daily_returns(close: &[f64], days: usize, out: &mut [f64]) {
    for (prices, out) in close.chunks_exact(days).zip(out.chunks_exact_mut(days)) {
        out[0] = 0.0;
        for d in 1..days {
            let r = prices[d] / prices[d - 1] - 1.0;
            out[d] = if r.is_nan() { 0.0 } else { r };
        }
    }
}
