//! The search shown on the landing page. Every attempt is published, whatever happened to it.

use edge::backtest::metrics::cumulative;
use edge::backtest::{sharpe, simulate, targets};
use edge::data::date;
use edge::discovery::grammar::FAMILIES;
use edge::discovery::nested;
use edge::discovery::search::{SearchOptions, Trial, run as search, trial_source};
use edge::lab::experiment::{Origin, Setting, finish_search};
use edge::lab::ledger::Past;
use edge::lang::compile_or_explain;
use edge::math::special::normal_inv;
use edge::validity::sharpe::{Track, deflated_by, effective_trials};
use serde_json::{Value, json};

use crate::{macro_panel, round};

const BUDGET: usize = 2000;
const FIRST: usize = 260;
/// Points on the growth curve of the best strategy.
const COLUMNS: usize = 26;

struct Row<'a> {
    trial: &'a Trial,
    /// Number of gates passed, from 0 to 5.
    passed: usize,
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
    let independent = effective_trials(&found.history);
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
                deflated_by(early, independent).probability >= 0.95,
                sharpe(&r.net[locked..]) > 0.0,
            ];
            Row {
                trial,
                passed: gates.iter().take_while(|g| **g).count(),
                sharpe: sharpe(early),
                later: sharpe(&r.net[locked..]),
                naive: Track::of(early).confidence_above(0.0) > 0.95,
            }
        })
        .collect();
    let left: Vec<usize> = (0..=5).map(|g| rows.iter().filter(|r| r.passed >= g).count()).collect();

    // Signal, family, gates passed, and the Sharpe ratio before and after the lock.
    let family = |t: &Trial| FAMILIES.iter().position(|f| f.key == t.family);
    let attempts: Vec<Value> = rows
        .iter()
        .map(|r| {
            let t = r.trial;
            json!([t.signal, family(t), r.passed, round(r.sharpe, 2), round(r.later, 2)])
        })
        .collect();

    let origin = Origin::Macro;
    let past = Past::default();
    let setting = Setting { panel: &panel, origin: &origin, seed: 2026, past: &past, created: "" };
    let again = nested::run(&panel, &found.options).expect("enough data");
    let e = finish_search(setting, &found, again.as_ref(), 0).expect("a finalist");
    let j = &e.result.judgement;
    let years = (locked - FIRST) as f64 / 252.0;
    // How the best backtest looked before the lock was opened.
    let early = cumulative(&e.result.returns[..j.range.locked - j.range.start]);
    let growth: Vec<f64> =
        (0..COLUMNS).map(|c| round(early[c * (early.len() - 1) / (COLUMNS - 1)], 3)).collect();
    let day = |i: usize| date::format(panel.days[i]);
    json!({
        "from": day(FIRST),
        "locked": day(locked),
        "to": day(days - 1),
        "families": FAMILIES.map(|f| f.name),
        "left": left,
        "naive": rows.iter().filter(|r| r.naive).count(),
        "best": {
            "source": e.source,
            "verdict": j.verdict,
            "summary": j.summary,
            "research": round(j.research.sharpe, 2),
            "later": round(j.later.sharpe, 2),
            "growth": growth,
        },
        "independent": round(independent, 0),
        "hurdle": round(j.deflated.hurdle, 3),
        // The ratio that beats luck with 95% confidence, for returns with a normal shape.
        "needed": round(j.deflated.hurdle + normal_inv(0.95) / years.sqrt(), 3),
        "attempts": attempts,
    })
}
