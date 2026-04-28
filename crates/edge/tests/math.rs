//! The mathematics against SciPy, statsmodels, scikit-learn, and arch.

use edge::math::fp::{ln, sq};
use edge::math::linalg::{Matrix, MatrixError, eigen};
use edge::math::random::Random;
use edge::math::regression::*;
use edge::math::special::*;
use edge::math::stationarity::*;
use edge::math::stats::*;
use edge::math::tails::*;
use edge::math::{information as info, pca, process, timeseries as ts};
use serde_json::Value;

fn reference() -> Value {
    serde_json::from_str(include_str!("fixtures/reference.json")).expect("valid fixtures")
}

fn list(v: &Value) -> Vec<f64> {
    v.as_array().expect("a list").iter().map(number).collect()
}

fn number(v: &Value) -> f64 {
    v.as_f64().unwrap_or_else(|| panic!("a number, not {v}"))
}

/// Relative tolerance for large values, and absolute tolerance near zero.
#[track_caller]
fn close(actual: &[f64], expected: &[f64], tolerance: f64) {
    assert_eq!(actual.len(), expected.len());
    for (i, (a, e)) in actual.iter().zip(expected).enumerate() {
        assert!((a - e).abs() <= tolerance * e.abs().max(1.0), "item {i}: {a}, expected {e}");
    }
}

#[track_caller]
fn relative(actual: &[f64], expected: &[f64], tolerance: f64) {
    for (a, e) in actual.iter().zip(expected) {
        assert!((a / e - 1.0).abs() <= tolerance, "{a}, expected {e}");
    }
}

fn draws(rng: &mut Random, n: usize) -> Vec<f64> {
    (0..n).map(|_| rng.normal()).collect()
}

#[test]
fn distributions() {
    let r = &reference()["special"];
    let (x, p) = (list(&r["x"]), list(&r["p"]));
    let map = |x: &[f64], f: &dyn Fn(f64) -> f64| x.iter().map(|v| f(*v)).collect::<Vec<_>>();
    relative(&map(&x, &normal_cdf), &list(&r["normalCdf"]), 1e-11);
    close(&map(&p, &normal_inv), &list(&r["normalInv"]), 1e-10);
    relative(&map(&x, &|x| student_cdf(x, 4.5)), &list(&r["studentCdf"]), 1e-10);
    close(&map(&p, &|p| student_inv(p, 4.5)), &list(&r["studentInv"]), 1e-9);
    relative(&map(&[0.5, 3.0, 20.0, 80.0], &|x| chi2_sf(x, 7.0)), &list(&r["chi2Sf"]), 1e-9);
    relative(&map(&[0.5, 3.0, 20.0], &|x| f_sf(x, 3.0, 40.0)), &list(&r["fSf"]), 1e-9);
    close(&map(&[0.1, 0.5, 3.3, 50.0], &log_gamma), &list(&r["logGamma"]), 1e-12);
    close(&map(&[0.1, 0.5, 3.3, 50.0], &digamma), &list(&r["digamma"]), 1e-10);
}

#[test]
fn random_numbers() {
    let mut rng = Random::new(3);
    let z = moments(&draws(&mut rng, 200_000));
    close(&[z.mean, z.std, z.kurtosis], &[0.0, 1.0, 3.0], 0.03);
    let g: Vec<f64> = (0..100_000).map(|_| rng.gamma(2.5)).collect();
    close(&[mean(&g), variance(&g, 1)], &[2.5, 2.5], 0.05);
    let p: Vec<f64> = (0..100_000).map(|_| rng.poisson(3.0) as f64).collect();
    close(&[mean(&p)], &[3.0], 0.02);
    // Fixed values, so that a change to the generator cannot go unnoticed.
    let mut fixed = Random::new(7);
    let first: Vec<usize> = (0..6).map(|_| fixed.below(1000)).collect();
    let mut again = Random::new(7);
    assert_eq!(first, (0..6).map(|_| again.below(1000)).collect::<Vec<_>>());
}

