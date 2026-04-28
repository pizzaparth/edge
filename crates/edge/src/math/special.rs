//! Special functions and the distributions built on them.

use std::f64::consts::PI;

use super::fp::{exp, ln, ln_1p, sin};

const LANCZOS: [f64; 8] = [
    676.520_368_121_885_1,
    -1_259.139_216_722_402_8,
    771.323_428_777_653_1,
    -176.615_029_162_140_6,
    12.507_343_278_686_905,
    -0.138_571_095_265_720_12,
    9.984_369_578_019_572e-6,
    1.505_632_735_149_311_6e-7,
];

pub fn log_gamma(x: f64) -> f64 {
    if x < 0.5 {
        return ln(PI / sin(PI * x).abs()) - log_gamma(1.0 - x);
    }
    let x = x - 1.0;
    let t = x + 7.5;
    let a = LANCZOS
        .iter()
        .enumerate()
        .fold(0.999_999_999_999_809_9, |a, (i, c)| a + c / (x + i as f64 + 1.0));
    0.5 * ln(2.0 * PI) + (x + 0.5) * ln(t) - t + ln(a)
}

/// Regularised lower incomplete gamma function P(a, x).
pub fn gamma_p(a: f64, x: f64) -> f64 {
    if x <= 0.0 {
        return 0.0;
    }
    if x >= a + 1.0 {
        return 1.0 - gamma_front(a, x) * gamma_fraction(a, x);
    }
    let mut term = 1.0 / a;
    let mut sum = term;
    for n in 1..1000 {
        term *= x / (a + f64::from(n));
        sum += term;
        if term.abs() < sum.abs() * 1e-16 {
            break;
        }
    }
    sum * gamma_front(a, x)
}

/// Regularised upper incomplete gamma function Q(a, x), accurate in the far tail.
pub fn gamma_q(a: f64, x: f64) -> f64 {
    if x < a + 1.0 { 1.0 - gamma_p(a, x) } else { gamma_front(a, x) * gamma_fraction(a, x) }
}

fn gamma_front(a: f64, x: f64) -> f64 {
    exp(-x + a * ln(x) - log_gamma(a))
}

const TINY: f64 = 1e-300;

fn nonzero(v: f64) -> f64 {
    if v.abs() < TINY { TINY } else { v }
}

fn gamma_fraction(a: f64, x: f64) -> f64 {
    let mut b = x + 1.0 - a;
    let mut c = 1.0 / TINY;
    let mut d = 1.0 / b;
    let mut h = d;
    for i in 1..1000 {
        let i = f64::from(i);
        let an = -i * (i - a);
        b += 2.0;
        d = 1.0 / nonzero(an * d + b);
        c = nonzero(b + an / c);
        let delta = d * c;
        h *= delta;
        if (delta - 1.0).abs() < 1e-16 {
            break;
        }
    }
    h
}

/// Regularised incomplete beta function, by continued fraction.
pub fn beta_inc(a: f64, b: f64, x: f64) -> f64 {
    if x <= 0.0 {
        return 0.0;
    }
    if x >= 1.0 {
        return 1.0;
    }
    let front = exp(log_gamma(a + b) - log_gamma(a) - log_gamma(b) + a * ln(x) + b * ln_1p(-x));
    if x < (a + 1.0) / (a + b + 2.0) {
        front * beta_fraction(a, b, x) / a
    } else {
        1.0 - front * beta_fraction(b, a, 1.0 - x) / b
    }
}

fn beta_fraction(a: f64, b: f64, x: f64) -> f64 {
    let mut c = 1.0;
    let mut d = 1.0 / nonzero(1.0 - (a + b) * x / (a + 1.0));
    let mut h = d;
    for m in 1..1000 {
        let m = f64::from(m);
        let m2 = 2.0 * m;
        let even = m * (b - m) * x / ((a - 1.0 + m2) * (a + m2));
        d = 1.0 / nonzero(1.0 + even * d);
        c = nonzero(1.0 + even / c);
        h *= d * c;
        let odd = -(a + m) * (a + b + m) * x / ((a + m2) * (a + 1.0 + m2));
        d = 1.0 / nonzero(1.0 + odd * d);
        c = nonzero(1.0 + odd / c);
        let delta = d * c;
        h *= delta;
        if (delta - 1.0).abs() < 1e-16 {
            break;
        }
    }
    h
}

