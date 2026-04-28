//! Rolling allocation: choose weights on past data, hold them for a month, repeat.

use serde::{Deserialize, Serialize};

use super::covariance::shrunk;
use super::optimize::{Limits, hierarchical, kelly, maximum_sharpe, minimum_variance, risk_parity};
use crate::Result;
use crate::math::stats::mean;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Method {
    Equal,
    Minimum,
    Sharpe,
    Parity,
    Hrp,
    Kelly,
}

impl Method {
    pub const ALL: [Method; 6] = [
        Method::Equal,
        Method::Minimum,
        Method::Sharpe,
        Method::Parity,
        Method::Hrp,
        Method::Kelly,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Method::Equal => "Equal weights",
            Method::Minimum => "Minimum variance",
            Method::Sharpe => "Mean-variance",
            Method::Parity => "Risk parity",
            Method::Hrp => "Hierarchical risk parity",
            Method::Kelly => "Half Kelly",
        }
    }

    /// Weights from the history of each series.
    pub fn weights(self, history: &[&[f64]]) -> Result<Vec<f64>> {
        let k = history.len();
        if self == Method::Equal || k == 1 {
            return Ok(vec![1.0 / k as f64; k]);
        }
        let limits = Limits::default();
        let (c, _) = shrunk(history);
        let mu: Vec<f64> = history.iter().map(|h| mean(h)).collect();
        match self {
            Method::Sharpe if mu.iter().any(|m| *m > 0.0) => maximum_sharpe(&c, &mu, &limits),
            Method::Minimum | Method::Sharpe => minimum_variance(&c, &limits),
            Method::Parity => Ok(risk_parity(&c)),
            Method::Hrp => Ok(hierarchical(&c).0),
            Method::Kelly | Method::Equal => kelly(&c, &mu, 0.5, 0.0, limits.max),
        }
    }
}

pub struct Allocation {
    /// Return of each day. Zero until the first window is full.
    pub returns: Vec<f64>,
    /// Day and weights of each step.
    pub steps: Vec<(usize, Vec<f64>)>,
}

/// Days of history behind each choice, and days between choices.
pub const HISTORY: usize = 252;
const EVERY: usize = 21;

/// Trade a portfolio of return series. `cost` is paid on each unit of weight traded.
/// `drawdown_limit` is the largest acceptable fall from the peak.
pub fn allocate(
    series: &[&[f64]],
    method: Method,
    cost: f64,
    drawdown_limit: Option<f64>,
) -> Result<Allocation> {
    let n = series[0].len();
    let data: Vec<Vec<f64>> = series
        .iter()
        .map(|s| s.iter().map(|v| if v.is_nan() { 0.0 } else { *v }).collect())
        .collect();
    let mut out = Allocation { returns: vec![0.0; n], steps: vec![] };
    let mut held = vec![0.0; series.len()];
    let mut base = held.clone();
    let (mut equity, mut peak) = (1.0, 1.0);
    for t in HISTORY..n {
        if (t - HISTORY).is_multiple_of(EVERY) {
            let past: Vec<&[f64]> = data.iter().map(|s| &s[t - HISTORY..t]).collect();
            base = method.weights(&past)?;
            out.steps.push((t, base.clone()));
        }
        let scale = drawdown_limit.map_or(1.0, |limit| exposure(equity / peak - 1.0, limit));
        let next: Vec<f64> = base.iter().map(|w| w * scale).collect();
        let traded = next.iter().zip(&held).fold(0.0, |s, (a, b)| s + (a - b).abs());
        held = next;
        let r = held.iter().zip(&data).fold(-traded * cost, |s, (w, x)| s + w * x[t]);
        out.returns[t] = r;
        equity *= 1.0 + r;
        peak = f64::max(peak, equity);
    }
    Ok(out)
}

/// Grossman and Zhou's rule: hold risk in proportion to the distance from the limit.
pub fn exposure(drawdown: f64, limit: f64) -> f64 {
    ((limit + drawdown) / (limit * (1.0 + drawdown))).clamp(0.0, 1.0)
}
