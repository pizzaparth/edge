//! Scans for links between variables: pairs, lead and lag, features, and factor premiums.
//!
//! `to` is the first day that a scan may not use. Pass the start of the locked period.

use serde::Serialize;

use super::symbolic::{Formula, SymbolicOptions, regress};
use crate::backtest::{Metrics, Targets, measure, simulate};
use crate::data::Panel;
use crate::lang::{Spec, compile_or_explain};
use crate::math::fp::ln;
use crate::math::information::information_test;
use crate::math::pca::{Pca, pca};
use crate::math::process::fit_mean_reversion;
use crate::math::regression::complete_rows;
use crate::math::special::student_p;
use crate::math::stationarity::engle_granger;
use crate::math::stats::{correlation, line, mean, spearman, std};
use crate::validity::overfit::false_discovery;
use crate::{Error, Result};

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Pair {
    pub a: String,
    pub b: String,
    pub hedge: f64,
    pub p: f64,
    /// p-value after allowing for the number of pairs tested.
    pub adjusted: f64,
    /// Days for half of a gap to close.
    pub half_life: f64,
    pub correlation: f64,
}

/// Test every pair within an asset class for a stable long-run relationship.
pub fn scan_pairs(panel: &Panel, to: usize) -> Vec<Pair> {
    let n = panel.assets.len();
    let logs: Vec<Vec<f64>> =
        (0..n).map(|a| panel.prices(a)[..to].iter().map(|v| ln(*v)).collect()).collect();
    let returns = panel.returns();
    let mut out = vec![];
    for i in 0..n {
        for j in i + 1..n {
            if panel.assets[i].class != panel.assets[j].class {
                continue;
            }
            let rows = complete_rows(&[&logs[i], &logs[j]]);
            if rows[0].len() < 500 {
                continue;
            }
            let Ok(test) = engle_granger(&rows[0], &rows[1], Some(5)) else { continue };
            let half_life =
                fit_mean_reversion(&test.residuals).map_or(f64::INFINITY, |f| f.half_life);
            out.push(Pair {
                a: panel.assets[i].symbol.clone(),
                b: panel.assets[j].symbol.clone(),
                hedge: test.hedge,
                p: test.test.p,
                adjusted: 1.0,
                half_life,
                correlation: correlation(&returns[i][..to], &returns[j][..to]),
            });
        }
    }
    let adjusted = false_discovery(&out.iter().map(|o| o.p).collect::<Vec<_>>());
    out.iter_mut().zip(adjusted).for_each(|(o, p)| o.adjusted = p);
    out.sort_by(|a, b| a.p.total_cmp(&b.p));
    out
}

#[derive(Clone, Debug, Serialize)]
pub struct PairTrade {
    pub returns: Vec<f64>,
    /// How far the spread is from its recent average, in standard deviations.
    pub zscore: Vec<f64>,
    /// First day on which it could trade.
    pub start: usize,
    pub metrics: Metrics,
}

/// Trade a pair: enter when the spread is two deviations from its average, and leave at half of
/// one. The hedge ratio and the average use only the year that ends on each day.
pub fn trade_pair(dataset: &Panel, a: &str, b: &str) -> Result<PairTrade> {
    const WINDOW: usize = 252;
    pair_with_window(dataset, a, b, WINDOW)
}

