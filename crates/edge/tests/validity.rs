//! The referee: does it catch luck, leaks, and overfitting, and does it let real effects through?

mod common;

use common::{market, planted, program};
use edge::backtest::{metrics::weekly, sharpe};
use edge::data::Panel;
use edge::data::simulator::Planted;
use edge::lang::parser::parse;
use edge::math::random::Random;
use edge::validity::judge::{Check, JudgeOptions, Judgement, Status, Verdict, decide, judge};
use edge::validity::leakage::detect;
use edge::validity::overfit::*;
use edge::validity::robustness::neighbours;
use edge::validity::sharpe::*;

fn noise(rng: &mut Random, n: usize, mean: f64) -> Vec<f64> {
    (0..n).map(|_| mean + 0.01 * rng.normal()).collect()
}

fn history(rows: impl IntoIterator<Item = Vec<f64>>) -> History {
    let mut h = History::default();
    rows.into_iter().for_each(|r| h.push(&r.iter().map(|v| *v as f32).collect::<Vec<_>>()));
    h
}

#[test]
fn deflated_sharpe_ratio() {
    // The worked example of Bailey and Lopez de Prado (2014): a Sharpe ratio of 2.5, 100 trials
    // with variance 1/2, and five years of 250 days.
    let benchmark = expected_maximum(100.0, 0.5 / 250.0);
    assert!((benchmark - 0.1132).abs() < 1e-4);
    let track = Track { ratio: 2.5 / 250f64.sqrt(), n: 1250.0, skew: -3.0, kurtosis: 10.0 };
    assert!((track.confidence_above(benchmark) - 0.9004).abs() < 1e-3);

    let mut rng = Random::new(1);
    let best = |rng: &mut Random| (0..200).map(|_| rng.normal()).fold(f64::MIN, f64::max);
    let average = (0..4000).map(|_| best(&mut rng)).sum::<f64>() / 4000.0;
    assert!((expected_maximum(200.0, 1.0) - average).abs() < 0.04);
}

#[test]
fn the_best_of_many_random_strategies_does_not_pass() {
    let mut rng = Random::new(2);
    let mut passes = 0;
    for _ in 0..100 {
        let all: Vec<Vec<f64>> = (0..60).map(|_| noise(&mut rng, 800, 0.0)).collect();
        let best = all.iter().max_by(|a, b| sharpe(a).total_cmp(&sharpe(b))).unwrap();
        // Tested alone, it looks convincing.
        assert!(Track::of(best).confidence_above(0.0) > 0.8);
        passes += usize::from(deflated(best, 60).probability > 0.95);
    }
    assert!(passes <= 10, "{passes}");
}

#[test]
fn copies_count_once() {
    let mut rng = Random::new(3);
    let one = noise(&mut rng, 500, 0.0);
    let copies: Vec<Vec<f64>> =
        (0..50).map(|_| one.iter().map(|v| v + 1e-5 * rng.normal()).collect()).collect();
    assert!(effective_trials(&history(copies)) < 1.5);
    let separate: Vec<Vec<f64>> = (0..50).map(|_| noise(&mut rng, 500, 0.0)).collect();
    assert!(effective_trials(&history(separate)) > 47.0);
}

#[test]
fn track_record_length() {
    let mut rng = Random::new(4);
    let mut need = |mean| Track::of(&noise(&mut rng, 5000, mean)).days_needed();
    assert!(need(0.0004).unwrap() > need(0.001).unwrap());
    assert_eq!(need(-0.001), None);
}

