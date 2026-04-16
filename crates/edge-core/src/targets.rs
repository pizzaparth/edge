//! Turns signal values into target weights. Each target uses data up to the close of its own day.

use crate::{Spec, Weights};

/// Days of returns used to estimate portfolio volatility.
pub const RISK_WINDOW: usize = 63;

/// Fill `weights` on each rebalance day. Clears the rebalance flag on days that come before the
/// first usable signal. Returns the first day with a position, or the number of days.
pub fn build(
    signal: &[f64],
    close: &[f64],
    returns: &[f64],
    days: usize,
    spec: &Spec,
    rebalance: &mut [u8],
    weights: &mut [f64],
) -> usize {
    let assets = signal.len() / days;
    let mut row = vec![0.0; assets];
    let mut first = days;
    weights.fill(0.0);
    for d in 0..days {
        if rebalance[d] == 0 {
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
                rebalance[d] = 0;
            }
            continue;
        }
        shape(&mut row, live, spec);
        if let Some(aim) = spec.volatility {
            if d < RISK_WINDOW {
                if first == days {
                    rebalance[d] = 0;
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
    first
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