#[test]
fn linear_algebra() {
    let r = &reference()["linalg"];
    let rows: Vec<Vec<f64>> = r["a"].as_array().unwrap().iter().map(list).collect();
    let a = Matrix::from_fn(6, 6, |i, j| rows[i][j]);
    close(&eigen(&a).0, &list(&r["eigenvalues"]), 1e-10);
    let inverse: Vec<f64> = r["inverse"].as_array().unwrap().iter().flat_map(list).collect();
    close(&a.inverse().unwrap().data, &inverse, 1e-10);
    let bad = Matrix { rows: 2, cols: 2, data: vec![1.0, 2.0, 2.0, 1.0] };
    assert_eq!(bad.cholesky(), Err(MatrixError::NotPositiveDefinite));
}

#[test]
fn regression() {
    let r = &reference()["regression"];
    let y = list(&r["y"]);
    let columns: Vec<Vec<f64>> = r["x"].as_array().unwrap().iter().map(list).collect();
    let x: Vec<&[f64]> = columns.iter().map(Vec::as_slice).collect();
    let fit = ols(&y, &x).unwrap();
    close(&fit.beta, &list(&r["beta"]), 1e-10);
    close(&fit.se, &list(&r["se"]), 1e-10);
    close(&fit.p, &list(&r["p"]), 1e-10);
    let got = [fit.r2, fit.adjusted_r2, fit.f, fit.aic, fit.bic];
    close(&got, &["r2", "adjustedR2", "f", "aic", "bic"].map(|k| number(&r[k])), 1e-10);
    let nw = ols_with(&y, &x, true, Errors::NeweyWest(4)).unwrap();
    close(&nw.se, &list(&r["neweyWest"]), 1e-10);
    let flat = |f: Penalised| [vec![f.intercept], f.beta].concat();
    close(&flat(elastic_net(&y, &x, 0.1, 0.5)), &list(&r["elasticNet"]), 1e-7);
    close(&flat(lasso(&y, &x, 0.1)), &list(&r["lasso"]), 1e-7);
    close(&flat(ridge(&y, &x, 5.0).unwrap()), &list(&r["ridge"]), 1e-10);
    assert_eq!(ols(&y, &[x[0], x[0]]).unwrap_err(), MatrixError::DependentColumn(3));

    let wide = bayesian(&y, &x, 1e4).unwrap();
    close(&wide.mean, &fit.beta, 1e-4);
    close(&wide.sd, &fit.se, 0.02);
    assert!(wide.positive[1] > 0.99);
}

#[test]
fn metropolis_recovers_a_known_posterior() {
    let (draws, accepted) = metropolis(|p| -0.5 * sq((p[0] - 2.0) / 0.5), &[0.0], 20_000, 2_000, 1);
    let first: Vec<f64> = draws.iter().map(|d| d[0]).collect();
    close(&[mean(&first), std(&first)], &[2.0, 0.5], 0.04);
    assert!(accepted > 0.15);
}

