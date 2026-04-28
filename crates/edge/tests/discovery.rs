//! The search and the relationship scans, on data where the truth is known.

mod common;

use common::{market, planted, program};
use edge::backtest::{sharpe, simulate, targets};
use edge::data::build::{AssetInput, Options, build};
use edge::data::simulator::Planted;
use edge::data::{Class, Panel, Source, Unit};
use edge::discovery::relations::*;
use edge::discovery::search::{SearchOptions, run, trial_source};
use edge::discovery::symbolic::{SymbolicOptions, regress};
use edge::math::fp::exp;
use edge::math::process::ornstein_uhlenbeck;
use edge::math::random::Random;
use edge::math::stats::correlation;
use edge::validity::judge::{JudgeOptions, Verdict, judge, locked_start};

fn options(budget: usize, seed: u32) -> SearchOptions {
    SearchOptions { budget, population: 30, seed, ..Default::default() }
}

#[test]
fn a_search_repeats_and_counts_every_attempt_once() {
    let p = market(31, 15, 7.0);
    let a = run(&p, options(150, 9)).unwrap();
    assert_eq!(a.trials, run(&p, options(150, 9)).unwrap().trials);
    assert_eq!((a.trials.len(), a.history.len()), (150, 150));
    let distinct: std::collections::HashSet<&str> =
        a.trials.iter().map(|t| t.signal.as_str()).collect();
    assert_eq!(distinct.len(), 150);
    assert_ne!(a.trials, run(&p, options(150, 10)).unwrap().trials);
}

#[test]
fn a_search_cannot_see_the_locked_data() {
    let p = market(31, 15, 7.0);
    let (locked, days) = (locked_start(&p), p.days.len());
    let mut altered = p.clone();
    for c in &mut altered.columns {
        c.data
            .iter_mut()
            .enumerate()
            .filter(|(i, _)| i % days >= locked)
            .for_each(|(_, v)| *v *= 1.7);
    }
    let trials = |p: &Panel| run(p, options(120, 3)).unwrap().trials;
    assert_eq!(trials(&p), trials(&altered));
}

#[test]
fn candidates_give_the_same_result_from_their_source() {
    let p = market(31, 15, 7.0);
    let found = run(&p, options(100, 5)).unwrap();
    let panel = p.until(found.locked);
    for trial in found.finalists() {
        let c = program(&trial_source(trial, &found.options.spec));
        let t = targets::build(&c.evaluate(&panel), &panel, &c.ast.spec);
        let r = simulate::run(&t, &panel.market(), &c.ast.spec);
        assert!((sharpe(&r.net[260..]) - trial.sharpe).abs() < 1e-9, "{}", trial.signal);
    }
}

#[test]
fn a_planted_signal_is_found_and_survives() {
    let p = planted(8, 60, 12.0, Planted::Reversal, 0.06);
    let found = run(&p, options(200, 2)).unwrap();
    let best = program(&trial_source(found.finalists()[0], &found.options.spec));
    let settings = JudgeOptions {
        trials: found.trials.len(),
        history: Some(&found.history),
        quick: true,
        ..Default::default()
    };
    let (j, backtest) = judge(&best, &p, &settings).unwrap();
    assert_eq!(j.verdict, Verdict::Survives, "{}", j.summary);
    // It should follow the planted rule: buy stocks that fell against their peers.
    let rule = program("signal -demean(returns(close, 5))\nportfolio {\nvolatility 10%\n}");
    let t = targets::build(&rule.evaluate(&p), &p, &rule.ast.spec);
    let truth = simulate::run(&t, &p.market(), &rule.ast.spec).net;
    assert!(correlation(&backtest.returns[300..], &truth[300..]) > 0.5);
}

#[test]
fn bad_search_settings_are_explained() {
    let p = market(1, 5, 7.0);
    let fail = |o: SearchOptions| run(&p, o).err().expect("an error").to_string();
    assert!(fail(options(5, 1)).contains("budget"));
    let unknown = SearchOptions { families: vec!["magic".into()], ..options(50, 1) };
    assert!(fail(unknown).contains("\"magic\""));
    assert!(run(&p.until(600), options(50, 1)).err().unwrap().to_string().contains("five years"));
}

