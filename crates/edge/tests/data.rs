//! Data import, cleaning, calendars, and the simulator.

use edge::data::build::{AssetInput, IssueKind, Options, Rules, build};
use edge::data::calendar::*;
use edge::data::macros::{bond_price, load};
use edge::data::panel::returns_of;
use edge::data::simulator::{Simulation, simulate};
use edge::data::vintage::PointInTime;
use edge::data::{ActionKind, Class, Dataset, Panel, Source, Unit, csv, date, quality};
use edge::math::random::Random;

const X: f64 = f64::NAN;
const CLOSE: [(&str, Unit); 1] = [("close", Unit::Price)];

fn day(text: &str) -> i32 {
    date::parse(text).expect("a date")
}

fn same(a: &[f64], b: &[f64]) {
    assert_eq!(a.len(), b.len());
    for (x, y) in a.iter().zip(b) {
        assert!(x == y || (x.is_nan() && y.is_nan()), "{a:?} against {b:?}");
    }
}

fn closes(values: &[f64]) -> Vec<(i32, Vec<f64>)> {
    let start = day("2024-01-01");
    (start..).zip(values).filter(|(_, v)| !v.is_nan()).map(|(d, v)| (d, vec![*v])).collect()
}

#[test]
fn dates() {
    assert_eq!(day("1970-01-01"), 0);
    assert_eq!(date::format(day("2024-02-29")), "2024-02-29");
    for bad in ["2023-02-29", "2024-13-01", "2024-1-01", "01/02/2024", "", "2024-01-00"] {
        assert_eq!(date::parse(bad), None, "{bad}");
    }
    for d in (-200_000..200_000).step_by(37) {
        assert_eq!(date::parse(&date::format(d)), Some(d));
    }
}

#[test]
fn nyse_calendar() {
    let names = |y| nyse_holidays(y).into_iter().map(date::format).collect::<Vec<_>>();
    assert_eq!(
        names(2024),
        [
            "2024-01-01",
            "2024-01-15",
            "2024-02-19",
            "2024-03-29",
            "2024-05-27",
            "2024-06-19",
            "2024-07-04",
            "2024-09-02",
            "2024-11-28",
            "2024-12-25"
        ]
    );
    // New Year's Day 2022 fell on a Saturday and was not moved.
    assert!(!names(2022).contains(&"2021-12-31".to_string()));
    let count = |y: &str| {
        sessions(Calendar::Nyse, day(&format!("{y}-01-01")), day(&format!("{y}-12-31"))).len()
    };
    assert_eq!((count("2023"), count("2024")), (250, 252));

    let mut days = sessions(Calendar::Nyse, day("2015-01-01"), day("2019-12-31"));
    let gone = days.remove(100);
    let found = match_calendar(&days);
    assert_eq!(
        (found.calendar, found.missing, found.unexpected.len()),
        (Calendar::Nyse, vec![gone], 0)
    );
    assert_eq!(match_calendar(&sessions(Calendar::Always, 0, 400)).calendar, Calendar::Always);
}

fn with_actions(values: &[f64], actions: &[(&str, ActionKind, f64)]) -> Panel {
    let mut input = AssetInput::new("A", "A", Class::Equity, closes(values));
    input.actions = actions.iter().map(|(d, k, v)| (day(d), *k, *v)).collect();
    build(vec![input], Options::new("x", Source::Import, &CLOSE)).unwrap().panel
}

#[test]
fn corporate_actions() {
    let plain = with_actions(&[100.0, 110.0, 121.0, 133.1], &[]);
    let split =
        with_actions(&[100.0, 110.0, 60.5, 66.55], &[("2024-01-03", ActionKind::Split, 2.0)]);
    for (a, b) in returns_of(plain.prices(0)).iter().zip(returns_of(split.prices(0))).skip(1) {
        assert!((a - b).abs() < 1e-12);
    }
    assert_eq!(split.quotes().close[2], 60.5);
    let paid = with_actions(&[100.0, 98.0], &[("2024-01-02", ActionKind::Dividend, 2.0)]);
    assert!(returns_of(paid.prices(0))[1].abs() < 1e-12);
    // A later split must not change an earlier price.
    let prices = [100.0, 110.0, 60.0, 61.0];
    let later = with_actions(&prices, &[("2024-01-03", ActionKind::Split, 2.0)]);
    assert_eq!(later.prices(0)[..2], prices[..2]);
}

