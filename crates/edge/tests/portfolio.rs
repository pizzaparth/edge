//! Portfolio weights: optimality conditions, closed forms, and use of past data only.

mod common;

use edge::backtest::measure;
use edge::math::linalg::Matrix;
use edge::math::random::Random;
use edge::portfolio::allocate::{Method, allocate};
use edge::portfolio::covariance::shrunk;
use edge::portfolio::factors::{build_factors, exposure};
use edge::portfolio::optimize::*;

/// A random covariance matrix with a realistic mix of sizes, and expected returns.
fn problem(seed: u32) -> (Matrix, Vec<f64>) {
    let mut rng = Random::new(seed);
    let k = 2 + rng.below(7);
    let f: Vec<f64> = (0..k * k).map(|_| rng.normal()).collect();
    let scale: Vec<f64> = (0..k).map(|_| 0.05 + 0.3 * rng.uniform()).collect();
    let c = Matrix::from_fn(k, k, |i, j| {
        let shared = (0..k).map(|q| f[i * k + q] * f[j * k + q]).sum::<f64>() / k as f64;
        (shared + if i == j { 0.3 } else { 0.0 }) * scale[i] * scale[j]
    });
    let mean = (0..k).map(|_| 0.08 * rng.normal()).collect();
    (c, mean)
}

fn sum(x: &[f64]) -> f64 {
    x.iter().sum()
}

#[test]
fn shrinkage_matches_scikit_learn() {
    let all: serde_json::Value =
        serde_json::from_str(include_str!("fixtures/reference.json")).unwrap();
    let rows =
        |k: &str| -> Vec<Vec<f64>> { serde_json::from_value(all["shrinkage"][k].clone()).unwrap() };
    let returns = rows("returns");
    let (c, shrinkage) = shrunk(&returns.iter().map(Vec::as_slice).collect::<Vec<_>>());
    assert!((shrinkage - all["shrinkage"]["shrinkage"].as_f64().unwrap()).abs() < 1e-10);
    let want = rows("covariance").concat();
    c.data.iter().zip(want).for_each(|(a, b)| assert!((a - b).abs() < 1e-10));
}

#[test]
fn mean_variance_meets_the_optimality_conditions() {
    for seed in 1..80 {
        let (c, mean) = problem(seed);
        let k = c.rows;
        let max = f64::max(0.6, 1.2 / k as f64);
        for aversion in [1.0, 5.0, 50.0] {
            let limits = Limits { max, ..Limits::default() };
            let w = mean_variance(&c, &mean, aversion, &limits).unwrap();
            assert!((sum(&w) - 1.0).abs() < 1e-9);
            // Assets strictly inside the limits share one marginal value. Assets at zero have no
            // more, and assets at the maximum have no less.
            let cw = c.apply(&w);
            let value: Vec<f64> = (0..k).map(|i| mean[i] - aversion * cw[i]).collect();
            let inside = (0..k).filter(|&i| w[i] > 1e-7 && w[i] < max - 1e-7);
            let Some(level) = inside.clone().map(|i| value[i]).next() else { continue };
            inside.for_each(|i| assert!((value[i] - level).abs() < 1e-6, "seed {seed}"));
            for i in 0..k {
                assert!(w[i] > 1e-7 || value[i] < level + 1e-6, "seed {seed}");
                assert!(w[i] < max - 1e-7 || value[i] > level - 1e-6, "seed {seed}");
            }
        }
    }
}

#[test]
fn closed_forms() {
    for seed in 1..40 {
        let (c, mean) = problem(seed);
        let wide = Limits { min: -50.0, max: 50.0, sum: Some(1.0) };
        let x = c.solve(&vec![1.0; c.rows]).unwrap();
        for (a, b) in minimum_variance(&c, &wide).unwrap().iter().zip(&x) {
            assert!((a - b / sum(&x)).abs() < 1e-5, "seed {seed}");
        }
        for r in risk_contributions(&c, &risk_parity(&c)) {
            assert!((r - 1.0 / c.rows as f64).abs() < 1e-8);
        }
        let (w, order) = hierarchical(&c);
        assert!((sum(&w) - 1.0).abs() < 1e-10 && w.iter().all(|v| *v > 0.0));
        assert_eq!(order.iter().collect::<std::collections::HashSet<_>>().len(), c.rows);
        let curve = frontier(&c, &mean, &Limits::default(), 24).unwrap();
        assert!(curve.windows(2).all(|p| p[1].mean > p[0].mean - 1e-9));
    }
    let c = Matrix { rows: 2, cols: 2, data: vec![0.04, 0.01, 0.01, 0.09] };
    let x = c.solve(&[0.04, 0.06]).unwrap();
    let full = kelly(&c, &[0.04, 0.06], 1.0, -10.0, 10.0).unwrap();
    let half = kelly(&c, &[0.04, 0.06], 0.5, -10.0, 10.0).unwrap();
    assert!((full[0] - x[0]).abs() < 1e-6 && (half[0] / full[0] - 0.5).abs() < 1e-6);
    let calm_first = Matrix { rows: 2, cols: 2, data: vec![1.0, 0.0, 0.0, 4.0] };
    assert_eq!(hierarchical(&calm_first).0, [0.8, 0.2]);
    let impossible = Limits { max: 0.3, ..Limits::default() };
    assert!(minimum_variance(&c, &impossible).unwrap_err().to_string().contains("limits"));
}

#[test]
fn rolling_allocation() {
    let mut rng = Random::new(8);
    let series: Vec<Vec<f64>> = [0.004, 0.01, 0.02]
        .map(|s| (0..1500).map(|_| 0.0003 + s * rng.normal()).collect())
        .to_vec();
    let cut = |n: usize| series.iter().map(|s| &s[..n]).collect::<Vec<&[f64]>>();
    let vol =
        |m| measure(&allocate(&cut(1500), m, 0.0002, None).unwrap().returns[252..]).volatility;
    for method in Method::ALL {
        let full = allocate(&cut(1500), method, 0.0002, None).unwrap().returns;
        let short = allocate(&cut(900), method, 0.0002, None).unwrap().returns;
        assert_eq!(full[..900], short, "{method:?} looked ahead");
    }
    for method in [Method::Minimum, Method::Parity, Method::Hrp] {
        assert!(vol(method) < vol(Method::Equal));
    }
    let bad: Vec<f64> = (0..1500).map(|_| -0.0005 + 0.01 * rng.normal()).collect();
    let fall = |limit| {
        measure(&allocate(&[&bad], Method::Equal, 0.0, limit).unwrap().returns).max_drawdown
    };
    assert!(fall(None) < -0.2 && fall(Some(0.1)) > -0.12);
}

#[test]
fn exposure_finds_the_factor_a_strategy_is_made_of() {
    let factors = build_factors(&common::market(2, 20, 6.0));
    let mixed: Vec<f64> = factors[1].returns[320..]
        .iter()
        .enumerate()
        .map(|(i, v)| 0.7 * v + 0.0001 * edge::math::fp::sin(i as f64))
        .collect();
    let x = exposure(&mixed, &factors, 320).unwrap();
    assert_eq!(x.strongest(), "12-month trend");
    assert!((x.betas.iter().find(|b| b.name == "12-month trend").unwrap().beta - 0.7).abs() < 0.05);
    assert!(x.r2 > 0.95);
}
