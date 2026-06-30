//! What must hold for any input, however broken. Shared by `tests/hostile.rs`, which runs on
//! every system, and by the fuzz targets in `fuzz/`, which look for new inputs.
//!
//! Each function returns whether the input was accepted. Refusing one is fine. A panic is not, and
//! neither is a result that breaks the rules below.

#![allow(dead_code)]

use std::sync::LazyLock;

use edge::data::simulator::{Planted, Simulation, simulate};
use edge::data::{Panel, csv, quality};
use edge::lab::experiment::{Origin, read, rerun};
use edge::lab::report::render;
use edge::lang::compile_or_explain;
use edge::validity::{JudgeOptions, judge};

static SMALL: LazyLock<Panel> = LazyLock::new(|| {
    let options =
        Simulation { seed: 3, assets: 4, years: 2.0, signal: Planted::None, strength: 0.0 };
    simulate(&options).panel
});

/// Any file that is accepted must give a sound dataset, and a backtest on it must be sound too.
pub fn file(text: &str) -> bool {
    let Ok(data) = csv::import(text, "file.csv") else { return false };
    let p = &data.panel;
    let (t, n) = (p.days.len(), p.assets.len());
    assert!(p.days.windows(2).all(|w| w[0] < w[1]), "days are not in order");
    assert!(p.columns.iter().all(|c| c.data.len() == t * n), "a column has the wrong size");
    assert!(p.close().iter().all(|v| v.is_nan() || (*v > 0.0 && v.is_finite())), "a bad price");
    quality::inspect(p, &data.issues);
    assert_eq!(p.hash(), p.clone().hash());
    let source = "signal returns(close, 5)\nportfolio { cost 5bps }";
    let program = compile_or_explain(source, &p.schema()).expect("every file has a close");
    if t * n <= 200_000 {
        let options = JudgeOptions { quick: true, ..Default::default() };
        if let Ok((_, b)) = judge(&program, p, &options) {
            assert!(b.returns.iter().all(|r| r.is_finite() && *r >= -1.0), "a bad return");
        }
    }
    true
}

/// Any program that compiles must run, and never lose more than everything.
pub fn strategy(source: &str) -> bool {
    let p = &*SMALL;
    let Ok(program) = compile_or_explain(source, &p.schema()) else { return false };
    let options = JudgeOptions { quick: true, ..Default::default() };
    if let Ok((_, b)) = judge(&program, p, &options) {
        assert!(b.returns.iter().all(|r| r.is_finite() && *r >= -1.0), "a bad return");
    }
    true
}

/// Any experiment that is read must be safe to show, to save, and to repeat.
pub fn experiment(json: &str) -> bool {
    let Ok(e) = read(json) else { return false };
    // Nothing from a file may become part of the page itself.
    if let Ok(html) = render(&e) {
        assert!(!html.contains("<script") && !html.contains("<img"), "markup got through");
    }
    let small = e.search.as_ref().is_none_or(|s| s.options.budget <= 60);
    let known = match &e.dataset.origin {
        Origin::Simulated { options } => options.assets <= 40 && options.years <= 10.0,
        _ => false,
    };
    if small && known {
        let panel = e.dataset.origin.open("").expect("checked options").panel;
        let _ = rerun(&e, &panel);
    }
    true
}
