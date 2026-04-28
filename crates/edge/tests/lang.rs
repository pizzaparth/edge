//! The compiler: both backends against each other, and the messages people see.

mod common;

use common::{Programs, market, program, run_wasm, same, signal};
use edge::data::{Class, Panel, Source, Unit, build};
use edge::lang::diagnostic::Severity;
use edge::lang::program::market_schema;
use edge::lang::{Diagnostic, Rebalance, Weights, compile, parser, print};
use edge::math::stats::{quantile, ranks, std};

fn small() -> Panel {
    market(3, 8, 1.6)
}

/// The same market with holes, repeated values, and an asset that starts late.
fn rough() -> Panel {
    let mut p = small();
    let days = p.days.len();
    for c in &mut p.columns {
        for (i, v) in c.data.iter_mut().enumerate() {
            if i < 60 || (i * 7919) % 211 == 0 {
                *v = f64::NAN;
            } else if i % days % 50 > 44 {
                *v = v.round();
            }
        }
    }
    p
}

#[test]
fn both_backends_give_the_same_bits() {
    let mut programs = Programs::new(1);
    let panels = [small(), rough()];
    for i in 0..400 {
        let p = programs.next();
        let panel = &panels[i % 2];
        same(&run_wasm(&p, panel), &p.evaluate(panel));
    }
}

#[test]
fn a_shared_cache_changes_nothing() {
    let mut programs = Programs::new(2);
    let panel = rough();
    let mut cache = edge::lang::vm::Cache::new(20);
    for _ in 0..200 {
        let p = programs.next();
        same(&p.evaluate_with(&panel, &mut cache), &p.evaluate(&panel));
    }
}

#[test]
fn removing_the_future_never_changes_the_past() {
    let mut programs = Programs::new(3);
    let panel = rough();
    let t = panel.days.len();
    for _ in 0..300 {
        let p = programs.next();
        let cut = 50 + programs.rng.below(330);
        let (full, short) = (p.evaluate(&panel), p.evaluate(&panel.until(cut)));
        for a in 0..8 {
            same(&full[a * t..a * t + cut], &short[a * cut..(a + 1) * cut]);
        }
    }
}

#[test]
fn the_warm_up_is_long_enough() {
    // Dropping the first days must not remove a value after the warm-up. Exponential averages
    // never fully forget, but they too have a value by then.
    let mut programs = Programs::new(4);
    let panel = small();
    let t = panel.days.len();
    for _ in 0..200 {
        let p = programs.next();
        let drop = 1 + programs.rng.below(60);
        let (full, late) = (p.evaluate(&panel), p.evaluate(&panel.slice(drop, t)));
        if p.nodes
            .iter()
            .any(|n| matches!(n.op, edge::lang::ir::Op::Window(edge::lang::ir::Window::Ema, _)))
        {
            continue;
        }
        for d in p.warmup..t - drop {
            assert_eq!(
                late[d].is_nan(),
                full[d + drop].is_nan(),
                "{}",
                print::expression(&p.ast.signal)
            );
        }
        assert!(full[..p.warmup.min(t)].iter().all(|v| v.is_nan()));
    }
}

#[test]
fn printing_keeps_the_meaning() {
    let mut programs = Programs::new(5);
    for _ in 0..400 {
        let p = programs.next();
        let text = print::strategy(&p.ast);
        assert_eq!(program(&text).nodes, p.nodes, "{text}");
        assert_eq!(print::strategy(&parser::parse(&text).unwrap()), text);
    }
}

