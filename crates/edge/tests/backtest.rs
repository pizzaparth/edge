//! The two simulators against each other, accounting, and resampling.

mod common;

use common::{market, planted, signal};
use edge::backtest::resample::{monte_carlo, purged_splits, walk_forward};
use edge::backtest::targets::{build, rebalance_days};
use edge::backtest::{Backtest, Simulation, engine, measure, metrics, sharpe, simulate};
use edge::data::build::{AssetInput, Options};
use edge::data::simulator::Planted;
use edge::data::{Class, Panel, Source, Unit};
use edge::lang::{Rebalance, Spec, Weights};
use edge::math::random::Random;
use edge::math::stats::correlation;

/// The same market without splits and dividends, so both simulators see the same prices.
fn clean(mut p: Panel) -> Panel {
    p.actions.clear();
    p.columns.iter_mut().for_each(|c| c.quoted = None);
    p
}

/// Only closing prices, some of them not really quoted.
fn close_only(p: &Panel) -> Panel {
    let mut p = p.clone();
    p.columns.retain(|c| c.name != "open");
    p.fresh.iter_mut().enumerate().filter(|(i, _)| i % 37 == 5).for_each(|(_, f)| *f = 0);
    p
}

fn both(p: &Panel, s: &Spec) -> (Simulation, Backtest) {
    let t = build(&signal("close / lag(close, 20) - 1").evaluate(p), p, s);
    (simulate::run(&t, &p.market(), s), engine::run(&t, p, s))
}

fn any_spec(rng: &mut Random) -> Spec {
    Spec {
        weights: *rng.pick(&[Weights::Proportional, Weights::Rank, Weights::Equal]),
        neutral: rng.chance(0.5),
        long_only: rng.chance(0.5),
        volatility: *rng.pick(&[None, Some(0.1)]),
        leverage: *rng.pick(&[1.0, 3.0]),
        max_weight: *rng.pick(&[0.2, 1.0]),
        rebalance: *rng.pick(&[Rebalance::Daily, Rebalance::Weekly, Rebalance::Monthly]),
        cost: *rng.pick(&[0.0, 0.001]),
        impact: *rng.pick(&[0.0, 0.5]),
        borrow: *rng.pick(&[0.0, 0.01]),
        max_drawdown: *rng.pick(&[None, Some(0.05)]),
    }
}

#[test]
fn both_simulators_agree_under_every_setting() {
    let with_open = clean(market(11, 12, 5.0));
    let panels = [close_only(&with_open), with_open];
    let mut rng = Random::new(1);
    for i in 0..150 {
        let s = any_spec(&mut rng);
        let (fast, full) = both(&panels[i % 2], &s);
        assert_eq!(fast.start, full.start, "{s:?}");
        for d in 0..fast.net.len() {
            assert!((fast.net[d] - full.returns[d]).abs() < 1e-10, "day {d}, {s:?}");
            assert!((fast.gross[d] - full.gross[d]).abs() < 1e-10, "day {d}, {s:?}");
            assert!((fast.turnover[d] - full.turnover[d]).abs() < 1e-9, "day {d}, {s:?}");
        }
    }
    // Paying dividends in cash instead of reinvesting them makes only a tiny difference.
    let (fast, full) = both(&market(11, 12, 5.0), &Spec::default());
    assert!(correlation(&fast.net, &full.returns) > 0.9999);
    assert!(full.ledger.dividends != 0.0);
}

#[test]
fn profits_add_up_to_equity() {
    let p = market(11, 12, 5.0);
    let mut rng = Random::new(2);
    for _ in 0..60 {
        let r = both(&p, &any_spec(&mut rng)).1;
        let end = r.equity[r.equity.len() - 1];
        let profit = r.ledger.profit.iter().sum::<f64>() / edge::backtest::costs::CAPITAL;
        let compounded = r.returns.iter().fold(1.0, |e, x| e * (1.0 + x));
        assert!((end - 1.0 - profit).abs() < 1e-9);
        assert!((end - compounded).abs() < 1e-9);
    }
}

