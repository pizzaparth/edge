//! Is the referee any good? Runs the whole pipeline on made-up markets where the truth is known:
//! search 150 strategies, take the best one, repeat the search at earlier dates, and judge.
//!
//! `run` uses the engine's own simulator. `families` uses markets that it did not make, and also
//! compares the ways to correct for the number of attempts. The protocol is in
//! `docs/VALIDATION.md`, and was fixed before the first full run.

use edge::data::Panel;
use edge::data::simulator::{Planted, Simulation, simulate};
use edge::discovery::nested;
use edge::discovery::search::{SearchOptions, run as search, trial_source};
use edge::lang::{Spec, compile_or_explain};
use edge::validity::judge::decide;
use edge::validity::sharpe::{Track, deflated, deflated_by, effective_trials};
use edge::validity::{Check, JudgeOptions, Status, Verdict, judge};
use serde_json::{Value, json};

use crate::nulls::{Family, market, real_returns};
use crate::{macro_panel, parallel, round};

const BUDGET: usize = 150;
/// Signal strength and number of markets. Zero means that no signal was planted.
const PLAN: [(f64, u32); 6] =
    [(0.0, 1000), (0.01, 200), (0.02, 200), (0.03, 200), (0.04, 200), (0.06, 200)];
const FAMILY_PLAN: [(f64, u32); 3] = [(0.0, 1000), (0.03, 200), (0.06, 200)];
/// Seeds start here. The first full run used each of them once.
const FIRST_SEED: u32 = 1000;

/// Ways to allow for the number of attempts, each with its name in the results.
pub const RULES: [&str; 5] = ["none", "raw", "effective", "bootstrap", "best"];

struct Row {
    verdict: Verdict,
    sharpe: f64,
    later: f64,
    /// p-value of the chosen strategy under each rule.
    p: [f64; 5],
    /// What the verdict would have been with each rule as the check for luck.
    under: [Verdict; 5],
    /// What it would have been without repeating the search at earlier dates.
    without_rolling: Verdict,
    /// What it would have been without the warning about missing failures.
    without_warning: Verdict,
}

fn usual() -> Spec {
    SearchOptions::default().spec
}

fn planted(strength: f64, seed: u32) -> Planted {
    match (strength > 0.0, seed % 2) {
        (false, _) => Planted::None,
        (true, 0) => Planted::Reversal,
        (true, _) => Planted::Momentum,
    }
}

/// Verdict on the best of a small search, and whether a standard test would have approved it.
pub fn judge_search(panel: &Panel, seed: u32, spec: Spec) -> (Verdict, bool) {
    let row = study(panel, seed, spec);
    (row.verdict, row.p[0] < 0.05)
}

fn study(panel: &Panel, seed: u32, spec: Spec) -> Row {
    let options =
        SearchOptions { budget: BUDGET, population: 40, seed, spec, ..Default::default() };
    let rolling = nested::run(panel, &options).expect("enough data");
    let found = search(panel, options).expect("enough data");
    let chosen = found.finalists()[0];
    let source = trial_source(chosen, &found.options.spec);
    let program = compile_or_explain(&source, &panel.schema()).expect("a valid candidate");
    let options = JudgeOptions {
        trials: found.trials.len(),
        history: Some(&found.history),
        chosen: Some(chosen.id),
        rolling: rolling.as_ref(),
        locked: Some(found.locked),
        seed,
        quick: true,
        ..Default::default()
    };
    let (j, backtest) = judge(&program, panel, &options).expect("enough data");
    let early = &backtest.returns[j.range.start..j.range.locked];
    let ability = j.ability.expect("a search has a history");
    let p = [
        1.0 - Track::of(early).confidence_above(0.0),
        1.0 - deflated(early, found.trials.len()).probability,
        1.0 - deflated_by(early, effective_trials(&found.history)).probability,
        ability.chosen.expect("one was chosen"),
        ability.p,
    ];
    let under = p.map(|p| {
        let status = match p {
            p if p <= 0.05 => Status::Pass,
            p if p <= 0.2 => Status::Warn,
            _ => Status::Fail,
        };
        verdict_with(&j.checks, "luck", status)
    });
    Row {
        verdict: j.verdict,
        sharpe: j.research.sharpe,
        later: j.later.sharpe,
        p,
        under,
        without_rolling: verdict_with(&j.checks, "rolling", Status::Skip),
        without_warning: verdict_with(&j.checks, "survivorship", Status::Skip),
    }
}