#[test]
fn functions_match_a_direct_calculation() {
    let panel = small();
    let t = panel.days.len();
    let returns = |c: &str| edge::data::panel::returns_of(&panel.column(c).unwrap()[..t]);
    let (r, v) = (returns("close"), returns("open"));
    let sum = |x: &[f64]| x.iter().sum::<f64>();
    let centre = |i: usize| i as f64 - 9.5;
    type Direct<'a> = Box<dyn Fn(&[f64], &[f64]) -> f64 + 'a>;
    let cases: Vec<(&str, Direct)> = vec![
        ("mean(R, 20)", Box::new(|x, _| sum(x) / 20.0)),
        ("median(R, 20)", Box::new(|x, _| quantile(x, 0.5))),
        ("rank(R, 20)", Box::new(|x, _| (ranks(x)[19] - 1.0) / 19.0)),
        ("zscore(R, 20)", Box::new(|x, _| (x[19] - sum(x) / 20.0) / std(x))),
        (
            "slope(R, 20)",
            Box::new(|x, _| {
                let top: f64 = x.iter().enumerate().map(|(i, v)| centre(i) * v).sum();
                top / (0..20).map(|i| centre(i) * centre(i)).sum::<f64>()
            }),
        ),
        (
            "beta(R, V, 20)",
            Box::new(|x, y| {
                let m = sum(y) / 20.0;
                let top: f64 = x.iter().zip(y).map(|(a, b)| a * (b - m)).sum();
                top / y.iter().map(|b| (b - m) * (b - m)).sum::<f64>()
            }),
        ),
    ];
    for (text, direct) in cases {
        let text = text.replace('R', "returns(close)").replace('V', "returns(open)");
        let out = signal(&text).evaluate(&panel);
        for d in 20..t {
            let want = direct(&r[d - 19..=d], &v[d - 19..=d]);
            assert!((out[d] - want).abs() < 1e-11 * want.abs().max(1.0), "{text}, day {d}");
        }
        assert!(out[19].is_nan());
    }
    let ranked = signal("rank(returns(close, 5))").evaluate(&panel);
    let mut day: Vec<f64> = (0..8).map(|a| ranked[a * t + 100]).collect();
    day.sort_by(f64::total_cmp);
    day.iter().enumerate().for_each(|(i, r)| assert!((r - i as f64 / 7.0).abs() < 1e-12));
}

#[test]
fn the_optimiser_shares_folds_and_fuses() {
    let p = program(
        "let r = close / lag(close, 20) - 1\n\
         signal (close / lag(close, 20) - 1) / std(r, 60) + r * 0 + r * 1",
    );
    let lags = p.nodes.iter().filter(|n| matches!(n.op, edge::lang::ir::Op::Lag(_))).count();
    assert_eq!(lags, 1);
    assert!(p.operations() < p.written);
    assert_eq!(p.to_wasm(&small()).stats.loops, 2);

    let p = signal("lag(lag(close, 3), 4) / close * (2 * 3 - 5)");
    assert_eq!(p.listing(), ["%0 = column close", "%1 = lag %0, 7", "%2 = div %1, %0"]);
    assert_eq!(p.warmup, 7);
}

fn first(source: &str) -> Diagnostic {
    compile(source, &market_schema()).1.swap_remove(0)
}

#[test]
fn messages_point_at_the_problem() {
    for (source, message, line, column) in [
        ("signal lag(close, -1) / close", "This looks 1 day into the future.", 1, 19),
        ("signal close + volume", "Cannot add a price and a volume.", 1, 8),
        ("signal close", "The signal is a price, so assets cannot be compared.", 1, 8),
        ("signal log(close)", "log needs a plain number, and this is a price.", 1, 12),
        ("signal clsoe / open", "\"clsoe\" is not defined.", 1, 8),
        ("let a = 1\nsignal zscroe(returns(close))", "no function called \"zscroe\"", 2, 8),
        ("signal mean(close, volume)", "The number of days must be fixed.", 1, 20),
        ("signal mean(close, 2.5) / close", "must be a whole number", 1, 20),
        ("signal mean(close, 5000) / close", "The longest window is 2520 days", 1, 20),
        ("let x = 2", "This strategy has no signal.", 1, 9),
        ("x = 3", "A line cannot start with \"x\".", 1, 1),
        ("signal (close / open", "Expected \")\" to close the bracket, found the end", 1, 21),
        ("signal close / open open", "Did not expect \"open\" here.", 1, 21),
        ("signal close > open", "This is true or false", 1, 8),
        ("signal 1 < close / open < 3", "Comparisons cannot be chained.", 1, 25),
        ("signal returns(close)\nportfolio {\n  volatilty 10%\n}", "not a portfolio setting", 3, 3),
        (
            "signal returns(close)\nportfolio { cost 60% }",
            "60% is outside the allowed range",
            2,
            18,
        ),
        ("strategy \"open", "This text has no closing quote.", 1, 10),
        ("signal close / 0", "This divides by zero.", 1, 16),
        ("signal 3", "The signal is the same number every day.", 1, 8),
        ("signal returns(close) @", "\"@\" has no meaning here.", 1, 23),
        ("signal returns(close)\nsignal returns(open)", "already has a \"signal\" line", 2, 1),
        ("signal 5x", "\"5x\" is not a number.", 1, 8),
        ("signal .", "A lone dot is not a number.", 1, 8),
    ] {
        let d = first(source);
        assert!(d.message.contains(message), "{source}: {}", d.message);
        assert_eq!((d.line, d.column), (line, column), "{source}");
    }
    assert_eq!(first("signal clsoe / open").hint.unwrap(), "Did you mean \"close\"?");
    assert_eq!(first("signl returns(close)").hint.unwrap(), "Did you mean \"signal\"?");
    // Browsers count UTF-16 units, and this symbol takes two of them.
    let d = first("strategy \"🙂\"\nsignal clsoe / open");
    assert_eq!((d.start, d.line, d.column), (21, 2, 8));
}

