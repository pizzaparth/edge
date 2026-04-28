//! Turns signal values into target weights. Each target uses data up to the close of its own day.

use crate::data::{Panel, date};
use crate::lang::{Rebalance, Spec, Weights};

/// Days of returns used to estimate portfolio volatility.
pub const RISK_WINDOW: usize = 63;

pub struct Targets {
    /// Weight per asset and day. Only the rows of rebalance days have meaning.
    pub weights: Vec<f64>,
    /// Days on which new targets are set.
    pub rebalance: Vec<bool>,
    /// First day with a target, or the number of days if there is none.
    pub first: usize,
}

/// The first trading day of each week or month, which is known without looking ahead.
pub fn rebalance_days(days: &[i32], rule: Rebalance) -> Vec<bool> {
    let period = |day: i32| match rule {
        Rebalance::Daily => day,
        // Weeks start on Monday.
        Rebalance::Weekly => (day + 3).div_euclid(7),
        Rebalance::Monthly => {
            let (year, month, _) = date::civil(day);
            year * 12 + month as i32
        }
    };
    let mut last = None;
    days.iter().map(|&d| last.replace(period(d)) != Some(period(d))).collect()
}

/// Close-to-close returns for all assets, with zero where a price is missing.
pub fn daily_returns(close: &[f64], days: usize) -> Vec<f64> {
    let mut out = vec![0.0; close.len()];
    for (prices, out) in close.chunks_exact(days).zip(out.chunks_exact_mut(days)) {
        for d in 1..days {
            let r = prices[d] / prices[d - 1] - 1.0;
            out[d] = if r.is_nan() { 0.0 } else { r };
        }
    }
    out
}

pub fn build(signal: &[f64], panel: &Panel, spec: &Spec) -> Targets {
    build_with(signal, panel, &daily_returns(panel.close(), panel.days.len()), spec)
}

/// The same, with daily returns that were worked out before.
pub fn build_with(signal: &[f64], panel: &Panel, returns: &[f64], spec: &Spec) -> Targets {
    let days = panel.days.len();
    let assets = panel.assets.len();
    let close = panel.close();
    let mut rebalance = rebalance_days(&panel.days, spec.rebalance);
    let mut weights = vec![0.0; signal.len()];
    let mut row = vec![0.0; assets];
    let mut first = days;
    for d in 0..days {
        if !rebalance[d] {
            continue;
        }
        let mut live = 0;
        for a in 0..assets {
            let i = a * days + d;
            let usable = signal[i].is_finite() && !close[i].is_nan();
            row[a] = if usable { signal[i] } else { f64::NAN };
            live += usize::from(usable);
        }
        if live == 0 {
            // Before the first signal there is nothing to hold. Later, no signal means no position.
            if first == days {
                rebalance[d] = false;
            }
            continue;
        }
        shape(&mut row, live, spec);
        if let Some(aim) = spec.volatility {
            if d < RISK_WINDOW {
                if first == days {
                    rebalance[d] = false;
                }
                continue;
            }
            let risk = portfolio_risk(&row, returns, days, d);
            let scale = if risk > 0.0 { aim / risk } else { 0.0 };
            row.iter_mut().for_each(|w| *w *= scale);
        }
        let mut gross = 0.0;
        for w in &mut row {
            *w = w.clamp(-spec.max_weight, spec.max_weight);
            gross += w.abs();
        }
        let shrink = if gross > spec.leverage { spec.leverage / gross } else { 1.0 };
        for a in 0..assets {
            weights[a * days + d] = row[a] * shrink;
        }
        if gross > 0.0 && first == days {
            first = d;
        }
    }
    Targets { weights, rebalance, first }
}

/// Replace raw signal values with weights whose absolute values sum to the leverage limit.
fn shape(row: &mut [f64], live: usize, spec: &Spec) {
    match spec.weights {
        Weights::Proportional => {}
        Weights::Equal => {
            for w in row.iter_mut() {
                *w = if *w > 0.0 {
                    1.0
                } else if *w < 0.0 {
                    -1.0
                } else {
                    *w
                };
            }
        }
        Weights::Rank => {
            let mut order: Vec<(f64, usize)> =
                row.iter().enumerate().filter(|(_, v)| !v.is_nan()).map(|(a, v)| (*v, a)).collect();
            order.sort_by(|x, y| x.0.total_cmp(&y.0).then(x.1.cmp(&y.1)));
            let mut i = 0;
            while i < order.len() {
                let mut j = i;
                while j + 1 < order.len() && order[j + 1].0 == order[i].0 {
                    j += 1;
                }
                let place = if live > 1 { (i + j) as f64 / (live - 1) as f64 - 1.0 } else { 0.0 };
                for &(_, a) in &order[i..=j] {
                    row[a] = place;
                }
                i = j + 1;
            }
        }
    }
    if spec.neutral {
        let sum = row.iter().filter(|w| !w.is_nan()).fold(0.0, |s, w| s + w);
        row.iter_mut().for_each(|w| *w -= sum / live as f64);
    }
    let mut gross = 0.0;
    for w in row.iter_mut() {
        if w.is_nan() || (spec.long_only && *w < 0.0) {
            *w = 0.0;
        }
        gross += w.abs();
    }
    if gross > 0.0 {
        row.iter_mut().for_each(|w| *w = *w / gross * spec.leverage);
    }
}

/// Yearly volatility that these weights would have had over the last quarter.
fn portfolio_risk(row: &[f64], returns: &[f64], days: usize, d: usize) -> f64 {
    let mut path = [0.0; RISK_WINDOW];
    for (a, &w) in row.iter().enumerate() {
        if w == 0.0 {
            continue;
        }
        let recent = &returns[a * days + d + 1 - RISK_WINDOW..=a * days + d];
        for (p, r) in path.iter_mut().zip(recent) {
            *p += w * r;
        }
    }
    let (mut sum, mut square) = (0.0, 0.0);
    for r in path {
        sum += r;
        square += r * r;
    }
    let n = RISK_WINDOW as f64;
    let m = sum / n;
    (f64::max(0.0, square / n - m * m) * 252.0).sqrt()
}