#[test]
fn tests_on_all_attempts() {
    let mut rng = Random::new(5);
    let mut set = |count, n, winner: Option<usize>| {
        history((0..count).map(|i| noise(&mut rng, n, if winner == Some(i) { 0.003 } else { 0.0 })))
    };
    let random = (0..10).map(|_| overfitting(&set(40, 480, None), 50.4).probability).sum::<f64>();
    assert!((random / 10.0 - 0.5).abs() < 0.15, "{random}");
    let real = overfitting(&set(40, 480, Some(7)), 50.4);
    assert_eq!(real.points.len(), 924);
    assert!(real.probability < 0.02);

    let false_alarms =
        (0..60).filter(|i| superior_ability(&set(20, 300, None), None, 200, *i).p < 0.05).count();
    assert!(false_alarms <= 8, "{false_alarms}");
    let skilled = superior_ability(&set(20, 300, Some(3)), Some(3), 400, 1);
    assert!(skilled.p < 0.02 && skilled.chosen.unwrap() < 0.02);
}

#[test]
fn adjusted_p_values_match_statsmodels() {
    let all: serde_json::Value =
        serde_json::from_str(include_str!("fixtures/reference.json")).unwrap();
    let list = |k: &str| -> Vec<f64> {
        all["multiple"][k].as_array().unwrap().iter().map(|v| v.as_f64().unwrap()).collect()
    };
    let p = list("p");
    for (got, want) in
        [(bonferroni(&p), "bonferroni"), (holm(&p), "holm"), (false_discovery(&p), "bh")]
    {
        got.iter().zip(list(want)).for_each(|(a, b)| assert!((a - b).abs() < 1e-12));
    }
}

#[test]
fn leaks_are_caught() {
    let p = market(21, 30, 8.0);
    let days = |p: &Panel| p.days.len();
    let tomorrow = |p: &Panel| -> Vec<f64> {
        let (c, n) = (p.close(), days(p));
        (0..c.len()).map(|i| if i % n + 1 < n { c[i + 1] / c[i] - 1.0 } else { f64::NAN }).collect()
    };
    assert!(detect(tomorrow, &p, 4).changed > 0.0);
    // Scaling by an average over all days is an easy mistake to miss.
    let scaled = |p: &Panel| -> Vec<f64> {
        let m = edge::math::stats::mean(p.close());
        p.close().iter().map(|v| v / m - 1.0).collect()
    };
    assert!(detect(scaled, &p, 4).changed > 0.0);
    let honest = program("signal returns(close, 5)");
    assert_eq!(detect(|p| honest.evaluate(p), &p, 4).changed, 0.0);
}

#[test]
fn nearby_versions_change_settings_and_not_structure() {
    let ast = parse("let n = 0.5\nsignal n * (close / lag(close, 20) - 1)").unwrap();
    let changes: Vec<String> = neighbours(&ast).into_iter().map(|n| n.0).collect();
    assert_eq!(changes, ["0.5 to 0.4", "0.5 to 0.6", "20 to 16", "20 to 24"]);
}

const MOMENTUM: &str = "strategy \"Residual momentum\"
signal rank(sum(demean(returns(close)), 60))
portfolio {
  weights rank
  neutral yes
  volatility 10%
  cost 1bps
}";

fn verdict(panel: &Panel, trials: usize, quick: bool) -> Judgement {
    let options = JudgeOptions { trials, quick, ..Default::default() };
    judge(&program(MOMENTUM), panel, &options).unwrap().0
}

#[test]
fn a_real_effect_survives_and_the_same_rule_fails_without_it() {
    let real = verdict(&planted(4, 60, 14.0, Planted::Momentum, 0.05), 5, false);
    assert_eq!(real.verdict, Verdict::Survives, "{:#?}", real.checks);
    let survivorship = real.checks.iter().find(|c| c.id == "survivorship").unwrap();
    assert_eq!(survivorship.status, Status::Pass);
    assert_eq!(verdict(&market(21, 30, 8.0), 5, false).verdict, Verdict::Rejected);
}

#[test]
fn more_attempts_raise_the_bar() {
    let p = market(21, 30, 8.0);
    let (few, many) = (verdict(&p, 1, true).deflated, verdict(&p, 1000, true).deflated);
    assert_eq!(few.observed, many.observed);
    assert!(many.hurdle > few.hurdle && many.probability < few.probability);
}

