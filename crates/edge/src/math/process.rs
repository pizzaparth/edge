//! Stochastic processes: simulation and estimation. Time is measured in years, one day at a time.

use serde::Serialize;

use super::fp::{exp, ln, sq};
use super::linalg::MatrixError;
use super::random::Random;
use super::regression::ols;
use super::stats::{mean, moments, variance};

const DAY: f64 = 1.0 / 252.0;

pub fn geometric_brownian(rng: &mut Random, n: usize, drift: f64, volatility: f64) -> Vec<f64> {
    jump_diffusion(rng, n, drift, volatility, 0.0, 0.0, 0.0)
}

/// Merton jump diffusion, starting at 100.
pub fn jump_diffusion(
    rng: &mut Random,
    n: usize,
    drift: f64,
    volatility: f64,
    jumps_per_year: f64,
    jump_mean: f64,
    jump_std: f64,
) -> Vec<f64> {
    let compensation = jumps_per_year * (exp(jump_mean + sq(jump_std) / 2.0) - 1.0);
    let mut x = ln(100.0);
    (0..n)
        .map(|_| {
            let now = exp(x);
            let jumps = if jumps_per_year > 0.0 { rng.poisson(jumps_per_year * DAY) } else { 0 };
            x += (drift - sq(volatility) / 2.0 - compensation) * DAY;
            x += volatility * DAY.sqrt() * rng.normal();
            if jumps > 0 {
                let count = jumps as f64;
                x += count * jump_mean + count.sqrt() * jump_std * rng.normal();
            }
            now
        })
        .collect()
}

/// Ornstein-Uhlenbeck process, stepped with its exact transition.
pub fn ornstein_uhlenbeck(
    rng: &mut Random,
    n: usize,
    speed: f64,
    level: f64,
    volatility: f64,
) -> Vec<f64> {
    let a = exp(-speed * DAY);
    let sd = volatility * ((1.0 - a * a) / (2.0 * speed)).sqrt();
    let mut x = level;
    (0..n)
        .map(|_| {
            let now = x;
            x = level + a * (x - level) + sd * rng.normal();
            now
        })
        .collect()
}

#[derive(Clone, Copy, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MeanReversion {
    pub speed: f64,
    pub level: f64,
    pub volatility: f64,
    /// Days for a gap to close by half. Infinite when the series does not revert.
    pub half_life: f64,
}

/// Fit an Ornstein-Uhlenbeck process through its AR(1) form.
pub fn fit_mean_reversion(x: &[f64]) -> Result<MeanReversion, MatrixError> {
    let fit = ols(&x[1..], &[&x[..x.len() - 1]])?;
    let a = fit.beta[1];
    if a >= 1.0 || a <= 0.0 {
        let (speed, half_life) = if a >= 1.0 { (0.0, f64::INFINITY) } else { (f64::INFINITY, 0.0) };
        let volatility = (fit.sigma2 / DAY).sqrt();
        return Ok(MeanReversion { speed, level: mean(x), volatility, half_life });
    }
    let speed = -ln(a) / DAY;
    Ok(MeanReversion {
        speed,
        level: fit.beta[0] / (1.0 - a),
        volatility: (fit.sigma2 * 2.0 * speed / (1.0 - a * a)).sqrt(),
        half_life: ln(2.0) / (speed * DAY),
    })
}

#[derive(Clone, Copy, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Diffusion {
    pub drift: f64,
    pub volatility: f64,
    /// Share of variance that comes from jumps, by bipower variation.
    pub jump_share: f64,
}

pub fn fit_diffusion(returns: &[f64]) -> Diffusion {
    let m = moments(returns);
    let products = returns.windows(2).fold(0.0, |s, w| s + (w[0] * w[1]).abs());
    let bipower = products * std::f64::consts::FRAC_PI_2 / (returns.len() - 1) as f64;
    Diffusion {
        drift: m.mean / DAY,
        volatility: m.std / DAY.sqrt(),
        jump_share: f64::max(0.0, 1.0 - bipower / variance(returns, 1)),
    }
}
