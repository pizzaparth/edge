//! Linear models: least squares, penalised regression, and Bayesian regression.

use serde::Serialize;

use super::fp::{ln, sq};
use super::linalg::{Matrix, MatrixError, dot, least_squares};
use super::random::Random;
use super::special::{f_sf, log_gamma, student_inv, student_p};
use super::stats::{mean, std};

/// Standard errors to use.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Errors {
    Classical,
    /// Newey-West errors with this many lags, which allow for autocorrelation and uneven noise.
    NeweyWest(usize),
}

#[derive(Clone, Debug)]
pub struct Ols {
    /// The intercept comes first when there is one.
    pub beta: Vec<f64>,
    pub se: Vec<f64>,
    pub t: Vec<f64>,
    pub p: Vec<f64>,
    pub r2: f64,
    pub adjusted_r2: f64,
    pub f: f64,
    pub f_p: f64,
    pub sigma2: f64,
    pub residuals: Vec<f64>,
    pub aic: f64,
    pub bic: f64,
}

pub fn ols(y: &[f64], columns: &[&[f64]]) -> Result<Ols, MatrixError> {
    ols_with(y, columns, true, Errors::Classical)
}

/// Rows with a missing value must be dropped first. See `complete_rows`.
pub fn ols_with(
    y: &[f64],
    columns: &[&[f64]],
    intercept: bool,
    errors: Errors,
) -> Result<Ols, MatrixError> {
    let ones = vec![1.0; y.len()];
    let mut design: Vec<&[f64]> = if intercept { vec![&ones] } else { vec![] };
    design.extend(columns);
    let x = Matrix::from_columns(&design);
    let (n, k) = (x.rows as f64, x.cols);
    let (beta, inverse) = least_squares(&x, y)?;
    let residuals: Vec<f64> = x.apply(&beta).iter().zip(y).map(|(f, y)| y - f).collect();
    let rss = dot(&residuals, &residuals);
    let centre = if intercept { mean(y) } else { 0.0 };
    let tss = y.iter().fold(0.0, |s, v| s + sq(v - centre));
    let df = n - k as f64;
    let sigma2 = rss / df;
    let variance: Vec<f64> = match errors {
        Errors::Classical => (0..k).map(|i| inverse[(i, i)] * sigma2).collect(),
        Errors::NeweyWest(lags) => {
            let c = newey_west(&x, &residuals, &inverse, lags);
            (0..k).map(|i| c[(i, i)]).collect()
        }
    };
    let se: Vec<f64> = variance.iter().map(|v| v.sqrt()).collect();
    let t: Vec<f64> = beta.iter().zip(&se).map(|(b, s)| b / s).collect();
    let r2 = 1.0 - rss / tss;
    let constant = f64::from(u8::from(intercept));
    let slopes = k as f64 - constant;
    let f = (tss - rss) / slopes / sigma2;
    let likelihood = -n / 2.0 * (ln(2.0 * std::f64::consts::PI) + ln(rss / n) + 1.0);
    Ok(Ols {
        p: t.iter().map(|t| student_p(*t, df)).collect(),
        r2,
        adjusted_r2: 1.0 - (1.0 - r2) * (n - constant) / df,
        f_p: f_sf(f, slopes, df),
        f,
        sigma2,
        aic: 2.0 * k as f64 - 2.0 * likelihood,
        bic: k as f64 * ln(n) - 2.0 * likelihood,
        beta,
        se,
        t,
        residuals,
    })
}

fn newey_west(x: &Matrix, e: &[f64], bread: &Matrix, lags: usize) -> Matrix {
    let k = x.cols;
    let mut meat = Matrix::zeros(k, k);
    for l in 0..=lags {
        let w = 1.0 - l as f64 / (lags + 1) as f64;
        for t in l..x.rows {
            let ee = w * e[t] * e[t - l];
            for i in 0..k {
                for j in 0..k {
                    let v = ee * x[(t, i)] * x[(t - l, j)];
                    meat[(i, j)] += v;
                    if l > 0 {
                        meat[(j, i)] += v;
                    }
                }
            }
        }
    }
    bread.times(&meat).times(bread)
}

/// Newey and West's rule of thumb for the number of lags.
pub fn default_lags(n: usize) -> usize {
    (4.0 * super::fp::pow(n as f64 / 100.0, 2.0 / 9.0)) as usize
}

/// Keep only the positions where every series has a value.
pub fn complete_rows(series: &[&[f64]]) -> Vec<Vec<f64>> {
    let keep: Vec<usize> =
        (0..series[0].len()).filter(|&i| series.iter().all(|s| s[i].is_finite())).collect();
    series.iter().map(|s| keep.iter().map(|&i| s[i]).collect()).collect()
}

#[derive(Clone, Debug)]
pub struct Penalised {
    pub intercept: f64,
    pub beta: Vec<f64>,
}

fn centred(columns: &[&[f64]]) -> (Vec<f64>, Vec<Vec<f64>>) {
    let means: Vec<f64> = columns.iter().map(|c| mean(c)).collect();
    let x = columns.iter().zip(&means).map(|(c, m)| c.iter().map(|v| v - m).collect()).collect();
    (means, x)
}