#[test]
fn symbolic_regression() {
    let mut rng = Random::new(4);
    let x: Vec<f64> = (0..600).map(|_| rng.normal()).collect();
    let z: Vec<f64> = (0..600).map(|_| rng.normal()).collect();
    let y: Vec<f64> =
        x.iter().zip(&z).map(|(x, z)| 2.0 * x * z + 1.0 + 0.1 * rng.normal()).collect();
    let quick = SymbolicOptions { generations: 12, ..Default::default() };
    let columns = [("x", x), ("z", z)];
    let front = regress(&columns, &y, &quick);
    assert!(front.iter().find(|f| f.size == 3).unwrap().test > 0.98);
    let random: Vec<f64> = (0..600).map(|_| rng.normal()).collect();
    assert!(regress(&columns, &random, &quick).last().unwrap().test < 0.02);
}

fn panel(series: Vec<(&str, Vec<f64>)>) -> Panel {
    let inputs = series
        .into_iter()
        .map(|(s, v)| {
            let rows = (12_000..).zip(v).map(|(d, v)| (d, vec![v])).collect();
            AssetInput::new(s, s, Class::Fx, rows)
        })
        .collect();
    build(inputs, Options::new("x", Source::Import, &[("close", Unit::Price)])).unwrap().panel
}

#[test]
fn pairs() {
    // B follows A over the long run, and C is on its own.
    let gap = ornstein_uhlenbeck(&mut Random::new(5), 1800, 25.0, 0.0, 0.35);
    let mut rng = Random::new(12);
    let (mut a, mut c) = (4.0, 4.0);
    let mut out = [vec![], vec![], vec![]];
    for g in gap {
        a += 0.01 * rng.normal();
        c += 0.01 * rng.normal();
        out[0].push(exp(a));
        out[1].push(exp(0.8 * a + 0.5 + g));
        out[2].push(exp(c));
    }
    let [a, b, c] = out;
    let p = panel(vec![("A", a), ("B", b), ("C", c)]);
    let found = scan_pairs(&p, 1800);
    assert_eq!((found[0].a.as_str(), found[0].b.as_str()), ("A", "B"));
    assert!(found[0].adjusted < 0.01 && found[1..].iter().all(|o| o.adjusted > 0.05));
    let full = pair_with_window(&p, "B", "A", 120).unwrap();
    assert!(full.metrics.sharpe > 1.0);
    let short = pair_with_window(&p.until(900), "B", "A", 120).unwrap();
    assert_eq!(short.returns, full.returns[..900]);
    assert!(trade_pair(&p, "A", "Z").is_err());
}

#[test]
fn one_asset_leading_another() {
    let mut rng = Random::new(3);
    let (mut a, mut b, mut last) = (100.0, 100.0, 0.0);
    let (mut lead, mut lag) = (vec![], vec![]);
    for _ in 0..900 {
        let r = 0.01 * rng.normal();
        a *= 1.0 + r;
        b *= 1.0 + 0.5 * last + 0.008 * rng.normal();
        last = r;
        lead.push(a);
        lag.push(b);
    }
    let found = lead_lag(&panel(vec![("LEAD", lead), ("LAG", lag)]), 900);
    assert_eq!((found[0].leader.as_str(), found[0].follower.as_str()), ("LEAD", "LAG"));
    assert!(found[0].adjusted < 1e-6 && found[1].adjusted > 0.01);
}

#[test]
fn features_and_premiums() {
    let none = market(6, 40, 8.0);
    let found = scan_features(&none, none.days.len());
    assert!(found.iter().filter(|f| f.adjusted < 0.05).count() <= 1);
    let p = planted(6, 60, 12.0, Planted::Momentum, 0.08);
    let model = factor_model(&p, p.days.len());
    assert!(model.premiums.iter().find(|x| x.name == "6-month return").unwrap().t > 2.0);
    assert!(model.components.explained[0] > 0.1);
}