pub fn pair_with_window(dataset: &Panel, a: &str, b: &str, window: usize) -> Result<PairTrade> {
    const ENTER: f64 = 2.0;
    const LEAVE: f64 = 0.5;
    let panel = dataset.select(|x| x.symbol == a || x.symbol == b);
    if panel.assets.len() != 2 {
        return Err(Error::new(format!("Cannot find both {a} and {b}.")));
    }
    let t = panel.days.len();
    if t <= window {
        return Err(Error::new("There is too little data to trade this pair."));
    }
    let first = usize::from(panel.assets[0].symbol != a);
    let logs = |i: usize| panel.prices(i).iter().map(|v| ln(*v)).collect::<Vec<f64>>();
    let (y, x) = (logs(first), logs(1 - first));
    let mut zscore = vec![f64::NAN; t];
    let mut targets = Targets { weights: vec![0.0; 2 * t], rebalance: vec![false; t], first: t };
    let mut side = 0.0;
    for d in window..t {
        let (yw, xw) = (&y[d + 1 - window..=d], &x[d + 1 - window..=d]);
        if yw.iter().chain(xw).any(|v| v.is_nan()) {
            continue;
        }
        let hedge = f64::max(0.0, line(xw, yw).0);
        let spread: Vec<f64> = yw.iter().zip(xw).map(|(y, x)| y - hedge * x).collect();
        let z = (spread[window - 1] - mean(&spread)) / std(&spread);
        zscore[d] = z;
        let before = side;
        if side == 0.0 && z.abs() > ENTER {
            side = -z.signum();
        } else if side != 0.0 && side * z > -LEAVE {
            side = 0.0;
        }
        if side == before {
            continue;
        }
        targets.rebalance[d] = true;
        targets.first = targets.first.min(d);
        targets.weights[first * t + d] = side / (1.0 + hedge);
        targets.weights[(1 - first) * t + d] = -side * hedge / (1.0 + hedge);
    }
    let run = simulate::run(&targets, &panel.market(), &Spec::default());
    let metrics = measure(&run.net[window..]);
    Ok(PairTrade { returns: run.net, zscore, start: window, metrics })
}

#[derive(Clone, Debug, Serialize)]
pub struct LeadLag {
    pub leader: String,
    pub follower: String,
    /// Correlation between the leader today and the follower tomorrow.
    pub correlation: f64,
    pub p: f64,
    pub adjusted: f64,
}

/// Does the move of one asset today say something about another tomorrow?
pub fn lead_lag(panel: &Panel, to: usize) -> Vec<LeadLag> {
    let returns = panel.returns();
    let mut out = vec![];
    for (i, x) in returns.iter().enumerate() {
        for (j, y) in returns.iter().enumerate().filter(|(j, _)| *j != i) {
            let rows = complete_rows(&[&x[..to - 1], &y[1..to]]);
            let n = rows[0].len() as f64;
            let c = correlation(&rows[0], &rows[1]);
            if n < 250.0 || c.is_nan() {
                continue;
            }
            out.push(LeadLag {
                leader: panel.assets[i].symbol.clone(),
                follower: panel.assets[j].symbol.clone(),
                correlation: c,
                p: student_p(c * ((n - 2.0) / (1.0 - c * c)).sqrt(), n - 2.0),
                adjusted: 1.0,
            });
        }
    }
    let adjusted = false_discovery(&out.iter().map(|o| o.p).collect::<Vec<_>>());
    out.iter_mut().zip(adjusted).for_each(|(o, p)| o.adjusted = p);
    out.sort_by(|a, b| a.p.total_cmp(&b.p));
    out
}

/// Key, name, and signal of each standard feature.
const FEATURES: [(&str, &str, &str); 8] = [
    ("ret5", "1-week return", "returns(close, 5) / std(returns(close), 63)"),
    ("ret21", "1-month return", "returns(close, 21) / std(returns(close), 63)"),
    ("ret126", "6-month return", "returns(close, 126) / std(returns(close), 63)"),
    ("ret252", "12-month return", "returns(close, 252) / std(returns(close), 63)"),
    ("high", "Distance from 1-year high", "close / highest(close, 252) - 1"),
    (
        "vol",
        "Volatility against its year",
        "std(returns(close), 21) / std(returns(close), 252) - 1",
    ),
    ("gap", "Gap to the average asset", "zscore(returns(close, 21))"),
    ("season", "Same month last year", "returns(lag(close, 231), 21)"),
];

/// Days between samples, which is also the horizon of the prediction.
const MONTH: usize = 21;
/// By this day every feature has a value.
const FIRST: usize = 273;

fn evaluate(panel: &Panel, signal: &str) -> Vec<f64> {
    let program = compile_or_explain(&format!("signal {signal}"), &panel.schema());
    program.expect("built-in signals are valid").evaluate(panel)
}