fn two(second: &[f64]) -> Dataset {
    let first: Vec<f64> = (1..=12).map(f64::from).collect();
    let asset = |s: &str, v: &[f64]| AssetInput::new(s, s, Class::Other, closes(v));
    let options = Options {
        rules: Rules { max_fill: 3, ..Rules::default() },
        ..Options::new("x", Source::Import, &CLOSE)
    };
    build(vec![asset("A", &first), asset("B", second)], options).unwrap()
}

#[test]
fn gaps_and_bad_prices() {
    let Dataset { panel, issues } = two(&[5.0, 6.0, X, X, X, X, X, 7.0, 8.0, 9.0, 9.0, 9.0]);
    same(&panel.prices(1)[..8], &[5.0, 6.0, 6.0, 6.0, 6.0, X, X, 7.0]);
    assert_eq!(panel.fresh[12..20], [1, 1, 0, 0, 0, 0, 0, 1]);
    let kinds: Vec<_> = issues.iter().map(|i| (i.kind, i.count)).collect();
    assert_eq!(kinds, [(IssueKind::Filled, 3), (IssueKind::Gap, 2)]);

    let late = [X, X, 5.0, 5.1, 5.2, 5.3, 5.4, 5.5, 5.6, 5.7, 5.8, 5.9];
    assert!(two(&late).panel.prices(1)[1].is_nan());
    let negative = [5.0, 6.0, -37.0, 7.0, 7.1, 7.2, 7.3, 7.4, 7.5, 7.6, 7.7, 7.8];
    let issue = &two(&negative).issues[0];
    assert_eq!((issue.asset.as_str(), issue.kind, issue.count), ("B", IssueKind::NonPositive, 1));
}

#[test]
fn point_in_time() {
    let mut p = PointInTime::default();
    p.add(10, 15, 1.0);
    p.add(10, 40, 2.0);
    p.add(20, 25, 3.0);
    assert_eq!([14, 15, 30].map(|d| p.latest(d)), [None, Some(1.0), Some(3.0)]);
    assert_eq!(p.as_of(30).into_iter().collect::<Vec<_>>(), [(10, 1.0), (20, 3.0)]);
    assert_eq!(p.as_of(40)[&10], 2.0);

    // Whatever arrives later, the answer for today stays the same.
    let mut rng = Random::new(1);
    for _ in 0..300 {
        let today = rng.below(80) as i32;
        let (mut all, mut past) = (PointInTime::default(), PointInTime::default());
        for _ in 0..rng.below(30) {
            let effective = rng.below(50) as i32;
            let known = effective + rng.below(30) as i32;
            let value = rng.uniform();
            all.add(effective, known, value);
            if known <= today {
                past.add(effective, known, value);
            }
        }
        assert_eq!(all.latest(today), past.latest(today));
        assert_eq!(all.as_of(today), past.as_of(today));
    }
}

#[test]
fn csv_layouts() {
    let wide = "Date,AAA,BBB\n2024-01-02,1,10\n2024-01-03,2,\n2024-01-04,3,12\n";
    let p = csv::import(wide, "mine").unwrap().panel;
    assert_eq!(p.assets.iter().map(|a| a.symbol.as_str()).collect::<Vec<_>>(), ["AAA", "BBB"]);
    assert_eq!(p.close(), [1.0, 2.0, 3.0, 10.0, 10.0, 12.0]);

    let long = "timestamp,ticker,open,high,low,close,volume,class,split\r\n\
        2024-01-02T16:00:00-05:00,\"A,B\",10,11,9,10,100,equity,\r\n\
        2024-01-03T16:00:00-05:00,\"A,B\",5,6,4,5.5,300,equity,2\r\n";
    let p = csv::import(long, "mine").unwrap().panel;
    assert_eq!((p.assets[0].symbol.as_str(), p.assets[0].class), ("A,B", Class::Equity));
    assert_eq!((p.close()[1], p.column("volume").unwrap()[1]), (11.0, 150.0));

    // Earnings for 2 January were published on 4 January.
    let late = "date,symbol,close,earnings,known\n2024-01-02,A,10,1.5,2024-01-04\n\
        2024-01-03,A,10,,\n2024-01-04,A,10,,\n2024-01-05,A,10,,\n";
    let p = csv::import(late, "mine").unwrap().panel;
    same(p.column("earnings").unwrap(), &[X, X, 1.5, 1.5]);
}

