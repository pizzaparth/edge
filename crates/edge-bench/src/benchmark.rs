//! A test on real markets that Edge had never seen: thirteen currencies from 1973 to 1998. What
//! would be run, and what was expected, was written down in `docs/VALIDATION.md` before the first
//! result existed.
//!
//! Researchers found that simple trend rules made money on these currencies in the 1970s and 1980s,
//! and that this faded in the 1990s. A referee that rejects everything would be useless, so Edge
//! should see something here, and nothing once the days are shuffled.

use std::path::Path;

use edge::backtest::sharpe;
use edge::data::build::{AssetInput, Options, build, unit_of};
use edge::data::{Class, Panel, Source, csv, date};
use edge::discovery::search::SearchOptions;
use edge::lab::experiment::{Experiment, Origin, Setting, search, test};
use edge::lab::ledger::Past;
use edge::lang::Spec;
use edge::math::random::Random;
use edge::validity::Verdict;
use serde_json::{Value, json};

use crate::calibration::{judge_search, share};
use crate::nulls::real_returns;
use crate::{parallel, round};

/// The rule from LeBaron (1999): hold a currency while it is above its 150-day average, and sell it
/// short while it is below.
pub const RULE: &str = "strategy \"150-day average\"
because \"Central banks and slow money made currencies trend.\"

signal sign(close / mean(close, 150) - 1)

portfolio {
  weights equal
  volatility 10%
  rebalance weekly
  cost 5bps
}
";
const SHUFFLES: u32 = 200;

fn load() -> Panel {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data/fx73/fx73.csv");
    let text = std::fs::read_to_string(path).expect("the dataset is in the repository");
    let rows = csv::parse(&text);
    let inputs = (1..rows[0].len()).map(|c| {
        let prices = rows[1..].iter().filter_map(|r| {
            Some((date::parse(&r[0]).expect("a date"), vec![r[c].parse::<f64>().ok()?]))
        });
        AssetInput::new(&rows[0][c], &rows[0][c], Class::Fx, prices.collect())
    });
    let options =
        Options::new("Currencies, 1973 to 1998", Source::Import, &[("close", unit_of("close"))]);
    build(inputs.collect(), options).expect("valid data").panel
}

/// The same currencies with their days in random order. Trends cannot survive that.
fn shuffled(real: &[Vec<f64>], days: &[i32], seed: u32) -> Panel {
    let mut rng = Random::new(seed);
    let mut order: Vec<usize> = (1..days.len()).collect();
    for i in (1..order.len()).rev() {
        order.swap(i, rng.below(i + 1));
    }
    let inputs = real.iter().enumerate().map(|(a, r)| {
        let mut price = 1.0;
        let moved = days[1..].iter().zip(&order).map(|(day, i)| {
            price *= 1.0 + r[*i];
            (*day, vec![price])
        });
        let name = format!("S{a}");
        let rows = std::iter::once((days[0], vec![1.0])).chain(moved).collect();
        AssetInput::new(&name, &name, Class::Fx, rows)
    });
    let options = Options::new("Shuffled", Source::Import, &[("close", unit_of("close"))]);
    build(inputs.collect(), options).expect("valid data").panel
}

fn describe(e: &Experiment) -> Value {
    let j = &e.result.judgement;
    let decades: Vec<Value> = [(1973, 1980), (1980, 1990), (1990, 1999)]
        .iter()
        .map(|&(from, to)| {
            let days = e.result.days.iter().zip(&e.result.returns);
            let r: Vec<f64> = days
                .filter(|(d, _)| (from..to).contains(&date::year(**d)))
                .map(|(_, r)| *r)
                .collect();
            json!({ "from": from, "to": to - 1, "sharpe": round(sharpe(&r), 2) })
        })
        .collect();
    json!({
        "source": e.source,
        "verdict": j.verdict,
        "summary": j.summary,
        "locked": j.locked,
        "research": round(j.research.sharpe, 2),
        "later": round(j.later.sharpe, 2),
        "decades": decades,
        "checks": j.checks.iter().map(|c| json!({
            "id": c.id, "status": c.status, "finding": c.finding,
        })).collect::<Vec<_>>(),
        "family": e.search.as_ref().map(|s| &s.trials[s.chosen].family),
        "resultHash": e.result_hash,
    })
}

pub fn run() -> Value {
    let panel = load();
    let origin = Origin::Import { name: "fx73.csv".into() };
    let past = Past::default();
    let setting = Setting { panel: &panel, origin: &origin, seed: 2026, past: &past, created: "" };
    let cost = 0.0005;
    let spec = Spec { cost, ..SearchOptions::default().spec };
    let options =
        SearchOptions { budget: 2000, population: 100, seed: 2026, spec, ..Default::default() };
    let rule = test(setting, RULE).expect("a valid rule");
    let found = search(setting, options).expect("enough data");

    let real = real_returns(&panel);
    let verdicts = parallel(SHUFFLES, |i| {
        let seed = 3000 + i;
        judge_search(&shuffled(&real, &panel.days, seed), seed, spec)
    });
    json!({
        "assets": panel.assets.len(),
        "days": panel.days.len(),
        "dataset": panel.hash(),
        "rule": describe(&rule),
        "search": describe(&found),
        "shuffled": {
            "markets": SHUFFLES,
            "survives": share(&verdicts, |v| v.0 == Verdict::Survives),
            "naive": share(&verdicts, |v| v.1),
        },
    })
}
