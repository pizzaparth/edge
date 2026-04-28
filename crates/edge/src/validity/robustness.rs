//! Does the result hold in other conditions, with other settings, and at other times?

use serde::{Deserialize, Serialize};

use crate::backtest::targets::{build_with, daily_returns};
use crate::backtest::{sharpe, simulate};
use crate::data::{Panel, date};
use crate::lang::ast::{Expr, Kind};
use crate::lang::print::digits;
use crate::lang::vm::Cache;
use crate::lang::{Spec, Strategy, compile_ast};
use crate::math::random::Random;
use crate::math::stats::quantile;

/// Part of the days, chosen by market conditions or by date.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Slice {
    pub name: String,
    pub days: usize,
    pub sharpe: f64,
    /// Share of the total profit earned here.
    pub profit: f64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Regimes {
    pub conditions: Vec<Slice>,
    pub periods: Vec<Slice>,
}

/// Yearly volatility of an equally weighted market over the quarter before each day.
pub fn market_volatility(panel: &Panel) -> Vec<f64> {
    const WINDOW: usize = 63;
    let t = panel.days.len();
    let n = panel.assets.len() as f64;
    let mut market = vec![0.0; t];
    for row in daily_returns(panel.close(), t).chunks_exact(t) {
        market.iter_mut().zip(row).for_each(|(m, r)| *m += r / n);
    }
    let mut out = vec![f64::NAN; t];
    let mut s = 0.0;
    for d in 0..t.saturating_sub(1) {
        s += market[d] * market[d];
        if d >= WINDOW {
            s -= market[d - WINDOW] * market[d - WINDOW];
        }
        if d + 1 >= WINDOW {
            out[d + 1] = (f64::max(0.0, s) / WINDOW as f64 * 252.0).sqrt();
        }
    }
    out
}

