//! Covariance estimates for several return series.

use crate::math::fp::sq;
use crate::math::linalg::{Matrix, dot};
use crate::math::stats::mean;

/// Ledoit-Wolf shrinkage toward equal variances and no correlation. A sample covariance matrix is
/// too confident about small differences, and optimisers bet heavily on exactly those. Returns
/// the matrix and the weight given to the simple target.
pub fn shrunk(series: &[&[f64]]) -> (Matrix, f64) {
    let k = series.len();
    let n = series[0].len() as f64;
    let x: Vec<Vec<f64>> = series
        .iter()
        .map(|s| {
            let m = mean(s);
            s.iter().map(|v| v - m).collect()
        })
        .collect();
    let sample = Matrix::from_fn(k, k, |i, j| dot(&x[i], &x[j]) / n);
    let level = (0..k).fold(0.0, |s, i| s + sample[(i, i)] / k as f64);
    let (mut delta, mut beta) = (0.0, 0.0);
    for i in 0..k {
        for j in 0..k {
            let v = sample[(i, j)];
            delta += sq(v - if i == j { level } else { 0.0 });
            let square = x[i].iter().zip(&x[j]).fold(0.0, |s, (a, b)| s + sq(a * b));
            beta += (square / n - v * v) / n;
        }
    }
    let shrinkage = if delta > 0.0 { f64::min(beta, delta) / delta } else { 0.0 };
    let covariance = Matrix::from_fn(k, k, |i, j| {
        (1.0 - shrinkage) * sample[(i, j)] + if i == j { shrinkage * level } else { 0.0 }
    });
    (covariance, shrinkage)
}