#[test]
fn csv_problems_are_explained() {
    for (text, message) in [
        ("a,b\n1,2\n3,4", "No date column"),
        ("date,A\n01/02/2024,1\n01/03/2024,2", "Line 2: \"01/02/2024\" is not a date"),
        ("date,A\n2024-02-30,1\n2024-03-01,2", "Line 2: \"2024-02-30\" is not a date"),
        ("date,A\n2024-01-01,1\n2024-01-01,2", "Line 3: this date appears twice"),
        ("date,A\n2024-01-01,1\n2024-01-02,abc", "Line 3: A is \"abc\""),
        ("date,symbol,close\n2024-01-01,A,1\n2024-01-01,A,2", "Line 3: A has this date twice"),
        ("date,symbol,close,known\n2024-01-05,A,1,2024-01-01\n2024-01-06,A,2,", "known before"),
        ("date,close,class\n2024-01-01,1,stock\n2024-01-02,2,stock", "class must be one of"),
        ("date,A\n2024-01-01,1", "at least two rows"),
        ("date,é\n2024-01-01€,1\n2024-01-02,3", "is not a date"),
    ] {
        let error = csv::import(text, "x").unwrap_err().to_string();
        assert!(error.contains(message), "{error}");
    }
}

#[test]
fn macro_dataset() {
    let Dataset { panel, issues } = load(include_str!("../../../data/macro/macro.csv")).unwrap();
    assert_eq!(panel.assets.len(), 20);
    assert_eq!(date::format(panel.days[0]), "1999-01-04");
    let oil = issues.iter().find(|i| i.kind == IssueKind::NonPositive).unwrap();
    assert_eq!((oil.asset.as_str(), oil.count), ("WTI", 1));
    assert!((bond_price(0.04, 0.04, 10.0) - 1.0).abs() < 1e-12);
    assert!((bond_price(0.04, 0.05, 10.0) - 0.92205).abs() < 1e-5);
}

#[test]
fn simulated_market() {
    let make =
        |seed| simulate(&Simulation { seed, assets: 30, years: 6.0, ..Default::default() }).panel;
    let a = make(5);
    assert_eq!(a.hash(), make(5).hash());
    assert_ne!(a.hash(), make(6).hash());
    assert!(a.actions.iter().any(|x| x.kind == ActionKind::Split));
    let markets: Vec<Panel> = (1..=5).map(make).collect();
    assert!(markets.iter().any(|p| p.delisted.iter().any(|d| *d >= 0)));

    let failed: Vec<String> =
        (0..30).filter(|i| a.delisted[*i] >= 0).map(|i| a.assets[i].symbol.clone()).collect();
    let alive = a.select(|x| !failed.contains(&x.symbol));
    assert!(quality::inspect(&alive, &[]).survivorship.unwrap().contains("Failed companies"));
}

#[test]
fn a_slice_hides_the_future() {
    let p = simulate(&Simulation { seed: 5, assets: 40, years: 8.0, ..Default::default() }).panel;
    let short = p.until(800);
    assert!(short.delisted.iter().all(|d| *d < 800));
    assert!(short.actions.iter().all(|a| a.day < 800));
    assert_eq!(short.prices(3), &p.prices(3)[..800]);
}

