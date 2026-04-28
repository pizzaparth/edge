//! Unit root and cointegration tests.

use serde::Serialize;

use super::fp::ln;
use super::linalg::{Matrix, MatrixError, dot, eigen, lower_inverse};
use super::regression::{Errors, Ols, ols, ols_with};
use super::special::normal_cdf;
use super::stats::mean;

/// Is a straight-line trend part of the test regression?
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Trend {
    Constant,
    Linear,
}

/// MacKinnon's response surfaces for p-values (1994) and critical values (2010).
struct Surface {
    max: f64,
    min: f64,
    star: f64,
    small: &'static [f64],
    large: &'static [f64],
    critical: [[f64; 4]; 3],
}

const ONE_CONSTANT: Surface = Surface {
    max: 2.74,
    min: -18.83,
    star: -1.61,
    small: &[2.1659, 1.4412, 0.038269],
    large: &[1.7339, 0.93202, -0.12745, -0.010368],
    critical: [
        [-3.43035, -6.5393, -16.786, -79.433],
        [-2.86154, -2.8903, -4.234, -40.04],
        [-2.56677, -1.5384, -2.809, 0.0],
    ],
};
const ONE_LINEAR: Surface = Surface {
    max: 0.7,
    min: -16.18,
    star: -2.89,
    small: &[3.2512, 1.6047, 0.049588],
    large: &[2.5261, 0.61654, -0.37956, -0.060285],
    critical: [
        [-3.95877, -9.0531, -28.428, -134.155],
        [-3.41049, -4.3904, -9.036, -45.374],
        [-3.12705, -2.5856, -3.925, -22.38],
    ],
};
/// For the residuals of a regression between two series.
const PAIR: Surface = Surface {
    max: 0.92,
    min: -18.86,
    star: -2.62,
    small: &[2.92, 1.5012, 0.039796],
    large: &[2.1945, 0.64695, -0.29198, -0.042377],
    critical: [
        [-3.89644, -10.9519, -33.527, 0.0],
        [-3.33613, -6.1101, -6.823, 0.0],
        [-3.04445, -4.2412, -2.72, 0.0],
    ],
};

fn polynomial(c: &[f64], x: f64) -> f64 {
    c.iter().rev().fold(0.0, |s, v| s * x + v)
}

impl Surface {
    fn p(&self, t: f64) -> f64 {
        if t > self.max {
            1.0
        } else if t < self.min {
            0.0
        } else {
            normal_cdf(polynomial(if t <= self.star { self.small } else { self.large }, t))
        }
    }

    /// Values at the 1%, 5%, and 10% levels.
    fn critical(&self, n: usize) -> [f64; 3] {
        self.critical.map(|row| polynomial(&row, 1.0 / n as f64))
    }
}

#[derive(Clone, Copy, Debug, Serialize)]
pub struct UnitRoot {
    pub statistic: f64,
    pub p: f64,
    pub lags: usize,
    pub critical: [f64; 3],
}

/// Regress changes on the previous level and on `lags` earlier changes.
fn dickey_fuller(
    x: &[f64],
    lags: usize,
    skip: usize,
    intercept: bool,
    trend: bool,
) -> Result<Ols, MatrixError> {
    let first = skip + 1;
    let change: Vec<f64> = x.windows(2).map(|w| w[1] - w[0]).collect();
    let time: Vec<f64> = (1..=x.len() - first).map(|i| i as f64).collect();
    let mut columns = vec![&x[first - 1..x.len() - 1]];
    for l in 1..=lags {
        columns.push(&change[first - 1 - l..change.len() - l]);
    }
    if trend {
        columns.push(&time);
    }
    ols_with(&change[first - 1..], &columns, intercept, Errors::Classical)
}

fn default_max_lags(n: usize) -> usize {
    let rule = (12.0 * super::fp::pow(n as f64 / 100.0, 0.25)).ceil() as usize;
    rule.min(n / 4)
}

/// The number of lags with the lowest AIC, with all candidates fitted to the same days.
fn choose_lags(x: &[f64], intercept: bool, trend: bool) -> usize {
    let max = default_max_lags(x.len());
    let mut best = (0, f64::INFINITY);
    for l in 0..=max {
        if let Ok(fit) = dickey_fuller(x, l, max, intercept, trend)
            && fit.aic < best.1
        {
            best = (l, fit.aic);
        }
    }
    best.0
}

/// Augmented Dickey-Fuller test. A small p-value is evidence against a random walk.
pub fn adf(x: &[f64], trend: Trend, lags: Option<usize>) -> Result<UnitRoot, MatrixError> {
    let linear = trend == Trend::Linear;
    let lags = lags.unwrap_or_else(|| choose_lags(x, true, linear));
    let statistic = dickey_fuller(x, lags, lags, true, linear)?.t[1];
    let surface = if linear { ONE_LINEAR } else { ONE_CONSTANT };
    let n = x.len() - lags - 1;
    Ok(UnitRoot { statistic, p: surface.p(statistic), lags, critical: surface.critical(n) })
}