pub fn regimes(returns: &[f64], panel: &Panel, from: usize, to: usize) -> Regimes {
    let volatility = market_volatility(panel);
    let total = returns[from..to].iter().fold(0.0, |s, r| s + r);
    let slice = |name: String, days: Vec<usize>| {
        let r: Vec<f64> = days.iter().map(|d| returns[*d]).collect();
        Slice {
            name,
            days: r.len(),
            sharpe: if r.len() > 20 { sharpe(&r) } else { 0.0 },
            profit: if total != 0.0 { r.iter().sum::<f64>() / f64::abs(total) } else { 0.0 },
        }
    };
    let low = quantile(&volatility[from..to], 1.0 / 3.0);
    let high = quantile(&volatility[from..to], 2.0 / 3.0);
    let when = |name: &str, test: &dyn Fn(f64) -> bool| {
        slice(name.into(), (from..to).filter(|d| test(volatility[*d])).collect())
    };
    let quarter = (to - from + 1) as f64 / 4.0;
    let edge = |q: usize| to.min(from + (q as f64 * quarter) as usize);
    Regimes {
        conditions: vec![
            when("Calm markets", &|v| v <= low),
            when("Normal markets", &|v| v > low && v <= high),
            when("Turbulent markets", &|v| v > high),
        ],
        periods: (0..4)
            .map(|q| {
                let (a, b) = (edge(q), edge(q + 1));
                let year = |d: usize| date::year(panel.days[d]);
                slice(format!("{} to {}", year(a), year(b - 1)), (a..b).collect())
            })
            .collect(),
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Neighbour {
    /// What was changed, such as "20 to 24".
    pub change: String,
    pub sharpe: f64,
}

/// Copies of a strategy with one number moved down or up by about a fifth.
pub fn neighbours(ast: &Strategy) -> Vec<(String, Strategy)> {
    /// Change the number at `target`, counting numbers from left to right.
    fn change(e: &mut Expr, position: &mut usize, target: usize, factor: f64) -> Option<String> {
        if let Kind::Number(v) = &mut e.kind {
            *position += 1;
            // Zero and one are usually structure, as in "x / lag(x, 5) - 1", and not settings.
            if *position - 1 != target || *v == 0.0 || v.abs() == 1.0 {
                return None;
            }
            let moved = if v.fract() == 0.0 {
                let small = f64::from(u8::from(v.abs() < 3.0 && factor > 1.0));
                f64::max(2.0, (*v * factor).round() + small)
            } else {
                *v * factor
            };
            if moved == *v {
                return None;
            }
            let text = format!("{} to {}", digits(*v, 4), digits(moved, 4));
            *v = moved;
            return Some(text);
        }
        e.children_mut().into_iter().find_map(|c| change(c, position, target, factor))
    }
    fn numbers(e: &Expr) -> usize {
        usize::from(matches!(e.kind, Kind::Number(_)))
            + e.children().into_iter().map(numbers).sum::<usize>()
    }
    let total = ast.lets.iter().map(|l| numbers(&l.value)).sum::<usize>() + numbers(&ast.signal);
    let mut out = vec![];
    for target in 0..total {
        for factor in [0.8, 1.2] {
            let mut copy = ast.clone();
            let mut position = 0;
            let roots = copy.lets.iter_mut().map(|l| &mut l.value).chain([&mut copy.signal]);
            let found = roots.into_iter().find_map(|e| change(e, &mut position, target, factor));
            if let Some(text) = found {
                out.push((text, copy));
            }
        }
    }
    out
}

/// Sharpe ratio of each nearby version up to day `to`.
pub fn sensitivity(ast: &Strategy, panel: &Panel, to: usize) -> Vec<Neighbour> {
    let schema = panel.schema();
    let returns = daily_returns(panel.close(), panel.days.len());
    let mut cache = Cache::new(32);
    neighbours(ast)
        .into_iter()
        .filter_map(|(change, next)| {
            let spec = next.spec;
            let signal = compile_ast(next, &schema)?.evaluate_with(panel, &mut cache);
            let targets = build_with(&signal, panel, &returns, &spec);
            let s = simulate::run(&targets, &panel.market(), &spec);
            let sharpe = if s.start < to { sharpe(&s.net[s.start..to]) } else { 0.0 };
            Some(Neighbour { change, sharpe })
        })
        .collect()
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub struct Timing {
    pub p: f64,
    /// Typical Sharpe ratio on the wrong dates.
    pub typical: f64,
}

/// Move the whole signal to the wrong dates and trade it again, without costs. A signal with real
/// timing should do much worse. One that earns the same is only collecting the return of its
/// average position.
pub fn wrong_dates(
    signal: &[f64],
    panel: &Panel,
    spec: &Spec,
    observed: f64,
    from: usize,
    to: usize,
    seed: u32,
) -> Timing {
    const RUNS: usize = 60;
    let mut rng = Random::new(seed);
    let t = panel.days.len();
    let length = to - from;
    let free = Spec { cost: 0.0, impact: 0.0, borrow: 0.0, ..*spec };
    let returns = daily_returns(panel.close(), t);
    let results: Vec<f64> = (0..RUNS)
        .map(|_| {
            let shift = (length as f64 * (0.05 + 0.9 * rng.uniform())) as usize;
            let mut moved = vec![f64::NAN; signal.len()];
            for (out, row) in moved.chunks_exact_mut(t).zip(signal.chunks_exact(t)) {
                let row = &row[from..to];
                out[from..to - shift].copy_from_slice(&row[shift..]);
                out[to - shift..to].copy_from_slice(&row[..shift]);
            }
            let targets = build_with(&moved, panel, &returns, &free);
            let s = simulate::run(&targets, &panel.market(), &free);
            sharpe(&s.net[s.start.min(to - 2)..to])
        })
        .collect();
    let above = results.iter().filter(|s| **s >= observed).count();
    Timing { p: (above + 1) as f64 / (RUNS + 1) as f64, typical: quantile(&results, 0.5) }
}
