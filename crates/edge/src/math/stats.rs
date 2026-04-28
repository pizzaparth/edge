//! Descriptive statistics. Missing values are NaN, and every function skips them.

use super::fp::sq;

pub fn finite(x: &[f64]) -> Vec<f64> {
    x.iter().copied().filter(|v| v.is_finite()).collect()
}

/// Sort numbers that contain no NaN.
pub fn sorted(mut x: Vec<f64>) -> Vec<f64> {
    x.sort_by(f64::total_cmp);
    x
}

fn present(x: &[f64]) -> impl Iterator<Item = f64> + '_ {
    x.iter().copied().filter(|v| !v.is_nan())
}

pub fn mean(x: &[f64]) -> f64 {
    let (sum, n) = present(x).fold((0.0, 0.0), |(s, n), v| (s + v, n + 1.0));
    if n > 0.0 { sum / n } else { f64::NAN }
}

pub fn variance(x: &[f64], ddof: usize) -> f64 {
    let m = mean(x);
    let (sum, n) = present(x).fold((0.0, 0usize), |(s, n), v| (s + sq(v - m), n + 1));
    if n > ddof { sum / (n - ddof) as f64 } else { f64::NAN }
}

pub fn std(x: &[f64]) -> f64 {
    variance(x, 1).sqrt()
}

#[derive(Clone, Copy, Debug)]
pub struct Moments {
    pub n: f64,
    pub mean: f64,
    pub std: f64,
    pub skew: f64,
    /// 3 for a normal variable.
    pub kurtosis: f64,
}

pub fn moments(x: &[f64]) -> Moments {
    let m = mean(x);
    let (mut n, mut m2, mut m3, mut m4) = (0.0, 0.0, 0.0, 0.0);
    for v in present(x) {
        let d = v - m;
        n += 1.0;
        m2 += d * d;
        m3 += d * d * d;
        m4 += d * d * d * d;
    }
    m2 /= n;
    let flat = m2.is_nan() || m2 <= 0.0;
    Moments {
        n,
        mean: m,
        std: (m2 * n / (n - 1.0)).sqrt(),
        skew: if flat { 0.0 } else { m3 / n / (m2 * m2.sqrt()) },
        kurtosis: if flat { 3.0 } else { m4 / n / (m2 * m2) },
    }
}

/// Positions where both series have a value.
fn pairs<'a>(x: &'a [f64], y: &'a [f64]) -> impl Iterator<Item = (f64, f64)> + Clone + 'a {
    x.iter().copied().zip(y.iter().copied()).filter(|(a, b)| !a.is_nan() && !b.is_nan())
}

/// Sums of squares and products around the means: n, xx, yy, xy.
fn comoments(x: &[f64], y: &[f64]) -> (f64, f64, f64, f64) {
    let (n, sx, sy) =
        pairs(x, y).fold((0.0, 0.0, 0.0), |(n, sx, sy), (a, b)| (n + 1.0, sx + a, sy + b));
    let (mx, my) = (sx / n, sy / n);
    pairs(x, y).fold((n, 0.0, 0.0, 0.0), |(n, xx, yy, xy), (a, b)| {
        let (a, b) = (a - mx, b - my);
        (n, xx + a * a, yy + b * b, xy + a * b)
    })
}

pub fn covariance(x: &[f64], y: &[f64]) -> f64 {
    let (n, _, _, xy) = comoments(x, y);
    if n > 1.0 { xy / (n - 1.0) } else { f64::NAN }
}

pub fn correlation(x: &[f64], y: &[f64]) -> f64 {
    let (n, xx, yy, xy) = comoments(x, y);
    if n > 1.0 && xx > 0.0 && yy > 0.0 { xy / (xx * yy).sqrt() } else { f64::NAN }
}

/// Slope and intercept of the least-squares line.
pub fn line(x: &[f64], y: &[f64]) -> (f64, f64) {
    let (_, xx, _, xy) = comoments(x, y);
    let slope = xy / xx;
    (slope, mean(y) - slope * mean(x))
}

/// Average ranks starting at 1, with ties sharing their mean rank.
pub fn ranks(x: &[f64]) -> Vec<f64> {
    let mut order: Vec<usize> = (0..x.len()).filter(|&i| !x[i].is_nan()).collect();
    order.sort_by(|&a, &b| x[a].total_cmp(&x[b]));
    let mut out = vec![f64::NAN; x.len()];
    let mut i = 0;
    while i < order.len() {
        let mut j = i;
        while j + 1 < order.len() && x[order[j + 1]] == x[order[i]] {
            j += 1;
        }
        for &k in &order[i..=j] {
            out[k] = (i + j) as f64 / 2.0 + 1.0;
        }
        i = j + 1;
    }
    out
}

pub fn spearman(x: &[f64], y: &[f64]) -> f64 {
    correlation(&ranks(x), &ranks(y))
}

/// Quantile by linear interpolation, the default in NumPy.
pub fn quantile(x: &[f64], q: f64) -> f64 {
    sorted_quantile(&sorted(finite(x)), q)
}

pub fn sorted_quantile(x: &[f64], q: f64) -> f64 {
    if x.is_empty() {
        return f64::NAN;
    }
    let h = (x.len() - 1) as f64 * q;
    let lo = h.floor() as usize;
    let hi = (lo + 1).min(x.len() - 1);
    x[lo] + (h - lo as f64) * (x[hi] - x[lo])
}

/// Bin edges and counts.
pub fn histogram(x: &[f64], bins: usize) -> (Vec<f64>, Vec<usize>) {
    let v = finite(x);
    let lo = v.iter().copied().fold(f64::INFINITY, f64::min);
    let hi = v.iter().copied().fold(f64::NEG_INFINITY, f64::max);
    if v.is_empty() {
        return (vec![0.0, 1.0], vec![0]);
    }
    let width = if hi > lo { (hi - lo) / bins as f64 } else { 1.0 };
    let mut counts = vec![0; bins];
    for value in v {
        counts[(((value - lo) / width) as usize).min(bins - 1)] += 1;
    }
    ((0..=bins).map(|i| lo + i as f64 * width).collect(), counts)
}