fn single(prices: &[f64]) -> Panel {
    let rows = (19_000..).zip(prices).map(|(d, v)| (d, vec![*v])).collect();
    let input = AssetInput::new("A", "A", Class::Other, rows);
    let options = Options::new("x", Source::Import, &[("close", Unit::Price)]);
    edge::data::build::build(vec![input], options).unwrap().panel
}

#[test]
fn a_hand_worked_example() {
    let p = single(&[100.0, 100.0, 110.0, 121.0]);
    let s = Spec { rebalance: Rebalance::Daily, cost: 0.01, ..Spec::default() };
    let r = engine::run(&build(&[1.0; 4], &p, &s), &p, &s);
    // Decide on day 0, buy at the close of day 1 and pay 1%, then earn 10%.
    assert_eq!(r.returns[0], 0.0);
    assert!((r.returns[1] + 0.01).abs() < 1e-12);
    // On day 2, 1.0 invested against 0.99 of equity earns 0.1, and a small trade restores 100%.
    let equity = 0.99 + 0.1;
    assert!((r.equity[2] - (equity - 0.01 * (1.1 - equity))).abs() < 1e-12);
    let first = r.trades[0];
    assert_eq!((first.day, first.shares, first.price, first.cost), (1, 10_000.0, 100.0, 10_000.0));
}

#[test]
fn orders_wait_for_the_next_quoted_price() {
    let p = close_only(&clean(market(11, 12, 5.0)));
    let days = p.days.len();
    let run = |rebalance| both(&p, &Spec { rebalance, ..Spec::default() }).1.trades;
    let daily = run(Rebalance::Daily);
    assert_eq!(daily.iter().map(|t| t.delay).min(), Some(1));
    assert!(daily.iter().all(|t| p.fresh[t.asset * days + t.day] == 1));
    assert!(run(Rebalance::Monthly).iter().any(|t| t.delay > 1));
}

#[test]
fn positions_in_failed_companies_are_closed() {
    let failed = |p: &Panel| p.delisted.iter().any(|d| *d >= 0);
    let p = (1..9).map(|seed| market(seed, 40, 5.0)).find(failed).expect("some company fails");
    let days = p.days.len();
    let r = both(&p, &Spec { weights: Weights::Equal, ..Spec::default() }).1;
    for (a, last) in p.delisted.iter().enumerate().filter(|(_, d)| **d >= 0) {
        let after = *last as usize + 1;
        assert!(after >= days || r.weights[a * days + after] == 0.0);
    }
    assert!(r.equity.iter().all(|v| v.is_finite()));
}

#[test]
fn limits_hold() {
    let p = clean(market(11, 12, 5.0));
    let days = p.days.len();
    let x = signal("close / lag(close, 20) - 1").evaluate(&p);
    let s = Spec { volatility: Some(0.15), leverage: 2.0, max_weight: 0.3, ..Spec::default() };
    let weights = build(&x, &p, &s).weights;
    for d in 0..days {
        let row: Vec<f64> = (0..12).map(|a| weights[a * days + d].abs()).collect();
        assert!(row.iter().all(|w| *w <= 0.3 + 1e-12));
        assert!(row.iter().sum::<f64>() <= 2.0 + 1e-12);
    }
    let free = Spec { volatility: Some(0.1), leverage: 10.0, max_weight: 10.0, ..Spec::default() };
    let r = both(&p, &free).1;
    assert!((measure(&r.returns[r.start..]).volatility - 0.1).abs() < 0.015);
    let careful = Spec {
        max_drawdown: Some(0.05),
        cost: 0.002,
        rebalance: Rebalance::Daily,
        ..Spec::default()
    };
    let r = both(&p, &careful).1;
    assert_eq!(r.gross_exposure[r.stops[0] + 3], 0.0);
}

#[test]
fn an_empty_account_stops_trading() {
    // Short an asset that triples: the loss is larger than the account.
    let p = single(&[1.0, 1.0, 1.0, 3.0, 3.0, 3.0]);
    let s = Spec { rebalance: Rebalance::Daily, ..Spec::default() };
    let t = build(&[-1.0; 6], &p, &s);
    let (fast, full) = (simulate::run(&t, &p.market(), &s), engine::run(&t, &p, &s));
    assert_eq!((fast.net[3], full.returns[3]), (-1.0, -1.0));
    assert_eq!((full.equity[5], fast.net[5]), (0.0, 0.0));
}