#[test]
fn verdict_rules() {
    let check = |status, core| Check {
        id: "x".into(),
        title: "X".into(),
        question: String::new(),
        finding: String::new(),
        status,
        core,
    };
    use Status::{Fail, Pass, Skip, Warn};
    for (checks, want) in [
        (vec![(Pass, true), (Fail, true)], Verdict::Rejected),
        (vec![(Pass, true), (Warn, true)], Verdict::Inconclusive),
        (vec![(Pass, true), (Skip, true), (Fail, false)], Verdict::Survives),
        (vec![(Pass, true), (Fail, false), (Fail, false)], Verdict::Inconclusive),
    ] {
        let checks: Vec<Check> = checks.into_iter().map(|(s, c)| check(s, c)).collect();
        assert_eq!(decide(&checks).0, want);
    }
}

#[test]
fn too_little_data_is_explained() {
    let short = market(21, 30, 8.0).until(200);
    let error = judge(&program(MOMENTUM), &short, &JudgeOptions::default()).err().unwrap();
    assert!(error.to_string().contains("too little data"));
    assert_eq!(weekly(&[0.1; 12]).len(), 2);
}

/// The chosen attempt is judged against the luckiest of all of them, whichever one it is.
#[test]
fn the_chosen_attempt_is_compared_with_the_luckiest() {
    let mut rng = Random::new(5);
    let mut passes = 0;
    for seed in 0..80 {
        let mut history = History::default();
        let mut best = (0, f64::NEG_INFINITY);
        for i in 0..40 {
            let row: Vec<f32> = (0..250).map(|_| (0.01 * rng.normal()) as f32).collect();
            let z = edge::backtest::sharpe(&row.iter().map(|v| f64::from(*v)).collect::<Vec<_>>());
            if z > best.1 {
                best = (i, z);
            }
            history.push(&row);
        }
        let p = superior_ability(&history, Some(best.0), 200, seed).chosen.unwrap();
        passes += usize::from(p < 0.05);
        // Any other attempt looks worse than the best one.
        let other = superior_ability(&history, Some((best.0 + 1) % 40), 200, seed).chosen.unwrap();
        assert!(other >= p);
    }
    // On short histories this test approves the best of 40 lucky attempts in 9% of tries instead of
    // 5%, which is about 7 of 80. That is why the verdict does not rest on it.
    assert!(passes <= 14, "{passes} of 80");
}

#[test]
fn periods_follow_each_other_and_never_overlap() {
    use edge::validity::rolling::periods;
    let p = periods(5000, 1000);
    assert_eq!(p.last(), Some(&(4000, 5000)));
    assert_eq!(p.len(), 5);
    assert!(p.windows(2).all(|w| w[0].1 == w[1].0));
    assert!(p.iter().all(|(cut, stop)| *cut >= 1000 && *cut == stop * 4 / 5));
    assert!(periods(1100, 1000).is_empty());
}

#[test]
fn rolling_choices_use_only_the_past() {
    use edge::validity::rolling::Rolling;
    let p = market(21, 5, 8.0);
    // One version is good until day 1000 and bad after it. The other is the opposite.
    let noise = |d: usize| if d.is_multiple_of(2) { 0.001 } else { -0.001 };
    let version = |sign: f64| {
        (0..1600).map(|d| (if d < 1000 { sign } else { -sign }) * 0.001 + noise(d)).collect()
    };
    let versions = [("early".to_string(), version(1.0)), ("late".to_string(), version(-1.0))];
    let r = Rolling::choosing(&versions, &p, 0, 1600).unwrap();
    // In hindsight "late" is right for the days after 1000, but nobody could know that then.
    let fold = r.folds.iter().find(|f| f.from == edge::data::date::format(p.days[1024])).unwrap();
    assert_eq!(fold.chosen, "early");
    assert!(fold.train > 0.0 && fold.test < 0.0);
}

