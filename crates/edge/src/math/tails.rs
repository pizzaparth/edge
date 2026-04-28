//! Dependence and extremes: copulas, tail fits, and risk measures.

use serde::Serialize;

use super::fp::{exp, ln, ln_1p, pow, sq};
use super::optimize::{minimize, minimize_scalar};
use super::random::Random;
use super::special::{log_gamma, normal_cdf, normal_inv, student_cdf, student_inv};
use super::stats::{finite, mean, ranks, sorted, sorted_quantile};

/// Ranks scaled to (0, 1), so that only the dependence between series is left.
pub fn uniforms(x: &[f64]) -> Vec<f64> {
    ranks(x).iter().map(|v| v / (x.len() + 1) as f64).collect()
}

pub fn kendall_tau(x: &[f64], y: &[f64]) -> f64 {
    let sign = |d: f64| if d > 0.0 { 1.0 } else { -f64::from(u8::from(d < 0.0)) };
    let (mut s, mut tx, mut ty) = (0.0, 0.0, 0.0);
    for i in 0..x.len() {
        for j in 0..i {
            let (a, b) = (sign(x[i] - x[j]), sign(y[i] - y[j]));
            s += a * b;
            tx += a * a;
            ty += b * b;
        }
    }
    s / f64::sqrt(tx * ty)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Family {
    Gaussian,
    Student,
    Clayton,
}

#[derive(Clone, Copy, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Copula {
    pub family: Family,
    /// Correlation, or theta for Clayton.
    pub parameter: f64,
    /// Degrees of freedom. Only the Student copula uses them.
    pub df: f64,
    pub aic: f64,
    /// Chance that one falls to an extreme low, given that the other has.
    pub lower_tail: f64,
}

/// Fit three families by maximum likelihood on ranks, best AIC first.
pub fn fit_copulas(x: &[f64], y: &[f64]) -> [Copula; 3] {
    let (u, v) = (uniforms(x), uniforms(y));
    let n = u.len() as f64;
    let (zu, zv): (Vec<f64>, Vec<f64>) =
        u.iter().zip(&v).map(|(a, b)| (normal_inv(*a), normal_inv(*b))).unzip();
    let square = zu.iter().zip(&zv).fold(0.0, |s, (a, b)| s + (a * a + b * b));
    let cross = zu.iter().zip(&zv).fold(0.0, |s, (a, b)| s + a * b);
    let gaussian = |rho: f64| {
        let d = 1.0 - rho * rho;
        -0.5 * n * ln(d) - (rho * rho * square - 2.0 * rho * cross) / (2.0 * d)
    };
    let rho = minimize_scalar(|r| -gaussian(r), -0.999, 0.999);

    let student_at = |df: f64| {
        let inverse = tabulate_student(df);
        let a: Vec<f64> = zu.iter().map(|z| inverse(*z)).collect();
        let b: Vec<f64> = zv.iter().map(|z| inverse(*z)).collect();
        let constant =
            log_gamma((df + 2.0) / 2.0) + log_gamma(df / 2.0) - 2.0 * log_gamma((df + 1.0) / 2.0);
        let margins =
            a.iter().zip(&b).fold(0.0, |s, (a, b)| s + (ln_1p(a * a / df) + ln_1p(b * b / df)));
        let value = |r: f64| {
            let d = 1.0 - r * r;
            let head = n * (constant - 0.5 * ln(d)) + (df + 1.0) / 2.0 * margins;
            a.iter().zip(&b).fold(head, |s, (a, b)| {
                let q = (a * a + b * b - 2.0 * r * a * b) / d;
                s - (df + 2.0) / 2.0 * ln_1p(q / df)
            })
        };
        let r = minimize_scalar(|p| -value(p), -0.999, 0.999);
        (r, value(r))
    };
    let df = exp(minimize_scalar(|l| -student_at(exp(l)).1, ln(2.05), ln(60.0)));
    let (r, student) = student_at(df);

    let logs: Vec<(f64, f64)> = u.iter().zip(&v).map(|(a, b)| (ln(*a), ln(*b))).collect();
    let clayton = |theta: f64| {
        logs.iter().fold(n * ln_1p(theta), |s, (a, b)| {
            s - (1.0 + theta) * (a + b)
                - (2.0 + 1.0 / theta) * ln(exp(-theta * a) + exp(-theta * b) - 1.0)
        })
    };
    let theta = minimize_scalar(|t| -clayton(t), 1e-4, 20.0);
    let reach = ((df + 1.0) * (1.0 - r) / (1.0 + r)).sqrt();
    let mut fits = [
        Copula {
            family: Family::Gaussian,
            parameter: rho,
            df: 0.0,
            aic: 2.0 - 2.0 * gaussian(rho),
            lower_tail: 0.0,
        },
        Copula {
            family: Family::Student,
            parameter: r,
            df,
            aic: 4.0 - 2.0 * student,
            lower_tail: 2.0 * student_cdf(-reach, df + 1.0),
        },
        Copula {
            family: Family::Clayton,
            parameter: theta,
            df: 0.0,
            aic: 2.0 - 2.0 * clayton(theta),
            lower_tail: pow(2.0, -1.0 / theta),
        },
    ];
    fits.sort_by(|a, b| a.aic.total_cmp(&b.aic));
    fits
}