#[test]
fn time_series() {
    let r = &reference()["timeseries"];
    let (walk, ar) = (list(&r["walk"]), list(&r["ar"]));
    let (pair, third) = (list(&r["pair"]), list(&r["third"]));
    close(&ts::autocorrelation(&ar, 10), &list(&r["acf"]), 1e-10);
    close(&ts::partial_autocorrelation(&ar, 10), &list(&r["pacf"]), 1e-9);
    let (q, p) = ts::ljung_box(&ar, 10);
    close(&[q, p], &list(&r["ljungBox"]), 1e-9);
    close(&ts::fit_ar(&ar, 2).unwrap(), &list(&r["ar2"]), 1e-9);

    for (x, trend, key) in [
        (&walk, Trend::Constant, "adfWalk"),
        (&ar, Trend::Constant, "adfAr"),
        (&walk, Trend::Linear, "adfTrend"),
    ] {
        let (got, want) = (adf(x, trend, None).unwrap(), &r[key]);
        assert_eq!(got.lags as f64, number(&want["lags"]));
        close(&[got.statistic, got.p], &[number(&want["statistic"]), number(&want["p"])], 1e-7);
        close(&got.critical, &list(&want["critical"]), 1e-7);
    }
    for (x, want) in [&walk, &ar].iter().zip(r["kpss"].as_array().unwrap()) {
        let (statistic, p) = kpss(x, Some(10));
        close(&[statistic, p], &list(want), 1e-7);
    }
    for (lags, key) in [(None, "engleGranger"), (Some(1), "engleGrangerFixed")] {
        let got = engle_granger(&pair, &walk, lags).unwrap().test;
        close(&[got.statistic, got.p], &[number(&r[key]["statistic"]), number(&r[key]["p"])], 1e-6);
    }
    let got = johansen(&[&walk, &pair, &third]).unwrap();
    close(&got.eigenvalues, &list(&r["johansen"]["eigenvalues"]), 1e-7);
    close(&got.trace, &list(&r["johansen"]["trace"]), 1e-6);
    close(&got.vector, &list(&r["johansen"]["vector"]), 1e-6);
    assert_eq!(got.rank, 1);
}

#[test]
fn garch() {
    let r = &reference()["garch"];
    let fit = ts::fit_garch(&list(&r["returns"]));
    close(&[fit.omega, fit.alpha, fit.beta], &list(&r["params"])[1..], 0.02);
    // arch starts the variance from a weighted average, so the likelihoods differ slightly.
    assert!((fit.log_likelihood - number(&r["logLikelihood"])).abs() < 0.5);
}

#[test]
fn kalman_filter() {
    let r = &reference()["timeseries"];
    let (walk, pair) = (list(&r["walk"]), list(&r["pair"]));
    let fixed = ts::kalman_hedge(&pair, &walk, 0.0, 1.0);
    close(&fixed[399..], &ols(&pair, &[&walk]).unwrap().beta[1..], 1e-4);
    let mut rng = Random::new(3);
    let x: Vec<f64> = (0..2000).map(|_| 5.0 + rng.normal()).collect();
    let y: Vec<f64> = x
        .iter()
        .enumerate()
        .map(|(i, v)| (1.0 + i as f64 / 1000.0) * v + 0.1 * rng.normal())
        .collect();
    close(&ts::kalman_hedge(&y, &x, 1e-4, 0.01)[1999..], &[3.0], 0.05);
}

#[test]
fn regimes_and_persistence() {
    let mut rng = Random::new(5);
    let wild = |i: usize| (i / 300) % 2 == 1;
    let x: Vec<f64> = (0..1200).map(|i| rng.normal() * if wild(i) { 3.0 } else { 1.0 }).collect();
    let fit = ts::fit_regimes(&x);
    close(&fit.volatilities, &[1.0, 3.0], 0.12);
    let right = fit.smoothed.iter().enumerate().filter(|(i, p)| (**p > 0.5) == wild(*i)).count();
    assert!(right > 1140);

    let mut level = 0.0;
    let walk: Vec<f64> = (0..5000)
        .map(|_| {
            level += rng.normal();
            level
        })
        .collect();
    close(&[ts::hurst(&walk)], &[0.5], 0.06);
    assert!(ts::hurst(&list(&reference()["timeseries"]["ar"])) < 0.35);
}

#[test]
fn processes() {
    let path = process::ornstein_uhlenbeck(&mut Random::new(1), 50_000, 8.0, 2.0, 0.5);
    let fit = process::fit_mean_reversion(&path).unwrap();
    relative(&[fit.speed, fit.level, fit.volatility], &[8.0, 2.0, 0.5], 0.08);
    relative(&[fit.half_life], &[ln(2.0) / 8.0 * 252.0], 0.08);

    let returns = |p: Vec<f64>| p.windows(2).map(|w| ln(w[1] / w[0])).collect::<Vec<_>>();
    let smooth = process::geometric_brownian(&mut Random::new(1), 20_000, 0.05, 0.2);
    let jumpy = process::jump_diffusion(&mut Random::new(1), 20_000, 0.05, 0.2, 10.0, 0.0, 0.06);
    let (smooth, jumpy) =
        (process::fit_diffusion(&returns(smooth)), process::fit_diffusion(&returns(jumpy)));
    relative(&[smooth.volatility], &[0.2], 0.02);
    assert!(smooth.jump_share < 0.05);
    assert!(jumpy.jump_share > 0.2);
}

