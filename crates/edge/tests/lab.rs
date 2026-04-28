//! Experiments repeat exactly, and reports are complete and safe.

mod common;

use common::market;
use edge::data::simulator::Simulation;
use edge::discovery::search::SearchOptions;
use edge::lab::experiment::*;
use edge::lab::report::render;

const SOURCE: &str = "strategy \"A <b>bold</b> & 'risky' idea\"
because \"</main><script>alert(1)</script>\"
signal returns(close, 20) / std(returns(close), 63)
portfolio {
  volatility 10%
}";

fn origin() -> Origin {
    let options = Simulation { seed: 3, assets: 20, years: 8.0, ..Default::default() };
    Origin::Simulated { options }
}

#[test]
fn an_experiment_survives_a_round_trip_and_repeats() {
    let (origin, panel) = (origin(), market(3, 20, 8.0));
    assert_eq!(origin.open("").unwrap().panel.hash(), panel.hash());
    let setting =
        Setting { panel: &panel, origin: &origin, seed: 1, earlier: 2, created: "2026-01-01" };
    let options = SearchOptions { budget: 60, population: 20, seed: 7, ..Default::default() };
    for e in [test(setting, SOURCE).unwrap(), search(setting, options).unwrap()] {
        let json = serde_json::to_string(&e).unwrap();
        let copy = read(&json).unwrap();
        assert_eq!(serde_json::to_string(&copy).unwrap(), json);
        assert!(rerun(&copy, &panel).unwrap().same);
        // Other data must be noticed.
        let other = rerun(&copy, &market(4, 20, 8.0)).unwrap();
        assert!(!other.same && other.reasons.contains(&"The data has changed."));
    }
}

#[test]
fn attempts_add_up() {
    let (origin, panel) = (origin(), market(3, 20, 8.0));
    let setting = Setting { panel: &panel, origin: &origin, seed: 1, earlier: 0, created: "" };
    let a = test(setting, SOURCE).unwrap();
    let b = test(setting, "signal returns(close, 5)").unwrap();
    let s = search(setting, SearchOptions { budget: 60, population: 20, ..Default::default() })
        .unwrap();
    // Running the same strategy twice is one attempt.
    let hash = &a.dataset.hash;
    assert_eq!(attempts_on([&a, &a, &b, &s], hash), 62);
    assert_eq!(attempts_on([&a, &b], "other"), 0);
    assert_ne!(a.id, b.id);
    let later = test(Setting { earlier: 62, ..setting }, SOURCE).unwrap();
    assert_eq!(later.attempts, 63);
    assert!(later.result.judgement.deflated.hurdle > a.result.judgement.deflated.hurdle);
}

#[test]
fn reports_are_complete_and_escape_what_people_type() {
    let (origin, panel) = (origin(), market(3, 20, 8.0));
    let setting =
        Setting { panel: &panel, origin: &origin, seed: 1, earlier: 0, created: "2026-01-01" };
    let html = render(&test(setting, SOURCE).unwrap()).unwrap();
    for title in [
        "Hypothesis",
        "Data and method",
        "Results",
        "Statistical significance",
        "Checks",
        "Weaknesses",
        "Limits of this study",
        "Repeat this result",
    ] {
        assert!(html.contains(&format!("<h2>{title}</h2>")), "{title}");
    }
    assert!(!html.contains("<script") && !html.contains("<b>bold"));
    assert!(!html.contains("NaN") && !html.contains("inf"));
    assert!(!html.contains("http"), "a report must not link to anything outside it");
    assert_eq!(html.matches("<svg").count(), html.matches("</svg>").count());
}

#[test]
fn damaged_files_are_refused() {
    for text in ["", "{}", "[1]", "{\"schema\":1}"] {
        assert!(read(text).unwrap_err().to_string().contains("not an Edge experiment"));
    }
    for bad in ["", "../../etc/pa", "ABCDEF123456", "0123456789abc"] {
        assert!(!valid_id(bad), "{bad}");
    }
    assert!(valid_id("0123456789ab"));
}