/// Student quantiles for many normal scores: exact on a grid, with cubic interpolation between.
fn tabulate_student(df: f64) -> impl Fn(f64) -> f64 {
    const POINTS: usize = 400;
    const REACH: f64 = 5.0;
    let grid: Vec<f64> = (0..=POINTS)
        .map(|i| student_inv(normal_cdf(-REACH + 2.0 * REACH * i as f64 / POINTS as f64), df))
        .collect();
    move |score| {
        let z = (score + REACH) / (2.0 * REACH) * POINTS as f64;
        let i = (z.max(1.0) as usize).min(POINTS - 2);
        let f = z - i as f64;
        let (a, b, c, d) = (grid[i - 1], grid[i], grid[i + 1], grid[i + 2]);
        b + 0.5 * f * (c - a + f * (2.0 * a - 5.0 * b + 4.0 * c - d + f * (3.0 * (b - c) + d - a)))
    }
}

/// Draw pairs from a copula.
pub fn sample_copula(c: &Copula, n: usize, rng: &mut Random) -> (Vec<f64>, Vec<f64>) {
    (0..n)
        .map(|_| {
            if c.family == Family::Clayton {
                let u = 1.0 - rng.uniform();
                let w = 1.0 - rng.uniform();
                let t = c.parameter;
                let inner = pow(u, -t) * (pow(w, -t / (1.0 + t)) - 1.0) + 1.0;
                return (u, pow(inner, -1.0 / t));
            }
            let a = rng.normal();
            let b = c.parameter * a + (1.0 - sq(c.parameter)).sqrt() * rng.normal();
            if c.family == Family::Gaussian {
                return (normal_cdf(a), normal_cdf(b));
            }
            let s = (c.df / (2.0 * rng.gamma(c.df / 2.0))).sqrt();
            (student_cdf(a * s, c.df), student_cdf(b * s, c.df))
        })
        .unzip()
}

#[derive(Clone, Copy, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Tail {
    pub threshold: f64,
    /// Above zero means a heavy tail, and moments above 1/shape do not exist.
    pub shape: f64,
    pub scale: f64,
    /// Share of losses above the threshold.
    pub share: f64,
}

/// Fit a generalised Pareto distribution to losses above a quantile. Returns nothing when there
/// are too few large losses.
pub fn fit_tail(losses: &[f64], level: f64) -> Option<Tail> {
    let x = sorted(finite(losses));
    let threshold = sorted_quantile(&x, level);
    let excess: Vec<f64> = x.iter().filter(|v| **v > threshold).map(|v| v - threshold).collect();
    if excess.len() < 20 {
        return None;
    }
    let (shape, scale) = fit_pareto(&excess);
    Some(Tail { threshold, shape, scale, share: excess.len() as f64 / x.len() as f64 })
}

fn fit_pareto(excess: &[f64]) -> (f64, f64) {
    let m = mean(excess);
    let n = excess.len() as f64;
    let loss = |p: &[f64]| {
        let (shape, scale) = (p[0], exp(p[1]));
        let mut s = n * p[1];
        for e in excess {
            let z = e / m / scale;
            if shape.abs() < 1e-9 {
                s += z;
            } else {
                let a = 1.0 + shape * z;
                if a <= 0.0 {
                    return f64::INFINITY;
                }
                s += (1.0 + 1.0 / shape) * ln(a);
            }
        }
        s / n
    };
    let best = minimize(loss, &[0.1, 0.0], |_| 0.2, 1e-14, 800);
    (best.x[0], m * exp(best.x[1]))
}

impl Tail {
    /// Value at risk and expected shortfall, as positive losses.
    pub fn risk(&self, level: f64) -> (f64, f64) {
        let ratio = (1.0 - level) / self.share;
        let value = if self.shape.abs() < 1e-9 {
            self.threshold - self.scale * ln(ratio)
        } else {
            self.threshold + self.scale / self.shape * (pow(ratio, -self.shape) - 1.0)
        };
        let shortfall = if self.shape < 1.0 {
            (value + self.scale - self.shape * self.threshold) / (1.0 - self.shape)
        } else {
            f64::INFINITY
        };
        (value, shortfall)
    }
}

/// Hill estimator of the tail index from the largest 5% of losses. Smaller means heavier.
pub fn hill(losses: &[f64]) -> f64 {
    let mut x = sorted(losses.iter().copied().filter(|v| *v > 0.0).collect());
    x.reverse();
    let k = ((x.len() as f64 * 0.05).ceil() as usize).min(x.len().saturating_sub(1));
    k as f64 / x[..k].iter().fold(0.0, |s, v| s + ln(v / x[k]))
}

/// Historical value at risk and expected shortfall, as positive losses.
pub fn historical_risk(returns: &[f64], level: f64) -> (f64, f64) {
    let x = sorted(finite(returns));
    let k = ((x.len() as f64 * (1.0 - level)) as usize).max(1);
    (-x[k - 1], -mean(&x[..k]))
}
