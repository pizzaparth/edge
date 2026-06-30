//! Regenerates every number that the project publishes, in `bench/results`.
//!
//! Studies run on several cores. Timing runs alone at the end, on one core.

mod benchmark;
mod calibration;
mod nulls;
mod selection;
mod showcase;
mod speed;

use std::fs;
use std::path::Path;
use std::sync::Mutex;
use std::sync::atomic::{AtomicU32, Ordering};
use std::thread;

use edge::data::{Panel, macros};
use serde_json::Value;

fn macro_panel() -> Panel {
    let text = include_str!("../../../data/macro/macro.csv");
    macros::load(text).expect("the bundled data is valid").panel
}

fn write(name: &str, value: &Value, pretty: bool) {
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../bench/results");
    let text = if pretty { format!("{value:#}\n") } else { format!("{value}\n") };
    fs::create_dir_all(&folder)
        .and_then(|()| fs::write(folder.join(name), text))
        .unwrap_or_else(|e| panic!("cannot write {name}: {e}"));
    println!("Wrote bench/results/{name}");
}

fn round(v: f64, places: u32) -> f64 {
    let scale = f64::from(10u32.pow(places));
    (v * scale).round() / scale
}

/// Do numbered jobs on most of the cores, and return the results in the order of the numbers.
fn parallel<T: Send>(count: u32, job: impl Fn(u32) -> T + Sync) -> Vec<T> {
    let next = AtomicU32::new(0);
    let done = Mutex::new(vec![]);
    let lanes = thread::available_parallelism().map_or(1, |n| n.get().saturating_sub(2).max(1));
    thread::scope(|s| {
        for _ in 0..lanes {
            s.spawn(|| {
                loop {
                    let i = next.fetch_add(1, Ordering::Relaxed);
                    if i >= count {
                        break;
                    }
                    let result = job(i);
                    done.lock().expect("no job panicked").push((i, result));
                }
            });
        }
    });
    let mut done = done.into_inner().expect("no job panicked");
    done.sort_by_key(|d| d.0);
    done.into_iter().map(|d| d.1).collect()
}

/// The few numbers of the family study that the landing page shows.
fn evidence() -> Value {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../bench/results/families.json");
    let text = fs::read_to_string(path).expect("run \"families\" first");
    let study: Value = serde_json::from_str(&text).expect("valid results");
    let honest = || {
        let all = study["families"].as_array().into_iter().flatten();
        all.filter(|f| f["honest"] == true).map(|f| &f["rows"][0])
    };
    let markets = |row: &Value| row["markets"].as_f64().unwrap_or(0.0);
    let count = |key: &str| -> f64 {
        honest().map(|r| r[key]["share"].as_f64().unwrap_or(0.0) * markets(r)).sum()
    };
    serde_json::json!({
        "families": honest().count(),
        "markets": honest().map(markets).sum::<f64>().round() as u64,
        "naive": count("naive").round() as u64,
        "survives": count("survives").round() as u64,
    })
}

fn main() {
    let only: Vec<String> = std::env::args().skip(1).collect();
    let wanted = |name: &str| only.is_empty() || only.iter().any(|o| o == name);
    if wanted("calibration") {
        write("calibration.json", &calibration::run(), true);
    }
    if wanted("families") {
        write("families.json", &calibration::families(None), true);
    }
    if wanted("families") || wanted("evidence") {
        write("evidence.json", &evidence(), true);
    }
    if only.iter().any(|o| o == "pilot") {
        println!("{:#}", calibration::families(Some(50)));
    }
    if wanted("selection") {
        write("selection.json", &selection::run(), true);
    }
    if wanted("benchmark") {
        write("benchmark.json", &benchmark::run(), true);
    }
    if wanted("showcase") {
        write("showcase.json", &showcase::run(), false);
    }
    if wanted("speed") {
        write("speed.json", &speed::run(), true);
    }
}
