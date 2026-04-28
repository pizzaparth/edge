//! How fast is it? The best of many runs on one core.

use std::hint::black_box;
use std::time::Instant;

use edge::backtest::{engine, simulate, targets};
use edge::data::Panel;
use edge::data::simulator::{Simulation, simulate as simulate_market};
use edge::discovery::search::{SearchOptions, run as search, trial_source};
use edge::lang::program::market_schema;
use edge::lang::{Program, compile_or_explain};
use edge::validity::{JudgeOptions, judge};
use serde_json::{Value, json};

use crate::{macro_panel, round};

/// Milliseconds of the fastest run.
fn best<T>(runs: usize, mut work: impl FnMut() -> T) -> f64 {
    let times = (0..runs).map(|_| {
        let began = Instant::now();
        black_box(work());
        began.elapsed().as_secs_f64() * 1000.0
    });
    round(times.fold(f64::INFINITY, f64::min), 3)
}

fn program(signal: &str) -> Program {
    let source = format!("signal {signal}\nportfolio {{\nvolatility 10%\n}}");
    compile_or_explain(&source, &market_schema()).expect("a valid strategy")
}

fn size(p: &Panel) -> Value {
    json!({ "assets": p.assets.len(), "days": p.days.len() })
}

pub fn run() -> Value {
    let panel = macro_panel();
    let trend = "(close / lag(close, 252) - 1) / std(returns(close), 63)";
    let source = format!("signal {trend}\nportfolio {{\nvolatility 10%\n}}");
    let p = compile_or_explain(&source, &panel.schema()).expect("a valid strategy");
    let spec = p.ast.spec;
    let signal = p.evaluate(&panel);
    let t = targets::build(&signal, &panel, &spec);
    let options = JudgeOptions { trials: 100, ..Default::default() };

    let began = Instant::now();
    let found = search(&panel, SearchOptions::default()).expect("enough data");
    let seconds = began.elapsed().as_secs_f64();

    let wide =
        simulate_market(&Simulation { assets: 300, years: 12.0, ..Default::default() }).panel;
    let long = program(
        "(close / lag(close, 5) - 1) * (close / lag(close, 21) - 1) + abs(close / lag(close, 63) - 1)",
    );
    let bytes = |s: &str| program(s).to_wasm(&wide).stats;
    let check = trial_source(found.finalists()[0], &found.options.spec);
    json!({
        "machine": format!("{} {}", std::env::consts::OS, std::env::consts::ARCH),
        "macro": {
            "panel": size(&panel),
            "compile": best(200, || compile_or_explain(&check, &panel.schema())),
            "signal": best(50, || p.evaluate(&panel)),
            "sizing": best(50, || targets::build(&signal, &panel, &spec)),
            "fastSimulator": best(50, || simulate::run(&t, &panel.market(), &spec)),
            "eventBacktest": best(20, || engine::run(&t, &panel, &spec)),
            "referee": best(5, || judge(&p, &panel, &options)),
        },
        "stocks": {
            "panel": size(&wide),
            "arithmetic": best(30, || long.evaluate(&wide)),
            "wasm": bytes("close / lag(close, 252) - 1"),
        },
        "search": { "strategies": found.trials.len(), "seconds": round(seconds, 2) },
    })
}
