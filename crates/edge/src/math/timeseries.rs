//! Time series models. Inputs must have no missing values.

use std::f64::consts::PI;

use serde::Serialize;

use super::fp::{exp, ln, sq};
use super::linalg::MatrixError;
use super::optimize::minimize;
use super::regression::ols;
use super::special::{chi2_sf, normal_pdf};
use super::stats::{line, mean, std, variance};

pub fn autocorrelation(x: &[f64], lags: usize) -> Vec<f64> {
    let m = mean(x);
    let c0 = x.iter().fold(0.0, |s, v| s + sq(v - m));
    (0..=lags)
        .map(|l| x[l..].iter().zip(x).fold(0.0, |s, (a, b)| s + (a - m) * (b - m)) / c0)
        .collect()
}

/// Partial autocorrelation by the Durbin-Levinson recursion.
pub fn partial_autocorrelation(x: &[f64], lags: usize) -> Vec<f64> {
    let r = autocorrelation(x, lags);
    let mut out = vec![1.0];
    let mut phi: Vec<f64> = vec![];
    let mut v = 1.0;
    for k in 1..=lags {
        let known = phi.iter().enumerate().fold(0.0, |s, (j, p)| s + p * r[k - 1 - j]);
        let a = (r[k] - known) / v;
        phi = (0..k - 1).map(|j| phi[j] - a * phi[k - 2 - j]).collect();
        phi.push(a);
        v *= 1.0 - a * a;
        out.push(a);
    }
    out
}

/// Ljung-Box statistic and p-value. A small p-value means the series is autocorrelated.
pub fn ljung_box(x: &[f64], lags: usize) -> (f64, f64) {
    let n = x.len() as f64;
    let r = autocorrelation(x, lags);
    let q = (1..=lags).fold(0.0, |s, l| s + r[l] * r[l] / (n - l as f64)) * n * (n + 2.0);
    (q, chi2_sf(q, lags as f64))
}

