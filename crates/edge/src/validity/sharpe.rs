//! How sure can we be about a Sharpe ratio? Ratios here are per day unless noted.

use std::f64::consts::{E, EULER_GAMMA};

use serde::{Deserialize, Serialize};

use super::overfit::{History, average_correlation};
use crate::math::fp::sq;
use crate::math::special::{normal_cdf, normal_inv};
use crate::math::stats::moments;

#[derive(Clone, Copy, Debug)]
pub struct Track {
    /// Observed ratio per day.
    pub ratio: f64,
    pub n: f64,
    pub skew: f64,
    pub kurtosis: f64,
}

impl Track {
    pub fn of(returns: &[f64]) -> Track {
        let m = moments(returns);
        let ratio = if m.std > 1e-12 { m.mean / m.std } else { 0.0 };
        Track { ratio, n: m.n, skew: m.skew, kurtosis: m.kurtosis }
    }

    /// Variance of the estimated ratio, times the number of days. Skew and fat tails raise it.
    fn spread(&self) -> f64 {
        let v = 1.0 - self.skew * self.ratio + (self.kurtosis - 1.0) / 4.0 * sq(self.ratio);
        f64::max(1e-12, v)
    }

    /// Probabilistic Sharpe ratio: the chance that the true ratio is above a benchmark (Bailey
    /// and Lopez de Prado).
    pub fn confidence_above(&self, benchmark: f64) -> f64 {
        normal_cdf((self.ratio - benchmark) * (self.n - 1.0).sqrt() / self.spread().sqrt())
    }

    /// Days of data needed to be 95% sure that the true ratio is above zero.
    pub fn days_needed(&self) -> Option<f64> {
        (self.ratio > 0.0).then(|| 1.0 + self.spread() * sq(normal_inv(0.95) / self.ratio))
    }
}

/// The best ratio to expect from `trials` strategies without skill, whose ratios have this
/// variance.
pub fn expected_maximum(trials: f64, variance: f64) -> f64 {
    if trials <= 1.0 {
        return 0.0;
    }
    let n = trials;
    let reach = (1.0 - EULER_GAMMA) * normal_inv(1.0 - 1.0 / n)
        + EULER_GAMMA * normal_inv(1.0 - 1.0 / (n * E));
    variance.sqrt() * reach
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub struct Deflated {
    /// Chance that the strategy beats the luckiest of the attempts.
    pub probability: f64,
    /// Yearly Sharpe ratio that luck alone would be expected to reach.
    pub hurdle: f64,
    /// Yearly Sharpe ratio observed.
    pub observed: f64,
    /// Number of attempts that luck is given, after allowing for related ones. Missing in older
    /// files.
    #[serde(default)]
    pub independent: f64,
}

/// Deflated Sharpe ratio. The attempts are assumed to have no skill, so their ratios vary by
/// `1 / n` around zero.
///
/// `trials` is the raw number of attempts. Related attempts are worth less than separate ones, so
/// this asks for too much rather than too little. Where the returns of the attempts are known, the
/// verdict uses `effective_trials` instead. `docs/VALIDATION.md` explains the choice.
pub fn deflated(returns: &[f64], trials: usize) -> Deflated {
    deflated_by(returns, trials as f64)
}

/// The same, for a number of attempts that need not be whole.
pub fn deflated_by(returns: &[f64], trials: f64) -> Deflated {
    let track = Track::of(returns);
    let benchmark = expected_maximum(trials, 1.0 / track.n);
    let year = 252f64.sqrt();
    Deflated {
        probability: if track.ratio == 0.0 { 0.0 } else { track.confidence_above(benchmark) },
        hurdle: benchmark * year,
        observed: track.ratio * year,
        independent: trials,
    }
}

/// Number of independent attempts behind a set of related ones. A hundred copies of one strategy
/// are one attempt. This assumes that all pairs are related to the same degree, which is the
/// average one.
pub fn effective_trials(history: &History) -> f64 {
    let shared = f64::max(0.0, average_correlation(history));
    f64::max(1.0, shared + (1.0 - shared) * history.len() as f64)
}
