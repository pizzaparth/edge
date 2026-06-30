//! Which correction for the number of attempts keeps its promise when the attempts are related?
//!
//! No markets and no search here, only returns with a known truth: every attempt shares one factor
//! and has no skill, or one of them has some. A test at the 5% level should approve the best of
//! them in at most 5% of tries.

use edge::backtest::metrics::weekly;
use edge::math::random::Random;
use edge::validity::overfit::{History, superior_ability};
use edge::validity::sharpe::{Track, deflated, deflated_by, effective_trials};
use serde_json::{Value, json};

use crate::calibration::{RULES, share};
use crate::parallel;

const TRIES: u32 = 1000;
/// Seven years of daily returns.
const DAYS: usize = 1760;
const DAILY: f64 = 0.01;

/// p-values of the best attempt, by each rule.
fn once(count: usize, link: f64, skill: f64, seed: u32) -> [f64; 5] {
    let mut rng = Random::new(seed);
    let factor: Vec<f64> = (0..DAYS).map(|_| rng.normal()).collect();
    let mut history = History::default();
    let mut best: Option<(usize, Vec<f64>, f64)> = None;
    for i in 0..count {
        let mean = if i == 0 { skill * DAILY / 252f64.sqrt() } else { 0.0 };
        let row: Vec<f64> = factor
            .iter()
            .map(|f| mean + DAILY * (link.sqrt() * f + (1.0 - link).sqrt() * rng.normal()))
            .collect();
        history.push(&weekly(&row));
        let ratio = Track::of(&row).ratio;
        if best.as_ref().is_none_or(|b| ratio > b.2) {
            best = Some((i, row, ratio));
        }
    }
    let (chosen, row, _) = best.expect("at least one attempt");
    let ability = superior_ability(&history, Some(chosen), 200, seed);
    [
        1.0 - Track::of(&row).confidence_above(0.0),
        1.0 - deflated(&row, count).probability,
        1.0 - deflated_by(&row, effective_trials(&history)).probability,
        ability.chosen.expect("one was chosen"),
        ability.p,
    ]
}

pub fn run() -> Value {
    let mut cells = vec![];
    for count in [20, 150] {
        for link in [0.0, 0.5, 0.9] {
            for skill in [0.0, 1.5] {
                let p = parallel(TRIES, |i| once(count, link, skill, 9000 + i));
                let approves: Value = RULES
                    .iter()
                    .enumerate()
                    .map(|(r, name)| (name.to_string(), share(&p, |p| p[r] <= 0.05)))
                    .collect();
                cells.push(json!({
                    "attempts": count, "correlation": link, "skill": skill, "approves": approves,
                }));
            }
        }
    }
    json!({ "tries": TRIES, "days": DAYS, "cells": cells })
}