#[test]
fn statistics() {
    let r = [0.01, -0.02, 0.03, 0.0, -0.01];
    let m = measure(&r);
    assert!((m.total - (1.01 * 0.98 * 1.03 * 0.99 - 1.0)).abs() < 1e-12);
    assert!((m.max_drawdown + 0.02).abs() < 1e-12);
    assert_eq!(m.hit_rate, 0.5);
    let sd = (r.iter().map(|x| (x - 0.002) * (x - 0.002)).sum::<f64>() / 4.0).sqrt();
    assert!((m.sharpe - 0.002 / sd * 252f64.sqrt()).abs() < 1e-10);
    assert!((m.t - 0.002 / sd * 5f64.sqrt()).abs() < 1e-10);
    let years = metrics::yearly(&[0.1, 0.1, -0.5], &[0, 364, 365]);
    assert!((years[0].1 - 0.21).abs() < 1e-12);
    assert_eq!((years[0].0, years[1]), (1970, (1971, -0.5)));
}

#[test]
fn schedules() {
    // 2024-01-01 is a Monday.
    let monday = edge::data::date::parse("2024-01-01").unwrap();
    let days: Vec<i32> = (0..40).map(|i| monday + i).collect();
    let set = |rule| -> Vec<usize> {
        let flags = rebalance_days(&days, rule);
        (0..40).filter(|i| flags[*i]).collect()
    };
    assert_eq!(set(Rebalance::Weekly), [0, 7, 14, 21, 28, 35]);
    assert_eq!(set(Rebalance::Monthly), [0, 31]);
    assert_eq!(set(Rebalance::Daily).len(), 40);
}

#[test]
fn walk_forward_does_not_see_the_test_period() {
    let a: Vec<f64> =
        (0..400).map(|i| if i < 200 { 0.01 } else { -0.01 } + (i % 2) as f64 * 0.001).collect();
    let b: Vec<f64> = a.iter().map(|v| -v).collect();
    let w = walk_forward(&[a, b], 200, 200, 0);
    assert_eq!(w.folds[0].chosen, 0);
    assert!(w.folds[0].test_sharpe < 0.0);
    let w = walk_forward(&[vec![0.01; 1000]], 300, 100, 5);
    assert_eq!((w.folds.len(), w.returns.len()), (7, 695));
    assert!(w.folds.iter().all(|f| f.test.0 - f.train.1 == 5));
}

#[test]
fn purged_splits_leave_a_gap_on_both_sides() {
    let splits = purged_splits(600, 6, 2, 10, 20);
    assert_eq!(splits.len(), 15);
    for (train, test) in splits {
        for (a, b) in test {
            assert!(train.iter().all(|(from, to)| *to <= a - a.min(10) || *from >= b + 20));
        }
    }
}

#[test]
fn bootstrap_range_matches_theory() {
    let mut rng = Random::new(2);
    let x: Vec<f64> = (0..1500).map(|_| 0.0005 + 0.01 * rng.normal()).collect();
    let m = monte_carlo(&x, 500, 1);
    assert!(m.sharpe_low < sharpe(&x) && sharpe(&x) < m.sharpe_high);
    // The standard error of a yearly Sharpe ratio is close to 1 / sqrt(years).
    let error = (m.sharpe_high - m.sharpe_low) / 3.92;
    assert!((error - 1.0 / (1500.0f64 / 252.0).sqrt()).abs() < 0.06);
}

#[test]
fn a_planted_signal_pays() {
    let p = planted(4, 60, 10.0, Planted::Reversal, 0.05);
    let s = Spec { volatility: Some(0.1), leverage: 4.0, ..Spec::default() };
    let t = build(&signal("-demean(returns(close, 5))").evaluate(&p), &p, &s);
    let r = engine::run(&t, &p, &s);
    assert!(sharpe(&r.returns[r.start..]) > 1.5);
}