/// The repeats of a search must not change when the days after them do.
#[test]
fn repeated_searches_do_not_see_the_future() {
    use edge::discovery::nested::{Nested, run};
    use edge::discovery::search::SearchOptions;
    let p = planted(7, 20, 12.0, Planted::Reversal, 0.05);
    let options = SearchOptions { budget: 40, population: 12, ..Default::default() };
    let whole = run(&p, &options).unwrap().unwrap();
    assert!(whole.searched && whole.folds.len() >= 3);
    // Damage every price after the first repeat has ended.
    let mut nested = Nested::new(&p, &options);
    while nested.progress().0 == 0 {
        nested.step().unwrap();
    }
    let end = &whole.folds[0].to;
    let mut q = p.clone();
    let (t, day) = (q.days.len(), edge::data::date::parse(end).unwrap());
    let from = q.days.partition_point(|d| *d <= day);
    for c in &mut q.columns {
        for row in c.data.chunks_exact_mut(t) {
            row[from..].iter_mut().for_each(|v| *v *= 3.0);
        }
    }
    let damaged = run(&q, &options).unwrap().unwrap();
    assert_eq!(damaged.folds[0].chosen, whole.folds[0].chosen);
    assert_eq!(damaged.folds[0].test, whole.folds[0].test);
}

/// Each strategy that has seen the locked years makes them worth less to the next one.
#[test]
fn looking_again_raises_the_bar() {
    let p = planted(4, 60, 14.0, Planted::Momentum, 0.02);
    let look = |openings| {
        let options = JudgeOptions { openings, quick: true, ..Default::default() };
        let j = judge(&program(MOMENTUM), &p, &options).unwrap().0;
        let check = j.checks.into_iter().find(|c| c.id == "locked").unwrap();
        (check.status, check.finding)
    };
    let (first, thousandth) = (look(1), look(1000));
    assert!(!first.1.contains("shown these years"));
    assert!(thousandth.1.contains("1,000 strategies"), "{}", thousandth.1);
    assert_eq!((first.0, thousandth.0), (Status::Pass, Status::Warn), "{}", thousandth.1);
}

/// A list without any failed company was drawn up with hindsight, and no test can undo that.
#[test]
fn a_list_of_survivors_is_never_approved() {
    let p = planted(4, 60, 14.0, Planted::Momentum, 0.05);
    let alive: Vec<String> =
        (0..60).filter(|a| p.delisted[*a] < 0).map(|a| p.assets[a].symbol.clone()).collect();
    let listed = p.select(|a| alive.contains(&a.symbol));
    let j = verdict(&listed, 5, true);
    assert_eq!(j.verdict, Verdict::Inconclusive, "{}", j.summary);
    assert!(j.summary.contains("includes the failures"), "{}", j.summary);
}

/// Copies of one strategy are one attempt, and separate strategies are many.
#[test]
fn related_attempts_count_for_less() {
    use edge::validity::sharpe::effective_trials;
    let mut rng = Random::new(8);
    let one = noise(&mut rng, 600, 0.0);
    let copies = history((0..50).map(|_| one.clone()));
    let separate = history((0..50).map(|_| noise(&mut rng, 600, 0.0)));
    assert!(effective_trials(&copies) < 1.01);
    assert!(effective_trials(&separate) > 48.0);

    let p = market(6, 20, 8.0);
    let judged = |h: &History| {
        // 70 earlier attempts are only a number, so they count in full.
        let options =
            JudgeOptions { trials: 120, history: Some(h), quick: true, ..Default::default() };
        judge(&program(MOMENTUM), &p, &options).unwrap().0
    };
    let j = judged(&copies);
    assert!((j.deflated.independent - 71.0).abs() < 0.01 && j.trials == 120);
    let luck = j.checks.iter().find(|c| c.id == "luck").unwrap();
    assert!(
        luck.finding.contains("The 120 attempts are related, and count as 71."),
        "{}",
        luck.finding
    );
    assert!(judged(&separate).deflated.hurdle > j.deflated.hurdle);
}