/// Autoregression by least squares. The intercept comes first.
pub fn fit_ar(x: &[f64], order: usize) -> Result<Vec<f64>, MatrixError> {
    let lags: Vec<&[f64]> = (1..=order).map(|l| &x[order - l..x.len() - l]).collect();
    Ok(ols(&x[order..], &lags)?.beta)
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Garch {
    pub omega: f64,
    pub alpha: f64,
    pub beta: f64,
    /// Volatility that the model returns to, per day.
    pub long_run: f64,
    pub log_likelihood: f64,
    /// Variance of each day, given the days before it.
    #[serde(skip)]
    pub variance: Vec<f64>,
}

/// GARCH(1,1) with normal errors, by maximum likelihood.
pub fn fit_garch(returns: &[f64]) -> Garch {
    let m = mean(returns);
    let v0 = variance(returns, 0);
    let e2: Vec<f64> = returns.iter().map(|r| sq(r - m) / v0).collect();
    let n = e2.len() as f64;
    let logistic = |z: f64| 1.0 / (1.0 + exp(-z));
    let unpack = |p: &[f64]| {
        let persistence = logistic(p[0]) * 0.99999;
        let alpha = persistence * logistic(p[1]);
        (exp(p[2]), alpha, persistence - alpha)
    };
    let loss = |p: &[f64]| {
        let (omega, alpha, beta) = unpack(p);
        let (mut h, mut s) = (1.0, 0.0);
        for (i, e) in e2.iter().enumerate() {
            if i > 0 {
                h = omega + alpha * e2[i - 1] + beta * h;
            }
            s += ln(h) + e / h;
        }
        s / n
    };
    let best = [[3.5, -2.5, -3.5], [2.0, -1.5, -2.0]]
        .iter()
        .map(|start| minimize(loss, start, |_| 0.5, 1e-13, 1200))
        .min_by(|a, b| a.value.total_cmp(&b.value))
        .expect("two starting points");
    let (omega, alpha, beta) = unpack(&best.x);
    let mut h = 1.0;
    let path = (0..e2.len())
        .map(|i| {
            if i > 0 {
                h = omega + alpha * e2[i - 1] + beta * h;
            }
            h * v0
        })
        .collect();
    Garch {
        omega: omega * v0,
        alpha,
        beta,
        long_run: (omega * v0 / (1.0 - alpha - beta)).sqrt(),
        log_likelihood: -0.5 * n * (ln(2.0 * PI) + ln(v0) + best.value),
        variance: path,
    }
}

/// Kalman filter for `y = a + b * x`, where the intercept and the hedge ratio drift. Returns the
/// slope of each day, which uses only data up to that day.
pub fn kalman_hedge(y: &[f64], x: &[f64], drift: f64, noise: f64) -> Vec<f64> {
    let (mut a, mut b) = (0.0, 0.0);
    let (mut p00, mut p01, mut p11) = (1e3, 0.0, 1e3);
    y.iter()
        .zip(x)
        .map(|(&y, &x)| {
            p00 += drift;
            p11 += drift;
            let e = y - a - b * x;
            let c0 = p00 + p01 * x;
            let c1 = p01 + p11 * x;
            let s = c0 + c1 * x + noise;
            a += c0 / s * e;
            b += c1 / s * e;
            p00 -= c0 / s * c0;
            p01 -= c0 / s * c1;
            p11 -= c1 / s * c1;
            b
        })
        .collect()
}

/// Hurst exponent, from how the spread of changes grows with the horizon. 0.5 is a random walk.
pub fn hurst(x: &[f64]) -> f64 {
    let (mut horizons, mut spreads) = (vec![], vec![]);
    let mut l = 2;
    while l <= 100.min(x.len() / 4) {
        let d: Vec<f64> = x[l..].iter().zip(x).map(|(a, b)| a - b).collect();
        horizons.push(ln(l as f64));
        spreads.push(ln(std(&d)));
        l = (l as f64 * 1.4).ceil() as usize;
    }
    line(&horizons, &spreads).0
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RegimeModel {
    pub means: [f64; 2],
    pub volatilities: [f64; 2],
    /// Daily chance of staying in each state.
    pub stay: [f64; 2],
    /// Probability of the volatile state given all data. It looks back from the end, so it is for
    /// description only.
    pub smoothed: Vec<f64>,
}

/// Two-state Gaussian hidden Markov model, fitted by EM. The second state is the volatile one.
pub fn fit_regimes(x: &[f64]) -> RegimeModel {
    let n = x.len();
    let s = std(x);
    let mut mu = [mean(x); 2];
    let mut sd = [0.6 * s, 1.8 * s];
    let mut stay = [0.97, 0.9];
    let mut start = [0.8, 0.2];
    let mut alpha = vec![[0.0; 2]; n];
    let mut beta = vec![[1.0; 2]; n];
    let mut scale = vec![0.0; n];
    let mut smoothed = vec![0.0; n];
    for _ in 0..60 {
        let density = |k: usize, t: usize| normal_pdf((x[t] - mu[k]) / sd[k]) / sd[k] + 1e-300;
        let moves = |i: usize, j: usize| if i == j { stay[i] } else { 1.0 - stay[i] };
        for t in 0..n {
            for k in 0..2 {
                let prior = if t > 0 {
                    alpha[t - 1][0] * moves(0, k) + alpha[t - 1][1] * moves(1, k)
                } else {
                    start[k]
                };
                alpha[t][k] = prior * density(k, t);
            }
            scale[t] = alpha[t][0] + alpha[t][1];
            alpha[t] = alpha[t].map(|a| a / scale[t]);
        }
        beta[n - 1] = [1.0; 2];
        for t in (0..n - 1).rev() {
            let ahead: [f64; 2] = std::array::from_fn(|k| density(k, t + 1) * beta[t + 1][k]);
            beta[t] = std::array::from_fn(|k| {
                (moves(k, 0) * ahead[0] + moves(k, 1) * ahead[1]) / scale[t + 1]
            });
        }
        let (mut weight, mut sum) = ([0.0; 2], [0.0; 2]);
        let (mut same, mut from) = ([0.0; 2], [0.0; 2]);
        for t in 0..n {
            for k in 0..2 {
                let g = alpha[t][k] * beta[t][k];
                weight[k] += g;
                sum[k] += g * x[t];
                if k == 1 {
                    smoothed[t] = g;
                }
                if t + 1 < n {
                    from[k] += g;
                    same[k] +=
                        alpha[t][k] * stay[k] * density(k, t + 1) * beta[t + 1][k] / scale[t + 1];
                }
            }
        }
        let next: [f64; 2] = std::array::from_fn(|k| sum[k] / weight[k]);
        let mut spread = [0.0; 2];
        for t in 0..n {
            spread[0] += (1.0 - smoothed[t]) * sq(x[t] - next[0]);
            spread[1] += smoothed[t] * sq(x[t] - next[1]);
        }
        start = [1.0 - smoothed[0], smoothed[0]];
        mu = next;
        sd = std::array::from_fn(|k| f64::max((spread[k] / weight[k]).sqrt(), 1e-3 * s));
        stay = std::array::from_fn(|k| f64::min(same[k] / from[k], 0.9999));
    }
    if sd[0] > sd[1] {
        mu.reverse();
        sd.reverse();
        stay.reverse();
        smoothed.iter_mut().for_each(|p| *p = 1.0 - *p);
    }
    RegimeModel { means: mu, volatilities: sd, stay, smoothed }
}
