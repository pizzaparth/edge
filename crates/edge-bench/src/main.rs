//! Regenerates every number that the project publishes, in `bench/results`.
//!
//! Studies run on several cores. Timing runs alone at the end, on one core.

mod calibration;
mod showcase;
mod speed;

use std::fs;
use std::path::Path;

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

fn main() {
    let only: Vec<String> = std::env::args().skip(1).collect();
    let wanted = |name: &str| only.is_empty() || only.iter().any(|o| o == name);
    if wanted("calibration") {
        write("calibration.json", &calibration::run(), true);
    }
    if wanted("showcase") {
        write("showcase.json", &showcase::run(), false);
    }
    if wanted("speed") {
        write("speed.json", &speed::run(), true);
    }
}
