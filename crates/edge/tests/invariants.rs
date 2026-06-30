//! Facts that must hold for any market and any settings, checked on random ones.

use edge::backtest::{Backtest, engine, simulate, targets};
use edge::data::build::{AssetInput, Options, build, unit_of};
use edge::data::{ActionKind, Class, Panel, Source};
use edge::lang::{Rebalance, Spec, Weights};
use edge::math::random::Random;

const COLUMNS: [&str; 3] = ["open", "close", "volume"];

/// A market with gaps, splits, dividends, late listings, and failures.
fn inputs(rng: &mut Random) -> Vec<AssetInput> {
    let (assets, days) = (2 + rng.below(6), 80 + rng.below(200));
    // Weekends are left out.
    let calendar: Vec<i32> =
        (18_000..).filter(|d: &i32| (d + 3).rem_euclid(7) < 5).take(days).collect();
    (0..assets)
        .map(|a| {
            let name = format!("A{a}");
            let mut out = AssetInput::new(&name, &name, Class::Equity, vec![]);
            let mut price = 5.0 + 200.0 * rng.uniform();
            let from = if a == 0 || rng.chance(0.7) { 0 } else { rng.below(days / 2) };
            let to = if a == 0 || rng.chance(0.7) { days } else { days / 2 + rng.below(days / 2) };
            for (d, &day) in calendar.iter().enumerate().take(to).skip(from) {
                price *= 1.0 + (0.02 * rng.normal()).max(-0.5);
                if d > from && rng.chance(0.02) {
                    let ratio = *rng.pick(&[2.0, 3.0, 0.5]);
                    out.actions.push((day, ActionKind::Split, ratio));
                    price /= ratio;
                }
                if d > from && rng.chance(0.03) {
                    let cash = price * 0.02 * rng.uniform();
                    out.actions.push((day, ActionKind::Dividend, cash));
                    price -= cash;
                }
                if a > 0 && rng.chance(0.05) {
                    continue;
                }
                let open = price * (1.0 + 0.01 * rng.normal());
                out.rows.push((day, vec![open, price, 1e5 * (1.0 + rng.uniform())]));
            }
            out.delisted = (to < days).then(|| calendar[to - 1]);
            out
        })
        .filter(|a| !a.rows.is_empty())
        .collect()
}

fn panel(inputs: Vec<AssetInput>) -> Panel {
    let columns = COLUMNS.map(|c| (c, unit_of(c)));
    build(inputs, Options::new("x", Source::Import, &columns)).expect("a valid market").panel
}

fn spec(rng: &mut Random) -> Spec {
    Spec {
        weights: *rng.pick(&[Weights::Proportional, Weights::Rank, Weights::Equal]),
        neutral: rng.chance(0.5),
        long_only: rng.chance(0.3),
        volatility: *rng.pick(&[None, Some(0.1)]),
        leverage: *rng.pick(&[1.0, 2.0]),
        max_weight: *rng.pick(&[0.3, 1.0]),
        rebalance: *rng.pick(&[Rebalance::Daily, Rebalance::Weekly, Rebalance::Monthly]),
        cost: *rng.pick(&[0.0, 0.001]),
        impact: *rng.pick(&[0.0, 0.5]),
        borrow: *rng.pick(&[0.0, 0.05]),
        max_drawdown: *rng.pick(&[None, Some(0.05)]),
    }
}

/// One row of random numbers for each asset, with some of them missing.
fn signal(rng: &mut Random, p: &Panel) -> Vec<f64> {
    let cells = p.close().len();
    (0..cells).map(|_| if rng.chance(0.03) { f64::NAN } else { rng.normal() }).collect()
}

fn run(p: &Panel, signal: &[f64], s: &Spec) -> Backtest {
    engine::run(&targets::build(signal, p, s), p, s)
}

fn alike(a: &[f64], b: &[f64], what: &str) {
    for (d, (x, y)) in a.iter().zip(b).enumerate() {
        let equal = (x - y).abs() < 1e-8 * (1.0 + x.abs()) || (x.is_nan() && y.is_nan());
        assert!(equal, "{what}, day {d}: {x}, {y}");
    }
}

fn each(seed: u32, check: impl Fn(&mut Random, Vec<AssetInput>, Spec)) {
    let mut rng = Random::new(seed);
    for _ in 0..80 {
        let (market, s) = (inputs(&mut rng), spec(&mut rng));
        check(&mut rng, market, s);
    }
}

