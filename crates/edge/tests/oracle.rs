//! The event-driven backtest against `oracle/backtest.py`, a second backtester that shares no
//! code with this one. It works in 40-digit decimals from a written list of rules.

use edge::backtest::costs::CAPITAL;
use edge::backtest::{engine, simulate, targets};
use edge::data::build::{AssetInput, Options, Rules, build};
use edge::data::{ActionKind, Class, Panel, Source, Unit};
use edge::lang::Spec;
use serde::Deserialize;

#[derive(Deserialize)]
struct Case {
    name: String,
    open: bool,
    assets: Vec<Listed>,
    signal: Vec<Vec<Option<f64>>>,
    spec: Spec,
    expected: Expected,
}

/// Day, open, close, and volume.
type Row = (i32, Option<f64>, Option<f64>, Option<f64>);

#[derive(Deserialize)]
struct Listed {
    rows: Vec<Row>,
    actions: Vec<(i32, String, f64)>,
    delisted: Option<i32>,
}

#[derive(Deserialize)]
struct Expected {
    equity: Vec<f64>,
    /// Day, asset, shares, price, and cost.
    trades: Vec<(usize, usize, f64, f64, f64)>,
    costs: f64,
    dividends: f64,
    borrowing: f64,
}

fn cases() -> Vec<Case> {
    serde_json::from_str(include_str!("oracle/cases.json")).expect("the oracle wrote these")
}

fn panel(case: &Case) -> Panel {
    let nan = |v: Option<f64>| v.unwrap_or(f64::NAN);
    let inputs = case.assets.iter().enumerate().map(|(i, a)| {
        let name = format!("A{i}");
        let rows = a.rows.iter().map(|&(day, open, close, volume)| {
            let mut row = vec![nan(close), nan(volume)];
            row.extend(case.open.then_some(nan(open)));
            (day, row)
        });
        let mut input = AssetInput::new(&name, &name, Class::Other, rows.collect());
        input.actions = a
            .actions
            .iter()
            .map(|(day, kind, value)| {
                let split = kind == "split";
                (*day, if split { ActionKind::Split } else { ActionKind::Dividend }, *value)
            })
            .collect();
        input.delisted = a.delisted;
        input
    });
    let mut columns = vec![("close", Unit::Price), ("volume", Unit::Volume)];
    columns.extend(case.open.then_some(("open", Unit::Price)));
    let options = Options {
        rules: Rules { min_coverage: 0.0, ..Rules::default() },
        ..Options::new("x", Source::Import, &columns)
    };
    build(inputs.collect(), options).expect("a valid market").panel
}

/// Relative to the size of the account, or of the number itself.
fn close(a: f64, b: f64, scale: f64) -> bool {
    (a - b).abs() <= 1e-9 * scale.max(b.abs())
}

#[test]
fn every_case_matches_the_second_backtester() {
    let mut wrong = vec![];
    for case in cases() {
        let p = panel(&case);
        let signal: Vec<f64> =
            case.signal.iter().flatten().map(|v| v.unwrap_or(f64::NAN)).collect();
        let r = engine::run(&targets::build(&signal, &p, &case.spec), &p, &case.spec);
        let want = &case.expected;
        if let Some(d) = (0..want.equity.len()).find(|&d| !close(r.equity[d], want.equity[d], 1.0))
        {
            wrong.push(format!(
                "{}: equity on day {d} is {}, not {}",
                case.name, r.equity[d], want.equity[d]
            ));
            continue;
        }
        let ledger = &r.ledger;
        for (what, got, want) in [
            ("costs", ledger.costs, want.costs),
            ("dividends", ledger.dividends, want.dividends),
            ("borrowing", ledger.borrowing, want.borrowing),
        ] {
            if !close(got, want, CAPITAL) {
                wrong.push(format!("{}: {what} are {got}, not {want}", case.name));
            }
        }
        // A trade of a millionth of a cent is rounding, and only one of the two may make it.
        let got: Vec<_> = r.trades.iter().filter(|t| (t.shares * t.price).abs() > 1e-4).collect();
        let want: Vec<_> = want.trades.iter().filter(|t| (t.2 * t.3).abs() > 1e-4).collect();
        let same = got.len() == want.len()
            && got.iter().zip(&want).all(|(g, w)| {
                (g.day, g.asset) == (w.0, w.1)
                    && close(g.shares * g.price, w.2 * w.3, CAPITAL)
                    && close(g.price, w.3, 0.0)
                    && close(g.cost, w.4, CAPITAL)
            });
        if !same {
            wrong.push(format!("{}: the trades differ", case.name));
        }
    }
    assert!(wrong.is_empty(), "{} problems\n{}", wrong.len(), wrong.join("\n"));
}

/// The fast simulator reinvests dividends instead of paying them in cash, so it is compared on
/// the markets that have none.
#[test]
fn the_fast_simulator_matches_it_too() {
    let mut compared = 0;
    for case in cases() {
        if case.assets.iter().flat_map(|a| &a.actions).any(|a| a.1 == "dividend") {
            continue;
        }
        let p = panel(&case);
        let signal: Vec<f64> =
            case.signal.iter().flatten().map(|v| v.unwrap_or(f64::NAN)).collect();
        let t = targets::build(&signal, &p, &case.spec);
        let mut equity = 1.0;
        for (d, r) in simulate::run(&t, &p.market(), &case.spec).net.iter().enumerate() {
            equity *= 1.0 + r;
            let want = case.expected.equity[d];
            assert!(close(equity, want, 1.0), "{}, day {d}: {equity}, not {want}", case.name);
        }
        compared += 1;
    }
    assert!(compared > 20);
}
