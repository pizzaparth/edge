//! The search shown on the landing page. Every attempt goes through the same gates in order, and
//! its equity curve is kept, whatever happened to it.

use edge::backtest::metrics::cumulative;
use edge::backtest::{sharpe, simulate, targets};
use edge::data::date;
use edge::discovery::search::{SearchOptions, Trial, run as search, trial_source};
use edge::lab::experiment::{Origin, Setting, finish_search};
use edge::lang::compile_or_explain;
use edge::math::fp::ln;
use edge::validity::sharpe::{Track, deflated};
use serde_json::{Value, json};

use crate::{macro_panel, round};

const BUDGET: usize = 2000;
/// Curves in the picture, and points on each.
const SHOWN: usize = 220;
const POINTS: usize = 160;
const FIRST: usize = 260;

struct Row<'a> {
    trial: &'a Trial,
    /// Number of gates passed, from 0 to 5.
    passed: usize,
    returns: Vec<f64>,
    sharpe: f64,
    later: f64,
    /// Significant at the 5% level when tested on its own.
    naive: bool,
}

pub fn run() -> Value {
    let panel = macro_panel();
    let options =
        SearchOptions { budget: BUDGET, population: 100, seed: 2026, ..Default::default() };
    let found = search(&panel, options).expect("enough data");
    let (locked, days) = (found.locked, panel.days.len());
    let rows: Vec<Row> = found
        .trials
        .iter()
        .map(|trial| {
            let source = trial_source(trial, &found.options.spec);
            let program = compile_or_explain(&source, &panel.schema()).expect("a valid candidate");
            let spec = program.ast.spec;
            let t = targets::build(&program.evaluate(&panel), &panel, &spec);
            let r = simulate::run(&t, &panel.market(), &spec);
            let early = &r.net[FIRST..locked];
            let gates = [
                sharpe(&r.gross[FIRST..locked]) > 0.0,
                sharpe(early) > 0.0,
                trial.train > 0.0 && trial.validation > 0.0,
                deflated(early, found.trials.len()).probability >= 0.95,
                sharpe(&r.net[locked..]) > 0.0,
            ];
            Row {
                trial,
                passed: gates.iter().take_while(|g| **g).count(),
                sharpe: sharpe(early),
                later: sharpe(&r.net[locked..]),
                naive: Track::of(early).confidence_above(0.0) > 0.95,
                returns: r.net,
            }
        })
        .collect();
    let left: Vec<usize> = (0..=5).map(|g| rows.iter().filter(|r| r.passed >= g).count()).collect();

    // An even sample from worst to best, so that the picture is not a choice of good ones.
    let mut sorted: Vec<&Row> = rows.iter().collect();
    sorted.sort_by(|a, b| a.sharpe.total_cmp(&b.sharpe));
    let curves: Vec<Value> = (0..SHOWN)
        .map(|i| {
            let r = sorted[i * (sorted.len() - 1) / (SHOWN - 1)];
            let equity = cumulative(&r.returns[FIRST..]);
            // Logarithms, so that a doubling looks the same anywhere.
            let path: Vec<f64> = (0..POINTS)
                .map(|p| equity[p * (equity.len() - 1) / (POINTS - 1)])
                .map(|v| round(ln(f64::max(0.01, v)), 2))
                .collect();
            json!({
                "passed": r.passed,
                "sharpe": round(r.sharpe, 2),
                "later": round(r.later, 2),
                "signal": r.trial.signal,
                "path": path,
            })
        })
        .collect();

    let origin = Origin::Macro;
    let setting = Setting { panel: &panel, origin: &origin, seed: 2026, earlier: 0, created: "" };
    let e = finish_search(setting, &found, 0).expect("a finalist");
    let j = &e.result.judgement;
    let day = |i: usize| date::format(panel.days[i]);
    json!({
        "from": day(FIRST),
        "locked": day(locked),
        "to": day(days - 1),
        "lockedAt": round((locked - FIRST) as f64 / (days - FIRST) as f64, 4),
        "attempts": found.trials.len(),
        "left": left,
        "naive": rows.iter().filter(|r| r.naive).count(),
        "best": {
            "source": e.source,
            "verdict": j.verdict,
            "summary": j.summary,
            "research": round(j.research.sharpe, 2),
            "later": round(j.later.sharpe, 2),
            "hurdle": round(j.deflated.hurdle, 2),
        },
        "curves": curves,
    })
}