/// Stopping the data early must not change a single bit of what came before.
#[test]
fn the_past_does_not_depend_on_the_future() {
    each(1, |rng, market, s| {
        let p = panel(market);
        let (t, x) = (p.days.len(), signal(rng, &p));
        let whole = run(&p, &x, &s);
        let fast = simulate::run(&targets::build(&x, &p, &s), &p.market(), &s);
        for _ in 0..4 {
            let cut = 2 + rng.below(t - 2);
            let short: Vec<f64> = x.chunks_exact(t).flat_map(|r| &r[..cut]).copied().collect();
            let q = p.until(cut);
            assert_eq!(run(&q, &short, &s).equity, whole.equity[..cut], "{s:?}");
            let quick = simulate::run(&targets::build(&short, &q, &s), &q.market(), &s);
            assert_eq!(quick.net, fast.net[..cut], "{s:?}");
        }
    });
}

#[test]
fn the_books_balance() {
    each(2, |rng, market, s| {
        let p = panel(market);
        let t = p.days.len();
        let r = run(&p, &signal(rng, &p), &s);
        let l = &r.ledger;
        let end = r.equity[t - 1] * edge::backtest::costs::CAPITAL;
        if end == 0.0 {
            return;
        }
        // The same number, reached in three ways.
        assert!((l.equity() - end).abs() < 1e-3);
        let start = edge::backtest::costs::CAPITAL;
        assert!((start + l.profit.iter().sum::<f64>() - end).abs() < 1e-3);
        let spent: f64 = r.trades.iter().map(|t| t.shares * t.price + t.cost).sum();
        assert!((start - spent + l.dividends - l.borrowing - l.cash).abs() < 1e-3);
        assert!((r.trades.iter().map(|t| t.cost).sum::<f64>() - l.costs).abs() < 1e-6);
        for x in &r.trades {
            let real = p.fresh[x.asset * t + x.day] == 1;
            let gone = p.delisted[x.asset] >= 0 && x.day as i32 > p.delisted[x.asset];
            assert!(x.delay >= 1 && (real || gone), "{x:?}");
        }
    });
}

/// A split changes the number of shares and nothing else.
#[test]
fn an_extra_split_changes_nothing() {
    each(3, |rng, mut market, s| {
        let before = panel(market.clone());
        let x = signal(rng, &before);
        let a = rng.below(market.len());
        let ratio = *rng.pick(&[2.0, 5.0, 0.25]);
        let input = &mut market[a];
        let day = input.rows[rng.below(input.rows.len())].0;
        for (_, row) in input.rows.iter_mut().filter(|r| r.0 >= day) {
            row[0] /= ratio;
            row[1] /= ratio;
            row[2] *= ratio;
        }
        // Dividends are paid per share, so they shrink too.
        for x in input.actions.iter_mut().filter(|x| x.0 >= day && x.1 == ActionKind::Dividend) {
            x.2 /= ratio;
        }
        input.actions.insert(0, (day, ActionKind::Split, ratio));
        let after = panel(market);
        alike(&run(&before, &x, &s).equity, &run(&after, &x, &s).equity, "after a split");
        alike(before.close(), after.close(), "adjusted close");
    });
}

#[test]
fn the_order_of_the_assets_does_not_matter() {
    each(4, |rng, mut market, s| {
        let p = panel(market.clone());
        let x = signal(rng, &p);
        market.reverse();
        let q = panel(market);
        let y: Vec<f64> = x.chunks_exact(p.days.len()).rev().flatten().copied().collect();
        alike(&run(&p, &x, &s).equity, &run(&q, &y, &s).equity, "in reverse order");
    });
}

/// Prices in cents instead of dollars, with the volume in smaller units to match.
#[test]
fn the_unit_of_a_price_does_not_matter() {
    each(5, |rng, mut market, s| {
        let p = panel(market.clone());
        let x = signal(rng, &p);
        for input in &mut market {
            for (_, row) in &mut input.rows {
                row[0] *= 100.0;
                row[1] *= 100.0;
                row[2] /= 100.0;
            }
            let dividends = input.actions.iter_mut().filter(|x| x.1 == ActionKind::Dividend);
            dividends.for_each(|x| x.2 *= 100.0);
        }
        alike(&run(&p, &x, &s).equity, &run(&panel(market), &x, &s).equity, "in cents");
    });
}
