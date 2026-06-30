//! Damaged, random, and huge inputs. The damage is random but the same in every run.

#[path = "common/hostile.rs"]
mod hostile;

use std::time::{Duration, Instant};

use edge::math::random::Random;
use hostile::{experiment, file, strategy};

/// Pieces that tend to break parsers.
const PIECES: [&str; 40] = [
    "",
    ",",
    "\n",
    "\r\n",
    "\"",
    "\"\"",
    "-",
    "0",
    "-1",
    "1e308",
    "1e-320",
    "1e999",
    "NaN",
    "inf",
    "99999999999999999999",
    "0.0000001",
    "2020-02-30",
    "9999-12-31",
    "0000-00-00",
    "-5000-01-01",
    "date",
    "close",
    "\u{feff}",
    "é",
    "\u{202e}",
    "\0",
    "(",
    ")",
    "{",
    "}",
    "[",
    "]",
    "null",
    "<script>",
    "<img src=x onerror=1>",
    "true",
    "%",
    "bps",
    "#",
    ":",
];

/// One change or a few: remove, repeat, move, or replace a part, or put in a hostile piece.
fn damage(rng: &mut Random, text: &str) -> String {
    let mut s: Vec<char> = text.chars().collect();
    let changes = if rng.chance(0.6) { 1 } else { 2 + rng.below(6) };
    for _ in 0..changes {
        let at = rng.below(s.len() + 1);
        let most = if rng.chance(0.2) { 400 } else { 12 };
        let end = (at + 1 + rng.below(most)).min(s.len()).max(at);
        match rng.below(6) {
            0 => drop(s.drain(at..end)),
            1 => {
                let copy = s[at..end].to_vec();
                s.splice(at..at, copy);
            }
            2 => {
                let part: Vec<char> = s.drain(at..end).collect();
                let to = rng.below(s.len() + 1);
                s.splice(to..to, part);
            }
            3 if at < s.len() => s[at] = char::from(32 + rng.below(95) as u8),
            4 => {
                // Replace a whole number, which keeps the rest valid.
                let digit = |c: &char| c.is_ascii_digit() || matches!(c, '.' | '-');
                if let Some(i) = s.iter().skip(at).position(digit).map(|i| i + at) {
                    let stop = s[i..].iter().position(|c| !digit(c)).map_or(s.len(), |j| i + j);
                    s.splice(i..stop, PIECES[rng.below(PIECES.len())].chars());
                }
            }
            _ => {
                s.splice(at..at, PIECES[rng.below(PIECES.len())].chars());
            }
        }
    }
    s.into_iter().collect()
}

/// Try damaged copies of the seeds. Some must still be accepted, or the test proves nothing about
/// what happens after the first check.
fn try_all(seeds: &[String], count: usize, accepts: usize, check: fn(&str) -> bool) {
    let mut rng = Random::new(11);
    let mut accepted = 0;
    for i in 0..count {
        let text = damage(&mut rng, &seeds[i % seeds.len()]);
        let start = Instant::now();
        accepted += usize::from(check(&text));
        let time = start.elapsed();
        assert!(time < Duration::from_secs(20), "case {i} took {time:?}");
    }
    assert!(accepted >= accepts, "only {accepted} of {count} were accepted");
}

fn wide(rows: usize, columns: usize) -> String {
    let head: String = (0..columns).map(|c| format!(",A{c}")).collect();
    let mut out = format!("date{head}\n");
    for d in 0..rows {
        out += &edge::data::date::format(12_000 + d as i32);
        (0..columns).for_each(|c| out += &format!(",{}", 50 + (d * 7 + c * 3) % 11));
        out.push('\n');
    }
    out
}

fn long(rows: usize) -> String {
    let mut out = String::from("date,symbol,open,high,low,close,volume,dividend,split,class\n");
    for d in 0..rows {
        let day = edge::data::date::format(12_000 + d as i32);
        for s in ["AB", "CD", "EF"] {
            let v = 40 + (d * 5 + s.len()) % 9;
            let extra = if d % 60 == 7 { "0.4,2" } else { "0,1" };
            out += &format!("{day},{s},{v},{},{},{v},1000,{extra},equity\n", v + 1, v - 1);
        }
    }
    out
}

#[test]
fn damaged_files() {
    try_all(&[wide(400, 4), long(300), wide(60, 2)], 4000, 400, file);
}

#[test]
fn damaged_strategies() {
    let folder = concat!(env!("CARGO_MANIFEST_DIR"), "/../../examples");
    let mut seeds: Vec<String> = std::fs::read_dir(folder)
        .unwrap()
        .map(|f| std::fs::read_to_string(f.unwrap().path()).unwrap())
        .collect();
    seeds.sort();
    seeds.push("signal rank(close) * -zscore(ema(volume, 3), 9) ^ 2 + min(open, high)".into());
    try_all(&seeds, 20_000, 1000, strategy);
}

#[test]
fn damaged_experiments() {
    let folder = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/replay");
    let mut seeds: Vec<String> = ["simulated.json", "search.json"]
        .iter()
        .map(|f| std::fs::read_to_string(format!("{folder}/{f}")).unwrap())
        .collect();
    seeds.sort();
    try_all(&seeds, 1500, 150, experiment);
}

/// Random bytes, without any structure at all.
#[test]
fn noise() {
    let mut rng = Random::new(12);
    for _ in 0..2000 {
        let bytes: Vec<u8> = (0..rng.below(300)).map(|_| rng.below(256) as u8).collect();
        let text = String::from_utf8_lossy(&bytes);
        file(&text);
        strategy(&text);
        experiment(&text);
    }
}

#[test]
fn huge_inputs_end_quickly() {
    let start = Instant::now();
    // Depth, length, and width.
    for depth in [1000, 100_000] {
        strategy(&format!("signal {}close{}", "(".repeat(depth), ")".repeat(depth)));
        strategy(&format!("signal {}close", "-".repeat(depth)));
        strategy(&format!("signal close{}", " + close".repeat(depth)));
        strategy(&format!("signal {}close{}", "abs(".repeat(depth), ")".repeat(depth)));
        experiment(&"[".repeat(depth));
        experiment(&"{\"a\":".repeat(depth));
    }
    strategy(&"let a = close\n".repeat(50_000));
    strategy(&format!("signal mean(close, {})", "9".repeat(5000)));
    file(&wide(200, 3000));
    file(&wide(40_000, 3));
    file(&format!("date,A\n{}", "2020-01-01,5\n".repeat(200_000)));
    file(&",".repeat(1_000_000));
    file(&"\"".repeat(1_000_001));
    assert!(start.elapsed() < Duration::from_secs(60), "{:?}", start.elapsed());
}
