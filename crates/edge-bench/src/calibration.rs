//! Is the referee any good? Runs the whole pipeline on made-up markets where the truth is known:
//! search 150 strategies, take the best one, and judge it.

use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::thread;

use edge::data::simulator::{Planted, Simulation, simulate};
use edge::discovery::search::{SearchOptions, run as search, trial_source};
use edge::lang::compile_or_explain;
use edge::validity::sharpe::Track;
use edge::validity::{JudgeOptions, Verdict, judge};
use serde_json::{Value, json};

use crate::round;

const BUDGET: usize = 150;
/// Signal strength and number of markets. Zero means that no signal was planted.
const PLAN: [(f64, u32); 6] =
    [(0.0, 1000), (0.01, 200), (0.02, 200), (0.03, 200), (0.04, 200), (0.06, 200)];

struct Row {
    strength: f64,
    verdict: Verdict,
    /// Would the usual shortcut accept it? That is a test of the best backtest on its own.
    naive: bool,
    sharpe: f64,
    later: f64,
}

fn study(strength: f64, seed: u32) -> Row {
    let signal = match (strength > 0.0, seed % 2) {
        (false, _) => Planted::None,
        (true, 0) => Planted::Reversal,
        (true, _) => Planted::Momentum,
    };
    let panel = simulate(&Simulation { seed, assets: 40, years: 10.0, signal, strength }).panel;
    let options = SearchOptions { budget: BUDGET, population: 40, seed, ..Default::default() };
    let found = search(&panel, options).expect("enough data");
    let source = trial_source(found.finalists()[0], &found.options.spec);
    let program = compile_or_explain(&source, &panel.schema()).expect("a valid candidate");
    let options = JudgeOptions {
        trials: found.trials.len(),
        history: Some(&found.history),
        locked: Some(found.locked),
        seed,
        quick: true,
    };
    let (j, backtest) = judge(&program, &panel, &options).expect("enough data");
    let early = &backtest.returns[j.range.start..j.range.locked];
    Row {
        strength,
        verdict: j.verdict,
        naive: Track::of(early).confidence_above(0.0) > 0.95,
        sharpe: j.research.sharpe,
        later: j.later.sharpe,
    }
}

/// Share of rows that pass a test, with a 95% range by Wilson's method.
fn share(rows: &[&Row], test: impl Fn(&Row) -> bool) -> Value {
    let n = rows.len() as f64;
    let p = rows.iter().filter(|r| test(r)).count() as f64 / n;
    let z = 1.96;
    let scale = 1.0 + z * z / n;
    let middle = (p + z * z / (2.0 * n)) / scale;
    let half = z * (p * (1.0 - p) / n + z * z / (4.0 * n * n)).sqrt() / scale;
    let low = f64::max(0.0, middle - half);
    json!({ "share": round(p, 4), "low": round(low, 4), "high": round(middle + half, 4) })
}

pub fn run() -> Value {
    let jobs: Vec<(f64, u32)> =
        PLAN.iter().flat_map(|&(s, n)| (0..n).map(move |i| (s, 1000 + i))).collect();
    let next = AtomicUsize::new(0);
    let rows = Mutex::new(vec![]);
    let lanes = thread::available_parallelism().map_or(1, |n| n.get().saturating_sub(2).max(1));
    thread::scope(|s| {
        for _ in 0..lanes {
            s.spawn(|| {
                while let Some(&(strength, seed)) = jobs.get(next.fetch_add(1, Ordering::Relaxed)) {
                    let row = study(strength, seed);
                    rows.lock().expect("no study panicked").push(row);
                }
            });
        }
    });
    let rows = rows.into_inner().expect("no study panicked");
    let table: Vec<Value> = PLAN
        .iter()
        .map(|&(strength, _)| {
            let list: Vec<&Row> = rows.iter().filter(|r| r.strength == strength).collect();
            // Threads finish in any order, so add in a fixed one.
            let average = |get: fn(&Row) -> f64| {
                let mut values: Vec<f64> = list.iter().map(|r| get(r)).collect();
                values.sort_by(f64::total_cmp);
                round(values.iter().sum::<f64>() / values.len() as f64, 3)
            };
            json!({
                "strength": strength,
                "markets": list.len(),
                "survives": share(&list, |r| r.verdict == Verdict::Survives),
                "inconclusive": share(&list, |r| r.verdict == Verdict::Inconclusive),
                "naive": share(&list, |r| r.naive),
                "sharpe": average(|r| r.sharpe),
                "later": average(|r| r.later),
            })
        })
        .collect();
    json!({ "budget": BUDGET, "assets": 40, "years": 10, "rows": table })
}