/// Elastic net by coordinate descent. Minimises
/// `|y - Xb|^2 / 2n + lambda * (l1 * |b|_1 + (1 - l1) / 2 * |b|_2^2)`.
/// `l1` of 1 is the lasso. Columns are used as given, so standardise first.
pub fn elastic_net(y: &[f64], columns: &[&[f64]], lambda: f64, l1: f64) -> Penalised {
    let n = y.len() as f64;
    let my = mean(y);
    let (means, x) = centred(columns);
    let norm: Vec<f64> = x.iter().map(|c| dot(c, c) / n).collect();
    let mut r: Vec<f64> = y.iter().map(|v| v - my).collect();
    let mut beta = vec![0.0; columns.len()];
    let spread = std(y);
    for _ in 0..10_000 {
        let mut change = 0.0;
        for j in 0..beta.len() {
            if norm[j] == 0.0 {
                continue;
            }
            let old: f64 = beta[j];
            let rho = dot(&x[j], &r) / n + norm[j] * old;
            let shrunk = rho.signum() * f64::max(0.0, rho.abs() - lambda * l1);
            let next = shrunk / (norm[j] + lambda * (1.0 - l1));
            if next != old {
                r.iter_mut().zip(&x[j]).for_each(|(r, x)| *r -= (next - old) * x);
                beta[j] = next;
                change = f64::max(change, (next - old).abs() * norm[j].sqrt());
            }
        }
        if change < 1e-12 * spread {
            break;
        }
    }
    Penalised { intercept: my - dot(&beta, &means), beta }
}

pub fn lasso(y: &[f64], columns: &[&[f64]], lambda: f64) -> Penalised {
    elastic_net(y, columns, lambda, 1.0)
}

/// Ridge regression, minimising `|y - Xb|^2 + alpha * |b|^2` with a free intercept.
pub fn ridge(y: &[f64], columns: &[&[f64]], alpha: f64) -> Result<Penalised, MatrixError> {
    let my = mean(y);
    let (means, x) = centred(columns);
    let k = columns.len();
    let a = Matrix::from_fn(k, k, |i, j| dot(&x[i], &x[j]) + if i == j { alpha } else { 0.0 });
    let y: Vec<f64> = y.iter().map(|v| v - my).collect();
    let beta = a.solve(&x.iter().map(|c| dot(c, &y)).collect::<Vec<_>>())?;
    Ok(Penalised { intercept: my - dot(&beta, &means), beta })
}

#[derive(Clone, Debug, Serialize)]
pub struct Bayesian {
    pub mean: Vec<f64>,
    pub sd: Vec<f64>,
    pub low: Vec<f64>,
    pub high: Vec<f64>,
    /// Posterior probability that each coefficient is above zero.
    pub positive: Vec<f64>,
    pub log_evidence: f64,
}

/// Bayesian linear regression with the conjugate normal inverse-gamma prior. Coefficients have
/// prior mean zero, and prior variance `prior_scale^2` times the noise variance.
pub fn bayesian(y: &[f64], columns: &[&[f64]], prior_scale: f64) -> Result<Bayesian, MatrixError> {
    let (a0, b0) = (1e-3, 1e-3);
    let ones = vec![1.0; y.len()];
    let mut x = vec![ones.as_slice()];
    x.extend(columns);
    let n = y.len() as f64;
    let k = x.len();
    let ridge = 1.0 / sq(prior_scale);
    let precision =
        Matrix::from_fn(k, k, |i, j| dot(x[i], x[j]) + if i == j { ridge } else { 0.0 });
    let xty: Vec<f64> = x.iter().map(|c| dot(c, y)).collect();
    let v = precision.inverse()?;
    let m = v.apply(&xty);
    let an = a0 + n / 2.0;
    let bn = b0 + 0.5 * (dot(y, y) - dot(&m, &xty));
    let df = 2.0 * an;
    let sd: Vec<f64> = (0..k).map(|i| (bn / an * v[(i, i)]).sqrt()).collect();
    let reach = student_inv(0.975, df);
    let factor = precision.cholesky()?;
    let log_det = (0..k).fold(0.0, |s, i| s + 2.0 * ln(factor[(i, i)]));
    Ok(Bayesian {
        low: m.iter().zip(&sd).map(|(m, s)| m - reach * s).collect(),
        high: m.iter().zip(&sd).map(|(m, s)| m + reach * s).collect(),
        positive: m.iter().zip(&sd).map(|(m, s)| super::special::student_cdf(m / s, df)).collect(),
        log_evidence: -0.5 * n * ln(2.0 * std::f64::consts::PI)
            - 0.5 * log_det
            - k as f64 * ln(prior_scale)
            + a0 * ln(b0)
            - an * ln(bn)
            + log_gamma(an)
            - log_gamma(a0),
        mean: m,
        sd,
    })
}

/// Random-walk Metropolis sampler, with a step size tuned during burn-in. Returns the draws and
/// the share of proposals accepted.
pub fn metropolis(
    log_density: impl Fn(&[f64]) -> f64,
    start: &[f64],
    samples: usize,
    burn: usize,
    seed: u32,
) -> (Vec<Vec<f64>>, f64) {
    let mut step: Vec<f64> =
        start.iter().map(|v| 0.1 * if *v == 0.0 { 1.0 } else { v.abs() }).collect();
    let mut rng = Random::new(seed);
    let mut x = start.to_vec();
    let mut density = log_density(&x);
    let mut draws = Vec::with_capacity(samples);
    let (mut accepted, mut recent) = (0, 0);
    for i in 0..burn + samples {
        let proposal: Vec<f64> = x.iter().zip(&step).map(|(v, s)| v + s * rng.normal()).collect();
        let next = log_density(&proposal);
        if ln(1.0 - rng.uniform()) < next - density {
            (x, density) = (proposal, next);
            recent += 1;
            accepted += usize::from(i >= burn);
        }
        if i < burn && i % 100 == 99 {
            let f = if recent > 30 { 1.2 } else { 1.0 / 1.2 };
            step.iter_mut().for_each(|s| *s *= f);
            recent = 0;
        }
        if i >= burn {
            draws.push(x.clone());
        }
    }
    (draws, accepted as f64 / samples as f64)
}