/// KPSS statistic and p-value. A small p-value is evidence against stationarity, the reverse of
/// ADF. The published table limits the p-value to between 0.01 and 0.1.
pub fn kpss(x: &[f64], lags: Option<usize>) -> (f64, f64) {
    let n = x.len();
    let rule = (12.0 * super::fp::pow(n as f64 / 100.0, 0.25)).ceil() as usize;
    let lags = lags.unwrap_or(rule.min(n - 1));
    let m = mean(x);
    let e: Vec<f64> = x.iter().map(|v| v - m).collect();
    let (mut total, mut eta) = (0.0, 0.0);
    for v in &e {
        total += v;
        eta += total * total;
    }
    let s = (1..=lags).fold(dot(&e, &e), |s, l| {
        s + 2.0 * dot(&e[l..], &e) * (1.0 - l as f64 / (lags + 1) as f64)
    });
    let statistic = eta / (n as f64 * s);
    const TABLE: [(f64, f64); 4] = [(0.347, 0.1), (0.463, 0.05), (0.574, 0.025), (0.739, 0.01)];
    let p = if statistic <= TABLE[0].0 {
        0.1
    } else {
        TABLE.windows(2).find(|w| statistic < w[1].0).map_or(0.01, |w| {
            let ((a, pa), (b, pb)) = (w[0], w[1]);
            pa + (statistic - a) / (b - a) * (pb - pa)
        })
    };
    (statistic, p)
}

#[derive(Clone, Debug)]
pub struct Cointegration {
    pub test: UnitRoot,
    pub hedge: f64,
    pub residuals: Vec<f64>,
}

/// Engle-Granger test: do two series share a stable long-run relationship?
pub fn engle_granger(
    y: &[f64],
    x: &[f64],
    lags: Option<usize>,
) -> Result<Cointegration, MatrixError> {
    let fit = ols(y, &[x])?;
    let lags = lags.unwrap_or_else(|| choose_lags(&fit.residuals, false, false));
    let statistic = dickey_fuller(&fit.residuals, lags, lags, false, false)?.t[0];
    Ok(Cointegration {
        test: UnitRoot {
            statistic,
            p: PAIR.p(statistic),
            lags,
            critical: PAIR.critical(y.len() - 1),
        },
        hedge: fit.beta[1],
        residuals: fit.residuals,
    })
}

/// Johansen trace test at the 5% level, for one to six remaining series with a constant
/// (MacKinnon, Haug, Michelis 1999).
const TRACE: [f64; 6] = [3.8415, 15.4943, 29.7961, 47.8545, 69.8189, 95.7542];

#[derive(Clone, Debug, Serialize)]
pub struct Johansen {
    pub eigenvalues: Vec<f64>,
    pub trace: Vec<f64>,
    /// Number of stable relationships at the 5% level.
    pub rank: usize,
    /// Weights of the most stable combination, scaled so that the first is 1.
    pub vector: Vec<f64>,
}

/// Johansen test for two to six series, with one lagged difference and a constant.
pub fn johansen(series: &[&[f64]]) -> Result<Johansen, MatrixError> {
    let k = series.len();
    assert!((2..=6).contains(&k), "the Johansen test needs two to six series");
    let n = series[0].len();
    let rows = n - 2;
    let centre = |c: Vec<f64>| {
        let m = mean(&c);
        c.into_iter().map(|v| v - m).collect::<Vec<f64>>()
    };
    let change = |s: &[f64]| s.windows(2).map(|w| w[1] - w[0]).collect::<Vec<f64>>();
    let lagged: Vec<Vec<f64>> = series.iter().map(|s| centre(change(s)[..rows].to_vec())).collect();
    let lagged: Vec<&[f64]> = lagged.iter().map(Vec::as_slice).collect();
    let residual =
        |c: Vec<f64>| Ok(ols_with(&centre(c), &lagged, false, Errors::Classical)?.residuals);
    let r0 = series
        .iter()
        .map(|s| residual(change(s)[1..].to_vec()))
        .collect::<Result<Vec<_>, MatrixError>>()?;
    let r1 = series
        .iter()
        .map(|s| residual(centre(s.to_vec())[1..n - 1].to_vec()))
        .collect::<Result<Vec<_>, MatrixError>>()?;
    let product = |a: &[Vec<f64>], b: &[Vec<f64>]| {
        Matrix::from_fn(k, k, |i, j| dot(&a[i], &b[j]) / rows as f64)
    };
    let l0 = lower_inverse(&product(&r0, &r0).cholesky()?);
    let l1 = lower_inverse(&product(&r1, &r1).cholesky()?);
    let a = l0.times(&product(&r0, &r1)).times(&l1.transpose());
    let (eigenvalues, vectors) = eigen(&a.transpose().times(&a));
    let trace: Vec<f64> = (0..k)
        .map(|i| eigenvalues[i..].iter().fold(0.0, |s, v| s - rows as f64 * ln(1.0 - v)))
        .collect();
    let rank = (0..k).take_while(|&i| trace[i] > TRACE[k - 1 - i]).count();
    let v = l1.transpose().apply(&vectors[0]);
    Ok(Johansen { eigenvalues, trace, rank, vector: v.iter().map(|w| w / v[0]).collect() })
}