/// Features, and the return of the month that starts one day later. Samples do not overlap.
fn monthly_sample(panel: &Panel, to: usize) -> (Vec<Vec<f64>>, Vec<f64>) {
    let t = panel.days.len();
    let future = evaluate(panel, "returns(close, 21) / std(returns(close), 63)");
    let signals: Vec<Vec<f64>> = FEATURES.iter().map(|f| evaluate(panel, f.2)).collect();
    let mut columns = vec![vec![]; signals.len()];
    let mut y = vec![];
    for d in (FIRST..to.saturating_sub(1 + MONTH)).step_by(MONTH) {
        for a in 0..panel.assets.len() {
            let target = future[a * t + d + 1 + MONTH];
            let x: Vec<f64> = signals.iter().map(|s| s[a * t + d]).collect();
            if target.is_finite() && x.iter().all(|v| v.is_finite()) {
                y.push(target);
                columns.iter_mut().zip(x).for_each(|(c, v)| c.push(v));
            }
        }
    }
    (columns, y)
}

#[derive(Clone, Debug, Serialize)]
pub struct Feature {
    pub key: &'static str,
    pub name: &'static str,
    /// Rank correlation with the return of the next month.
    pub rank: f64,
    /// Mutual information beyond what shifted data gives, in nats.
    pub information: f64,
    pub p: f64,
    pub adjusted: f64,
    /// A link that a straight line would miss.
    pub nonlinear: bool,
}

pub fn scan_features(panel: &Panel, to: usize) -> Vec<Feature> {
    let (columns, y) = monthly_sample(panel, to);
    let mut out: Vec<Feature> = FEATURES
        .iter()
        .zip(&columns)
        .map(|(f, x)| {
            let test = information_test(x, &y, 6, 200, 7);
            Feature {
                key: f.0,
                name: f.1,
                rank: spearman(x, &y),
                information: test.excess,
                p: test.p,
                adjusted: 1.0,
                nonlinear: false,
            }
        })
        .collect();
    let adjusted = false_discovery(&out.iter().map(|o| o.p).collect::<Vec<_>>());
    for (o, p) in out.iter_mut().zip(adjusted) {
        o.adjusted = p;
        o.nonlinear = p < 0.1 && o.rank.abs() * (y.len() as f64).sqrt() < 2.0;
    }
    out.sort_by(|a, b| a.p.total_cmp(&b.p).then(b.information.total_cmp(&a.information)));
    out
}

/// Look for a formula that predicts next month's return from the standard features.
pub fn discover_formula(panel: &Panel, to: usize, options: SymbolicOptions) -> Vec<Formula> {
    let (columns, y) = monthly_sample(panel, to);
    let named: Vec<(&str, Vec<f64>)> = FEATURES.iter().map(|f| f.0).zip(columns).collect();
    regress(&named, &y, &SymbolicOptions { gap: panel.assets.len(), ..options })
}

#[derive(Clone, Debug, Serialize)]
pub struct Premium {
    pub name: &'static str,
    /// Average monthly reward for one standard deviation more of the feature.
    pub premium: f64,
    pub t: f64,
}

#[derive(Clone, Debug, Serialize)]
pub struct FactorModel {
    pub components: Pca,
    pub symbols: Vec<String>,
    /// Rewards by Fama and MacBeth's method: one regression across assets each month.
    pub premiums: Vec<Premium>,
}

pub fn factor_model(panel: &Panel, to: usize) -> FactorModel {
    let t = panel.days.len();
    let returns = panel.returns();
    let series: Vec<&[f64]> = returns.iter().map(|r| &r[1..to]).collect();
    let future = evaluate(panel, "returns(close, 21)");
    let premiums = FEATURES
        .iter()
        .map(|&(_, name, signal)| {
            let x = evaluate(panel, &format!("zscore({signal})"));
            let slopes: Vec<f64> = (FIRST..to.saturating_sub(1 + MONTH))
                .step_by(MONTH)
                .filter_map(|d| {
                    let (u, v): (Vec<f64>, Vec<f64>) = (0..panel.assets.len())
                        .map(|a| (x[a * t + d], future[a * t + d + 1 + MONTH]))
                        .filter(|(u, v)| u.is_finite() && v.is_finite())
                        .unzip();
                    (u.len() >= 5 && std(&u) > 1e-9).then(|| line(&u, &v).0)
                })
                .collect();
            let premium = mean(&slopes);
            Premium { name, premium, t: premium / std(&slopes) * (slopes.len() as f64).sqrt() }
        })
        .collect();
    let symbols = panel.assets.iter().map(|a| a.symbol.clone()).collect();
    FactorModel { components: pca(&series), symbols, premiums }
}
