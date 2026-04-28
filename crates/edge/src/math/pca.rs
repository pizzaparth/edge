//! Principal component analysis of several series, each scaled to the same spread.

use serde::Serialize;

use super::linalg::{Matrix, eigen};
use super::stats::{correlation, mean, std};

#[derive(Clone, Debug, Serialize)]
pub struct Pca {
    /// Share of variance explained by each component, largest first.
    pub explained: Vec<f64>,
    /// One loading per input series, for each component.
    pub loadings: Vec<Vec<f64>>,
}

/// Correlations between all pairs. Pairs without enough data count as unrelated.
pub fn correlation_matrix(series: &[&[f64]]) -> Matrix {
    let k = series.len();
    let mut c = Matrix::identity(k);
    for i in 0..k {
        for j in i + 1..k {
            let r = correlation(series[i], series[j]);
            let r = if r.is_nan() { 0.0 } else { r };
            c[(i, j)] = r;
            c[(j, i)] = r;
        }
    }
    c
}

pub fn pca(series: &[&[f64]]) -> Pca {
    let (values, loadings) = eigen(&correlation_matrix(series));
    let total = values.iter().fold(0.0, |s, v| s + v);
    Pca { explained: values.iter().map(|v| v / total).collect(), loadings }
}

/// Value of one component on each day.
pub fn scores(series: &[&[f64]], loadings: &[f64]) -> Vec<f64> {
    let scale: Vec<(f64, f64)> = series.iter().map(|s| (mean(s), std(s))).collect();
    (0..series[0].len())
        .map(|t| {
            series.iter().zip(&scale).zip(loadings).fold(0.0, |s, ((x, (m, sd)), w)| {
                if x[t].is_nan() { s } else { s + w * (x[t] - m) / sd }
            })
        })
        .collect()
}