/// Every input that can change a result must change the fingerprint. `quoted` was once left out,
/// although the event-driven backtest trades at quoted prices.
#[test]
fn the_fingerprint_covers_every_input() {
    let p = simulate(&Simulation { seed: 5, assets: 6, years: 3.0, ..Default::default() }).panel;
    let original = p.hash();
    let close = p.columns.iter().position(|c| c.name == "close").unwrap();
    type Change = (&'static str, Box<dyn Fn(&mut Panel)>);
    let changes: Vec<Change> = vec![
        ("adjusted price", Box::new(move |p| p.columns[close].data[700] *= 1.0 + 1e-15)),
        (
            "quoted price",
            Box::new(move |p| p.columns[close].quoted.as_mut().unwrap()[700] *= 1.0 + 1e-15),
        ),
        ("missing quote", Box::new(move |p| p.columns[close].quoted.as_mut().unwrap()[7] = X)),
        ("no quotes", Box::new(move |p| p.columns[close].quoted = None)),
        ("unit", Box::new(|p| p.columns[4].unit = Unit::Number)),
        ("column name", Box::new(|p| p.columns[4].name = "shares".into())),
        ("column order", Box::new(|p| p.columns.swap(0, 1))),
        ("a column less", Box::new(|p| p.columns.truncate(4))),
        ("calendar", Box::new(|p| *p.days.last_mut().unwrap() += 1)),
        ("real price", Box::new(|p| p.fresh[10] ^= 1)),
        ("end of trading", Box::new(|p| p.delisted[2] = 300)),
        ("size of an action", Box::new(|p| p.actions[0].value *= 1.0 + 1e-15)),
        ("day of an action", Box::new(|p| p.actions[0].day += 1)),
        ("an action less", Box::new(|p| p.actions.truncate(p.actions.len() - 1))),
        ("asset class", Box::new(|p| p.assets[0].class = Class::Other)),
        ("symbol", Box::new(|p| p.assets[0].symbol = "Z".into())),
        ("source", Box::new(|p| p.source = Source::Import)),
        ("longest gap", Box::new(|p| p.rules.max_fill += 1)),
        ("coverage rule", Box::new(|p| p.rules.min_coverage = 0.1)),
        ("version of the rules", Box::new(|p| p.rules.version += 1)),
    ];
    let mut seen = std::collections::HashSet::from([original.clone()]);
    for (what, change) in changes {
        let mut copy = p.clone();
        change(&mut copy);
        assert!(seen.insert(copy.hash()), "{what} is not part of the fingerprint");
    }
    // The name and the notes are for people.
    let mut copy = p.clone();
    copy.name = "Another name".into();
    copy.notes.clear();
    assert_eq!(copy.hash(), original);
}

/// The price repeated over a gap must follow a split or dividend inside the gap.
#[test]
fn actions_on_days_without_a_price() {
    let start = day("2024-01-01");
    let load = |a: &[f64], actions: &[(i32, ActionKind, f64)]| {
        let mut first = AssetInput::new("A", "A", Class::Equity, closes(a));
        first.actions = actions.iter().map(|x| (start + x.0, x.1, x.2)).collect();
        let second = AssetInput::new("B", "B", Class::Equity, closes(&[1.0; 6]));
        build(vec![first, second], Options::new("x", Source::Import, &CLOSE)).unwrap()
    };
    let split = load(&[10.0, 10.0, X, X, 5.0, 5.5], &[(2, ActionKind::Split, 2.0)]).panel;
    same(&split.quotes().close[..6], &[10.0, 10.0, 5.0, 5.0, 5.0, 5.5]);
    same(split.prices(0), &[10.0, 10.0, 10.0, 10.0, 10.0, 11.0]);
    let paid = load(&[10.0, 10.0, X, X, 8.0, 8.8], &[(3, ActionKind::Dividend, 2.0)]).panel;
    same(&paid.quotes().close[..6], &[10.0, 10.0, 10.0, 8.0, 8.0, 8.8]);
    same(paid.prices(0), &[10.0, 10.0, 10.0, 10.0, 10.0, 11.0]);
    // A dividend as large as the price can only be a mistake.
    let absurd = load(&[10.0; 6], &[(3, ActionKind::Dividend, 10.0)]);
    assert!(absurd.panel.actions.is_empty());
    assert_eq!(absurd.issues[0].kind, IssueKind::Dividend);
}

/// A company that fails simply has no more rows in a file.
#[test]
fn prices_that_end_early_mean_that_trading_stopped() {
    let mut text = String::from("date,A,B,C\n");
    for d in 0..200 {
        let day = date::format(day("2020-01-01") + d);
        let b = if d < 100 { "5" } else { "" };
        // A pause at the end is not a failure.
        let c = if d < 180 { "7" } else { "" };
        text += &format!("{day},{},{b},{c}\n", 10 + d % 3);
    }
    let p = csv::import(&text, "x.csv").unwrap().panel;
    assert_eq!(p.delisted, [-1, 99, -1]);
}