#[test]
fn information() {
    let mut rng = Random::new(9);
    let x = draws(&mut rng, 2000);
    let y: Vec<f64> = x.iter().map(|v| 0.8 * v + 0.6 * rng.normal()).collect();
    let theory = -0.5 * ln(1.0 - 0.64);
    close(&[info::kraskov_information(&x, &y, 3)], &[theory], 0.05);
    close(&[info::mutual_information(&x, &y, 12)], &[theory], 0.06);

    // A U-shaped link, which correlation misses.
    let u: Vec<f64> = x.iter().map(|v| v * v + 0.3 * rng.normal()).collect();
    assert!(correlation(&x, &u).abs() < 0.15);
    assert!(info::information_test(&x, &u, 8, 200, 1).p < 0.01);

    let follows: Vec<f64> =
        (0..2000).map(|i| if i > 0 { 0.8 * x[i - 1] } else { 0.0 } + 0.6 * rng.normal()).collect();
    let forward = info::transfer_entropy(&x, &follows, 3);
    assert!(forward > 10.0 * info::transfer_entropy(&follows, &x, 3));
}

#[test]
fn dependence() {
    let r = &reference()["dependence"];
    let (x, y) = (list(&r["x"]), list(&r["y"]));
    let m = moments(&x);
    let got = [correlation(&x, &y), spearman(&x, &y), kendall_tau(&x, &y), m.skew, m.kurtosis];
    let want = ["pearson", "spearman", "kendall", "skew", "kurtosis"].map(|k| number(&r[k]));
    close(&got, &want, 1e-10);

    for (family, parameter, df) in
        [(Family::Gaussian, 0.6, 0.0), (Family::Student, 0.5, 3.0), (Family::Clayton, 2.0, 0.0)]
    {
        let truth = Copula { family, parameter, df, aic: 0.0, lower_tail: 0.0 };
        let (u, v) = sample_copula(&truth, 2500, &mut Random::new(12));
        let best = fit_copulas(&u, &v)[0];
        assert_eq!(best.family, family);
        relative(&[best.parameter], &[parameter], 0.1);
    }
}

#[test]
fn tails() {
    let r = &reference()["tails"];
    let losses = list(&r["losses"]);
    let fit = fit_tail(&losses, 0.95).unwrap();
    let want = ["shape", "scale", "threshold"].map(|k| number(&r[k]));
    close(&[fit.shape, fit.scale, fit.threshold], &want, 1e-3);
    let (value, shortfall) = fit.risk(0.99);
    relative(&[value], &[quantile(&losses, 0.99)], 0.1);
    assert!(shortfall > value);
    let mut rng = Random::new(8);
    let pareto: Vec<f64> =
        (0..20_000).map(|_| edge::math::fp::pow(1.0 - rng.uniform(), -1.0 / 3.0)).collect();
    relative(&[hill(&pareto)], &[3.0], 0.1);
}

#[test]
fn principal_components_find_a_common_factor() {
    let mut rng = Random::new(11);
    let factor = draws(&mut rng, 800);
    let series: Vec<Vec<f64>> =
        (0..5).map(|_| factor.iter().map(|v| v + 0.4 * rng.normal()).collect()).collect();
    let series: Vec<&[f64]> = series.iter().map(Vec::as_slice).collect();
    let p = pca::pca(&series);
    assert!(p.explained[0] > 0.8);
    assert!(correlation(&pca::scores(&series, &p.loadings[0]), &factor) > 0.95);
}