fn verdict_with(checks: &[Check], id: &str, status: Status) -> Verdict {
    let mut checks = checks.to_vec();
    checks.iter_mut().filter(|c| c.id == id).for_each(|c| c.status = status);
    decide(&checks).0
}

/// Share of rows that pass a test, with a 95% range by Wilson's method.
pub fn share<T>(rows: &[T], test: impl Fn(&T) -> bool) -> Value {
    let n = rows.len() as f64;
    let p = rows.iter().filter(|r| test(r)).count() as f64 / n;
    let z = 1.96;
    let scale = 1.0 + z * z / n;
    let middle = (p + z * z / (2.0 * n)) / scale;
    let half = z * (p * (1.0 - p) / n + z * z / (4.0 * n * n)).sqrt() / scale;
    let low = f64::max(0.0, middle - half);
    json!({ "share": round(p, 4), "low": round(low, 4), "high": round(middle + half, 4) })
}

fn summary(strength: f64, rows: &[Row]) -> Value {
    let average =
        |get: fn(&Row) -> f64| round(rows.iter().map(get).sum::<f64>() / rows.len() as f64, 3);
    let by_rule = |test: &dyn Fn(&Row, usize) -> bool| -> Value {
        RULES
            .iter()
            .enumerate()
            .map(|(i, r)| (r.to_string(), share(rows, |x| test(x, i))))
            .collect()
    };
    json!({
        "strength": strength,
        "markets": rows.len(),
        "survives": share(rows, |r| r.verdict == Verdict::Survives),
        "inconclusive": share(rows, |r| r.verdict == Verdict::Inconclusive),
        "naive": share(rows, |r| r.p[0] < 0.05),
        "sharpe": average(|r| r.sharpe),
        "later": average(|r| r.later),
        // The check for luck on its own, and the whole verdict, under each rule.
        "alone": by_rule(&|r, i| r.p[i] <= 0.05),
        "verdict": by_rule(&|r, i| r.under[i] == Verdict::Survives),
        "withoutWarning": share(rows, |r| r.without_warning == Verdict::Survives),
        "withoutRolling": share(rows, |r| r.without_rolling == Verdict::Survives),
    })
}

/// How often Edge is wrong, and how much it finds, on the markets of its own simulator.
pub fn run() -> Value {
    let table: Vec<Value> = PLAN
        .iter()
        .map(|&(strength, count)| {
            let rows = parallel(count, |i| {
                let seed = FIRST_SEED + i;
                let signal = planted(strength, seed);
                let options = Simulation { seed, assets: 40, years: 10.0, signal, strength };
                study(&simulate(&options).panel, seed, usual())
            });
            summary(strength, &rows)
        })
        .collect();
    json!({ "budget": BUDGET, "assets": 40, "years": 10, "rows": table })
}

/// The same on independent families of markets. `scale` runs a part of the plan on other seeds,
/// which is for checking the code and the time it takes.
pub fn families(scale: Option<u32>) -> Value {
    let real = real_returns(&macro_panel());
    let first = if scale.is_some() { 500_000 } else { FIRST_SEED };
    let table: Vec<Value> = Family::ALL
        .iter()
        .map(|&family| {
            let rows: Vec<Value> = FAMILY_PLAN
                .iter()
                .map(|&(strength, count)| {
                    let rows = parallel(count / scale.unwrap_or(1), |i| {
                        let seed = first + i;
                        let signal = planted(strength, seed);
                        study(&market(family, &real, seed, signal, strength), seed, usual())
                    });
                    summary(strength, &rows)
                })
                .collect();
            eprintln!("{}: done", family.name());
            json!({ "name": family.name(), "honest": family != Family::Survivors, "rows": rows })
        })
        .collect();
    json!({ "budget": BUDGET, "years": 10, "families": table })
}