pub fn normal_pdf(x: f64) -> f64 {
    exp(-0.5 * x * x) / (2.0 * PI).sqrt()
}

/// Normal distribution function. Uses the tail form on the left, so small values stay exact.
pub fn normal_cdf(x: f64) -> f64 {
    if x.is_nan() {
        return f64::NAN;
    }
    let half = 0.5 * x * x;
    if x < 0.0 { 0.5 * gamma_q(0.5, half) } else { 0.5 + 0.5 * gamma_p(0.5, half) }
}

/// Inverse normal distribution function: Acklam's approximation, then two Halley steps.
pub fn normal_inv(p: f64) -> f64 {
    if !(p > 0.0 && p < 1.0) {
        return if p == 0.0 {
            f64::NEG_INFINITY
        } else if p == 1.0 {
            f64::INFINITY
        } else {
            f64::NAN
        };
    }
    if p > 0.5 {
        return -normal_inv(1.0 - p);
    }
    let polynomial = |c: &[f64], x: f64| c.iter().fold(0.0, |s, c| s * x + c);
    let mut x = if p < 0.02425 {
        let q = (-2.0 * ln(p)).sqrt();
        polynomial(
            &[
                -7.784894002430293e-3,
                -0.3223964580411365,
                -2.400758277161838,
                -2.549732539343734,
                4.374664141464968,
                2.938163982698783,
            ],
            q,
        ) / polynomial(
            &[7.784695709041462e-3, 0.3224671290700398, 2.445134137142996, 3.754408661907416, 1.0],
            q,
        )
    } else {
        let q = p - 0.5;
        let r = q * q;
        q * polynomial(
            &[
                -39.69683028665376,
                220.9460984245205,
                -275.9285104469687,
                138.357751867269,
                -30.66479806614716,
                2.506628277459239,
            ],
            r,
        ) / polynomial(
            &[
                -54.47609879822406,
                161.5858368580409,
                -155.6989798598866,
                66.80131188771972,
                -13.28068155288572,
                1.0,
            ],
            r,
        )
    };
    for _ in 0..2 {
        let u = (normal_cdf(x) - p) / normal_pdf(x);
        x -= u / (1.0 + x * u / 2.0);
    }
    x
}

pub fn student_cdf(t: f64, df: f64) -> f64 {
    let tail = 0.5 * beta_inc(df / 2.0, 0.5, df / (df + t * t));
    if t > 0.0 { 1.0 - tail } else { tail }
}

pub fn student_inv(p: f64, df: f64) -> f64 {
    if p == 0.5 {
        return 0.0;
    }
    if p > 0.5 {
        return -student_inv(1.0 - p, df);
    }
    let mut lo = -1.0;
    while student_cdf(lo, df) > p {
        lo *= 2.0;
    }
    let mut hi = 0.0;
    for _ in 0..200 {
        if hi - lo <= 1e-14 * f64::abs(lo) {
            break;
        }
        let mid = (lo + hi) / 2.0;
        if student_cdf(mid, df) < p {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    (lo + hi) / 2.0
}

/// Two-sided p-value of a t statistic.
pub fn student_p(t: f64, df: f64) -> f64 {
    2.0 * student_cdf(-t.abs(), df)
}

/// Upper tail of the chi-squared distribution.
pub fn chi2_sf(x: f64, df: f64) -> f64 {
    if x <= 0.0 { 1.0 } else { gamma_q(df / 2.0, x / 2.0) }
}

/// Upper tail of the F distribution.
pub fn f_sf(f: f64, d1: f64, d2: f64) -> f64 {
    if f <= 0.0 { 1.0 } else { beta_inc(d2 / 2.0, d1 / 2.0, d2 / (d2 + d1 * f)) }
}

pub fn digamma(x: f64) -> f64 {
    let mut x = x;
    let mut shift = 0.0;
    while x < 10.0 {
        shift -= 1.0 / x;
        x += 1.0;
    }
    let r = 1.0 / (x * x);
    let series =
        r * (1.0 / 12.0 - r * (1.0 / 120.0 - r * (1.0 / 252.0 - r * (1.0 / 240.0 - r / 132.0))));
    shift + ln(x) - 0.5 / x - series
}