#[test]
fn every_bad_line_is_reported_once() {
    let (_, d) = compile("let a = foo\nlet b = close + volume\nsignal a / b", &market_schema());
    assert_eq!(d.iter().map(|d| d.line).collect::<Vec<_>>(), [1, 2]);
    let (p, d) = compile("let a = returns(close)\nsignal zscore(close)", &market_schema());
    assert!(p.is_some());
    assert!(d.len() == 2 && d.iter().all(|d| d.severity == Severity::Warning));
    let close = [("close".to_string(), Unit::Price)];
    let (_, d) = compile("signal close / open", &close);
    assert_eq!(d[0].message, "This dataset has no open.");
}

#[test]
fn hostile_input_is_refused_without_a_crash() {
    for source in [
        format!("signal {}close{}", "(".repeat(50_000), ")".repeat(50_000)),
        format!("signal {}1", "-".repeat(50_000)),
        format!("signal close{}", " / close".repeat(50_000)),
        format!("signal {}", "not ".repeat(50_000)),
    ] {
        assert!(compile(&source, &market_schema()).0.is_none());
    }
    // Random bytes must give a message, and never a panic.
    let mut rng = edge::math::random::Random::new(6);
    let parts = [
        "signal ",
        "close",
        "(",
        ")",
        "/",
        "\"",
        "\n",
        "let x = ",
        "é",
        "🙂",
        "%",
        "1",
        ".",
        "e",
        "bps",
        "portfolio {",
        "}",
        "<",
        "=",
        "lag",
        ",",
        "-",
        " ",
        "if",
        "#",
        "\r",
        "\0",
    ];
    for _ in 0..20_000 {
        let source: String = (0..rng.below(12)).map(|_| *rng.pick(&parts)).collect();
        compile(&source, &market_schema());
    }
}

const TREND: &str = "# trend
strategy \"Trend\"
because \"It keeps going.\"
universe equity
let trend = close / lag(close, 25%
  * 4 * 60) - 1
signal trend
  / std(returns(close), 20)
portfolio {
  weights rank
  neutral yes
  volatility 10%
  max_weight 25%
  rebalance monthly
  cost 2bps
}";

#[test]
fn a_whole_strategy() {
    let p = program(TREND);
    assert_eq!((p.ast.name.as_str(), p.ast.hypothesis.as_str()), ("Trend", "It keeps going."));
    assert_eq!((p.warmup, &p.ast.universe[..]), (60, &[Class::Equity][..]));
    let s = p.ast.spec;
    assert_eq!((s.weights, s.rebalance, s.neutral), (Weights::Rank, Rebalance::Monthly, true));
    assert_eq!((s.volatility, s.leverage, s.max_weight, s.cost), (Some(0.1), 4.0, 0.25, 0.0002));
    let words = print::explain(&print::inline(
        &parser::parse(&TREND.replace("25%\n  * 4 * 60", "60")).unwrap(),
    ));
    assert_eq!(
        words,
        "the return of the closing price over 60 days divided by the 20 days standard deviation of the return of the closing price over one day"
    );
    let fx = program("universe fx\nsignal returns(close)");
    assert!(fx.universe(&small()).unwrap_err().to_string().contains("no assets of class fx"));
}

#[test]
fn columns_from_a_file() {
    let rows = [1.0, 2.0, 3.0].map(|v| (v as i32, vec![v, v * 10.0])).to_vec();
    let input = build::AssetInput::new("A", "A", Class::Other, rows);
    let columns = [("close", Unit::Price), ("score", Unit::Number)];
    let options = build::Options::new("x", Source::Import, &columns);
    let panel = build::build(vec![input], options).unwrap().panel;
    let p =
        edge::lang::compile_or_explain("signal score - lag(score, 1)", &panel.schema()).unwrap();
    same(&p.evaluate(&panel), &[f64::NAN, 10.0, 10.0]);
}
