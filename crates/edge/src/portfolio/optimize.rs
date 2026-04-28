//! Portfolio weights from a covariance matrix and, for some methods, expected returns.

use serde::Serialize;

use crate::math::fp::{pow, sq};
use crate::math::linalg::{Matrix, dot, eigen};
use crate::{Error, Result};

#[derive(Clone, Copy, Debug)]
pub struct Limits {
    /// Smallest and largest weight of one asset.
    pub min: f64,
    pub max: f64,
    /// Required sum of the weights, if there is one.
    pub sum: Option<f64>,
}

impl Default for Limits {
    fn default() -> Limits {
        Limits { min: 0.0, max: 1.0, sum: Some(1.0) }
    }
}

/// The closest point that satisfies the limits. With a fixed sum, a single shift applied to every
/// weight solves it, and the right shift is found by bisection.
fn project(v: &[f64], l: &Limits) -> Vec<f64> {
    let clip = |shift: f64| v.iter().map(move |x| (x - shift).clamp(l.min, l.max));
    let Some(sum) = l.sum else { return clip(0.0).collect() };
    let mut lo = v.iter().copied().fold(f64::INFINITY, f64::min) - l.max;
    let mut hi = v.iter().copied().fold(f64::NEG_INFINITY, f64::max) - l.min;
    for _ in 0..100 {
        let mid = (lo + hi) / 2.0;
        if clip(mid).sum::<f64>() > sum {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    clip((lo + hi) / 2.0).collect()
}

/// Maximise `mean'w - aversion / 2 * w'Cw` under the limits, by accelerated projected gradient.
pub fn mean_variance(c: &Matrix, mean: &[f64], aversion: f64, limits: &Limits) -> Result<Vec<f64>> {
    let k = c.rows;
    if let Some(sum) = limits.sum {
        let (low, high) = (k as f64 * limits.min, k as f64 * limits.max);
        if sum > high + 1e-12 || sum < low - 1e-12 {
            return Err(Error::new("No portfolio satisfies these limits."));
        }
    }
    let top = eigen(c).0[0] * aversion;
    let step = if top > 0.0 { 1.0 / top } else { 1.0 };
    let mut w = project(&vec![limits.sum.unwrap_or(0.0) / k as f64; k], limits);
    let mut y = w.clone();
    let mut momentum = 1.0;
    for i in 0..20_000 {
        let slope = c.apply(&y);
        let moved: Vec<f64> =
            (0..k).map(|j| y[j] - step * (aversion * slope[j] - mean[j])).collect();
        let next = project(&moved, limits);
        let change = next.iter().zip(&w).fold(0.0, |m, (a, b)| f64::max(m, (a - b).abs()));
        let uphill = (0..k).fold(0.0, |s, j| s + (y[j] - next[j]) * (next[j] - w[j]));
        // Drop the accumulated speed when it points the wrong way.
        let (m, push) = if uphill > 0.0 {
            (1.0, 0.0)
        } else {
            let m = (1.0 + f64::sqrt(1.0 + 4.0 * momentum * momentum)) / 2.0;
            (m, (momentum - 1.0) / m)
        };
        y = next.iter().zip(&w).map(|(v, w)| v + push * (v - w)).collect();
        momentum = m;
        w = next;
        if change < 1e-13 && i > 10 {
            break;
        }
    }
    Ok(w)
}

pub fn minimum_variance(c: &Matrix, limits: &Limits) -> Result<Vec<f64>> {
    mean_variance(c, &vec![0.0; c.rows], 1.0, limits)
}

#[derive(Clone, Debug, Serialize)]
pub struct FrontierPoint {
    pub weights: Vec<f64>,
    pub mean: f64,
    pub volatility: f64,
}

/// The best trade-offs between risk and expected return, from cautious to bold.
pub fn frontier(
    c: &Matrix,
    mean: &[f64],
    limits: &Limits,
    points: usize,
) -> Result<Vec<FrontierPoint>> {
    let scale = eigen(c).0[0];
    let reach = mean.iter().fold(0.0, |m, v| f64::max(m, v.abs()));
    let base = if reach > 0.0 { reach / scale } else { 1.0 / scale };
    (0..points)
        .map(|i| {
            let aversion = base * pow(10.0, 3.5 - 5.0 * i as f64 / (points - 1) as f64);
            let weights = mean_variance(c, mean, aversion, limits)?;
            let volatility = dot(&weights, &c.apply(&weights)).sqrt();
            Ok(FrontierPoint { mean: dot(&weights, mean), volatility, weights })
        })
        .collect()
}

pub fn maximum_sharpe(c: &Matrix, mean: &[f64], limits: &Limits) -> Result<Vec<f64>> {
    let ratio = |p: &FrontierPoint| p.mean / p.volatility;
    let best = frontier(c, mean, limits, 60)?
        .into_iter()
        .reduce(|a, b| if ratio(&b) > ratio(&a) { b } else { a });
    Ok(best.expect("the frontier has points").weights)
}

/// Weights under which every asset adds the same amount of risk. Coordinate descent (Spinu).
pub fn risk_parity(c: &Matrix) -> Vec<f64> {
    let k = c.rows;
    let mut x: Vec<f64> = (0..k).map(|i| 1.0 / c[(i, i)].sqrt()).collect();
    for _ in 0..1000 {
        let mut change = 0.0;
        for i in 0..k {
            let others = (0..k).filter(|j| *j != i).fold(0.0, |s, j| s + c[(i, j)] * x[j]);
            let v = c[(i, i)];
            let next = (-others + (others * others + 4.0 * v / k as f64).sqrt()) / (2.0 * v);
            change = f64::max(change, (next / x[i] - 1.0).abs());
            x[i] = next;
        }
        if change < 1e-13 {
            break;
        }
    }
    normalised(x)
}

fn normalised(x: Vec<f64>) -> Vec<f64> {
    let sum: f64 = x.iter().sum();
    x.into_iter().map(|v| v / sum).collect()
}

/// Share of the total risk that each position adds.
pub fn risk_contributions(c: &Matrix, w: &[f64]) -> Vec<f64> {
    let cw = c.apply(w);
    let total = dot(w, &cw);
    w.iter().zip(&cw).map(|(w, r)| w * r / total).collect()
}

/// Kelly weights maximise long-run growth. Estimated returns are uncertain, so a fraction of the
/// full bet is standard. Half keeps three quarters of the growth at half the risk.
pub fn kelly(c: &Matrix, mean: &[f64], fraction: f64, min: f64, max: f64) -> Result<Vec<f64>> {
    mean_variance(c, mean, 1.0 / fraction, &Limits { min, max, sum: None })
}

/// Hierarchical risk parity (Lopez de Prado). Groups similar assets, then splits risk between the
/// groups. It never inverts the covariance matrix, so it stays stable with many similar assets.
/// Returns the weights, and the order that places similar assets next to each other.
pub fn hierarchical(c: &Matrix) -> (Vec<f64>, Vec<usize>) {
    let k = c.rows;
    let distance = |i: usize, j: usize| {
        let r = c[(i, j)] / (c[(i, i)] * c[(j, j)]).sqrt();
        f64::max(0.0, (1.0 - r) / 2.0).sqrt()
    };
    let gap = Matrix::from_fn(k, k, |i, j| {
        (0..k).fold(0.0, |s, q| s + sq(distance(i, q) - distance(j, q))).sqrt()
    });
    let mut clusters: Vec<Vec<usize>> = (0..k).map(|i| vec![i]).collect();
    while clusters.len() > 1 {
        let mut nearest = (f64::INFINITY, 0, 1);
        for i in 0..clusters.len() {
            for j in i + 1..clusters.len() {
                for (&a, &b) in
                    clusters[i].iter().flat_map(|a| clusters[j].iter().map(move |b| (a, b)))
                {
                    if gap[(a, b)] < nearest.0 {
                        nearest = (gap[(a, b)], i, j);
                    }
                }
            }
        }
        let second = clusters.remove(nearest.2);
        let mut joined = clusters.remove(nearest.1);
        joined.extend(second);
        clusters.push(joined);
    }
    let order = clusters.swap_remove(0);
    let mut w = vec![1.0; k];
    divide(c, &order, &mut w);
    (w, order)
}

/// Split the weight of a group between its two halves, in favour of the calmer one.
fn divide(c: &Matrix, items: &[usize], w: &mut [f64]) {
    if items.len() < 2 {
        return;
    }
    let variance = |items: &[usize]| {
        let share = normalised(items.iter().map(|&i| 1.0 / c[(i, i)]).collect());
        let mut v = 0.0;
        for (a, x) in items.iter().zip(&share) {
            for (b, y) in items.iter().zip(&share) {
                v += x * y * c[(*a, *b)];
            }
        }
        v
    };
    let (left, right) = items.split_at(items.len() / 2);
    let (a, b) = (variance(left), variance(right));
    left.iter().for_each(|&i| w[i] *= b / (a + b));
    right.iter().for_each(|&i| w[i] *= a / (a + b));
    divide(c, left, w);
    divide(c, right, w);
}
