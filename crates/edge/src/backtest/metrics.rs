//! Performance statistics from daily returns.

use serde::{Deserialize, Serialize};

use crate::data::date;
use crate::math::fp::pow;
use crate::math::stats::moments;
use crate::math::tails::historical_risk;

/// Trading days in a year. Fixed, so that results from different datasets compare.
pub const YEAR: f64 = 252.0;

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Metrics {
    pub days: usize,
    pub total: f64,
    /// Compound yearly growth.
    pub growth: f64,
    pub volatility: f64,
    pub sharpe: f64,
    pub sortino: f64,
    pub max_drawdown: f64,
    /// Longest time below a previous peak, in days.
    pub underwater: usize,
    pub calmar: f64,
    pub skew: f64,
    pub kurtosis: f64,
    /// Share of active days with a gain.
    pub hit_rate: f64,
    pub best: f64,
    pub worst: f64,
    pub var95: f64,
    pub es95: f64,
    /// t statistic of the average daily return.
    pub t: f64,
}

/// Yearly Sharpe ratio. Positions pay for themselves, so no interest rate is subtracted.
pub fn sharpe(returns: &[f64]) -> f64 {
    let n = returns.len() as f64;
    let (sum, square) = returns.iter().fold((0.0, 0.0), |(s, q), r| (s + r, q + r * r));
    let m = sum / n;
    let v = (square - n * m * m) / (n - 1.0);
    if v > 1e-20 { m / v.sqrt() * YEAR.sqrt() } else { 0.0 }
}

pub fn cumulative(returns: &[f64]) -> Vec<f64> {
    let mut equity = 1.0;
    returns
        .iter()
        .map(|r| {
            equity *= 1.0 + r;
            equity
        })
        .collect()
}

pub fn drawdowns(returns: &[f64]) -> Vec<f64> {
    let mut peak = 1.0;
    cumulative(returns)
        .into_iter()
        .map(|equity| {
            peak = f64::max(peak, equity);
            equity / peak - 1.0
        })
        .collect()
}

pub fn measure(returns: &[f64]) -> Metrics {
    let n = returns.len() as f64;
    let m = moments(returns);
    let falls = drawdowns(returns);
    let max_drawdown = falls.iter().copied().fold(0.0, f64::min);
    let (mut run, mut underwater) = (0, 0);
    for d in &falls {
        run = if *d < 0.0 { run + 1 } else { 0 };
        underwater = underwater.max(run);
    }
    let total = returns.iter().fold(1.0, |e, r| e * (1.0 + r));
    let growth = if total > 0.0 { pow(total, YEAR / n) - 1.0 } else { -1.0 };
    let active = returns.iter().filter(|r| **r != 0.0).count();
    let up = returns.iter().filter(|r| **r > 0.0).count();
    let down = returns.iter().filter(|r| **r < 0.0).fold(0.0, |s, r| s + r * r);
    let (var95, es95) = historical_risk(returns, 0.95);
    let moving = m.std > 1e-10;
    Metrics {
        days: returns.len(),
        total: total - 1.0,
        growth,
        volatility: m.std * YEAR.sqrt(),
        sharpe: sharpe(returns),
        sortino: if down > 0.0 { m.mean * YEAR / ((down / n).sqrt() * YEAR.sqrt()) } else { 0.0 },
        max_drawdown,
        underwater,
        calmar: if max_drawdown < 0.0 { growth / -max_drawdown } else { 0.0 },
        skew: m.skew,
        kurtosis: m.kurtosis,
        hit_rate: if active > 0 { up as f64 / active as f64 } else { 0.0 },
        best: returns.iter().copied().fold(0.0, f64::max),
        worst: returns.iter().copied().fold(0.0, f64::min),
        var95,
        es95,
        t: if moving { m.mean / m.std * n.sqrt() } else { 0.0 },
    }
}

/// Sharpe ratio over the days up to each day. Missing until the first window is full.
pub fn rolling_sharpe(returns: &[f64], window: usize) -> Vec<f64> {
    (0..returns.len())
        .map(|i| if i + 1 < window { f64::NAN } else { sharpe(&returns[i + 1 - window..=i]) })
        .collect()
}

/// Return of each calendar year.
pub fn yearly(returns: &[f64], days: &[i32]) -> Vec<(i32, f64)> {
    let mut out: Vec<(i32, f64)> = vec![];
    for (r, day) in returns.iter().zip(days) {
        let year = date::year(*day);
        if out.last().is_none_or(|l| l.0 != year) {
            out.push((year, 0.0));
        }
        let last = out.last_mut().expect("just added");
        last.1 = (1.0 + last.1) * (1.0 + r) - 1.0;
    }
    out
}

/// Add up daily returns over weeks. Tests that compare many series need less data this way.
pub fn weekly(returns: &[f64]) -> Vec<f32> {
    returns.as_chunks::<5>().0.iter().map(|w| w.iter().fold(0.0, |s, r| s + r) as f32).collect()
}
