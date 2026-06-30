//! Recorded experiments must give the same numbers on every system. CI runs this on Linux, macOS,
//! and Windows, and a browser test repeats the same files in WebAssembly.
//!
//! After a change that is meant to alter results, record them again with
//! `EDGE_RECORD=1 cargo test -p edge --test replay`.

use std::fs;
use std::path::PathBuf;

use edge::data::simulator::{Planted, Simulation};
use edge::discovery::search::SearchOptions;
use edge::lab::experiment::{Experiment, Origin, Setting, read, rerun, search, test};
use edge::lab::ledger::Past;

const MACRO: &str = include_str!("../../../data/macro/macro.csv");
const TREND: &str = include_str!("../../../examples/trend.edge");
/// Uses failures, dividends, volume, borrowing, and impact.
const STOCKS: &str = "strategy \"Every cost at once\"
because \"This is a test of the engine, not an idea.\"

signal rank(-returns(close, 5)) * (volume / mean(volume, 20))

portfolio {
  weights rank
  neutral yes
  volatility 10%
  max_weight 10%
  rebalance weekly
  cost 5bps
  impact 0.1
  borrow 1%
  max_drawdown 30%
}
";

fn simulated() -> Origin {
    let options =
        Simulation { seed: 7, assets: 30, years: 8.0, signal: Planted::Reversal, strength: 0.04 };
    Origin::Simulated { options }
}

fn replay(name: &str, origin: Origin, make: impl Fn(Setting) -> Experiment) {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/replay").join(name);
    let panel = origin.open(MACRO).unwrap().panel;
    if std::env::var_os("EDGE_RECORD").is_some() {
        let past = Past::default();
        let created = "2026-06-30T00:00:00Z";
        let e = make(Setting { panel: &panel, origin: &origin, seed: 1, past: &past, created });
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, format!("{}\n", serde_json::to_string(&e).unwrap())).unwrap();
    }
    let old = read(&fs::read_to_string(&path).unwrap()).unwrap();
    let again = rerun(&old, &panel).unwrap();
    assert!(again.same, "{name}: {:?}", again.reasons);
    assert_eq!(old.dataset.hash, panel.hash());
}

#[test]
fn a_strategy_on_real_data() {
    replay("macro.json", Origin::Macro, |s| test(s, TREND).unwrap());
}

#[test]
fn every_cost_on_a_simulated_market() {
    replay("simulated.json", simulated(), |s| test(s, STOCKS).unwrap());
}

#[test]
fn a_search_with_its_repeats() {
    let options = SearchOptions { budget: 60, population: 20, seed: 3, ..Default::default() };
    replay("search.json", Origin::Macro, |s| search(s, options.clone()).unwrap());
}
