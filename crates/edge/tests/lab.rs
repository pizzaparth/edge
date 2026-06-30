//! Experiments repeat exactly, and reports are complete and safe.

mod common;

use common::market;
use edge::data::simulator::Simulation;
use edge::discovery::search::SearchOptions;
use edge::lab::experiment::*;
use edge::lab::ledger::{Entry, Kind, Past, market_key};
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
    let past = Past { attempts: 2, opened: vec!["another strategy".into()], ..Past::default() };
    let setting =
        Setting { panel: &panel, origin: &origin, seed: 1, past: &past, created: "2026-01-01" };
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
    let past = Past::default();
    let setting = Setting { panel: &panel, origin: &origin, seed: 1, past: &past, created: "" };
    let a = test(setting, SOURCE).unwrap();
    let b = test(setting, "signal returns(close, 5)").unwrap();
    let s = search(setting, SearchOptions { budget: 60, population: 20, ..Default::default() })
        .unwrap();
    // Running the same strategy or the same search twice is not a new attempt.
    let options = &s.search.as_ref().unwrap().options;
    let started = Entry::started(&origin, &panel, options, 60, "");
    let entries = [Entry::of(&a), Entry::of(&a), Entry::of(&b), started, Entry::of(&s)];
    let market = market_key(&origin, &panel);
    let past = Past::of(&entries, &market);
    assert_eq!((past.attempts, past.opened.len()), (62, 3));
    assert_eq!(Past::of(&entries, "other"), Past::default());
    assert_ne!(a.id, b.id);
    // A strategy that has seen the locked years before does not count against itself.
    assert_eq!((past.openings(SOURCE), past.openings("signal returns(close, 6)")), (3, 4));
    let later = test(Setting { past: &past, ..setting }, SOURCE).unwrap();
    // The strategy is one of those 62 attempts, so it does not count again.
    assert_eq!((later.attempts, later.result.judgement.openings), (62, 3));
    let new = test(Setting { past: &past, ..setting }, "signal returns(close, 6)").unwrap();
    assert_eq!((new.attempts, new.result.judgement.openings), (63, 4));
    assert!(later.result.judgement.deflated.hurdle > a.result.judgement.deflated.hurdle);
    let locked = later.result.judgement.checks.iter().find(|c| c.id == "locked").unwrap();
    assert!(locked.finding.contains("3 strategies have now been shown these years"), "{locked:?}");
}

#[test]
fn a_search_that_nobody_finished_still_counts() {
    let (origin, panel) = (origin(), market(3, 20, 8.0));
    let started = Entry::started(&origin, &panel, &SearchOptions::default(), 340, "");
    assert_eq!((started.kind, &started.opened), (Kind::Started, &None));
    let past = Past::of([&started], &market_key(&origin, &panel));
    assert_eq!((past.attempts, past.opened.len()), (340, 0));
}

/// One new day of prices must not wipe the record of what was tried.
#[test]
fn new_data_does_not_reset_the_count() {
    let origin = Origin::Import { name: "prices.csv".into() };
    let text = |days: usize| {
        let rows = (0..days).map(|d| format!("{},{},{}", 19_990_000 + d, 100 + d % 7, 50 + d % 5));
        let dates = rows.enumerate().map(|(i, r)| {
            let day = edge::data::date::format(10_000 + i as i32);
            format!("{day},{}", r.split_once(',').unwrap().1)
        });
        std::iter::once("date,A,B".to_string()).chain(dates).collect::<Vec<_>>().join("\n")
    };
    let open = |days, name| edge::data::csv::import(&text(days), name).unwrap().panel;
    let (old, new) = (open(300, "a.csv"), open(301, "b.csv"));
    assert_ne!(old.hash(), new.hash());
    assert_eq!(market_key(&origin, &old), market_key(&origin, &new));
}

#[test]
fn reports_are_complete_and_escape_what_people_type() {
    let (origin, panel) = (origin(), market(3, 20, 8.0));
    let past = Past::default();
    let setting =
        Setting { panel: &panel, origin: &origin, seed: 1, past: &past, created: "2026-01-01" };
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
