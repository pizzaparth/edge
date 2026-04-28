//! Turns syntax trees back into source code, and into plain English.

use super::ast::{BinaryOp, Expr, Kind, Rebalance, Spec, Strategy, Weights};
use crate::data::Class;

/// A number with at most this many significant digits, written as briefly as possible.
pub fn digits(v: f64, count: usize) -> String {
    let rounded: f64 = format!("{v:.*e}", count - 1).parse().expect("a printed number");
    rounded.to_string()
}

fn number(v: f64) -> String {
    digits(v, 12)
}

pub fn expression(e: &Expr) -> String {
    write(e, 0)
}

/// `outer` is the binding strength of what surrounds the expression.
fn write(e: &Expr, outer: u8) -> String {
    let wrap = |text: String, needed: bool| if needed { format!("({text})") } else { text };
    match &e.kind {
        Kind::Number(v) => wrap(number(*v), *v < 0.0 && outer > 5),
        Kind::Name(n) => n.clone(),
        Kind::Call(f, args) => {
            let args: Vec<String> = args.iter().map(|a| write(a, 0)).collect();
            format!("{f}({})", args.join(", "))
        }
        Kind::Not(x) => wrap(format!("not {}", write(x, 4)), outer > 3),
        Kind::Negate(x) => wrap(format!("-{}", write(x, 8)), outer > 5),
        Kind::Binary(op, l, r) => {
            let p = op.strength();
            let power = *op == BinaryOp::Pow;
            let left = write(l, if power || op.compares() { p + 1 } else { p });
            let right = write(r, if power { p } else { p + 1 });
            wrap(format!("{left} {} {right}", op.text()), p < outer)
        }
    }
}

fn percent(v: f64) -> String {
    format!("{}%", number(v * 100.0))
}

fn bps(v: f64) -> String {
    format!("{}bps", number(v * 10_000.0))
}

fn portfolio(s: &Spec) -> String {
    let d = Spec::default();
    let weights = match s.weights {
        Weights::Proportional => "proportional",
        Weights::Rank => "rank",
        Weights::Equal => "equal",
    };
    let mut lines = vec![format!("weights {weights}")];
    let mut add = |shown: bool, line: String| {
        if shown {
            lines.push(line);
        }
    };
    add(s.neutral, "neutral yes".into());
    add(s.long_only, "long_only yes".into());
    if let Some(v) = s.volatility {
        add(true, format!("volatility {}", percent(v)));
    }
    let usual = Spec::default_leverage(s.volatility);
    add(s.leverage != usual, format!("leverage {}", number(s.leverage)));
    add(s.max_weight != d.max_weight, format!("max_weight {}", percent(s.max_weight)));
    add(true, format!("rebalance {}", rebalance(s.rebalance)));
    add(true, format!("cost {}", bps(s.cost)));
    add(s.impact != 0.0, format!("impact {}", number(s.impact)));
    add(s.borrow != 0.0, format!("borrow {}", bps(s.borrow)));
    if let Some(v) = s.max_drawdown {
        add(true, format!("max_drawdown {}", percent(v)));
    }
    let body: Vec<String> = lines.iter().map(|l| format!("  {l}\n")).collect();
    format!("portfolio {{\n{}}}\n", body.concat())
}

pub fn rebalance(r: Rebalance) -> &'static str {
    match r {
        Rebalance::Daily => "daily",
        Rebalance::Weekly => "weekly",
        Rebalance::Monthly => "monthly",
    }
}

pub fn strategy(s: &Strategy) -> String {
    let clean = |t: &str| t.replace('"', "'").replace('\n', " ");
    let mut out = format!("strategy \"{}\"\n", clean(&s.name));
    if !s.hypothesis.is_empty() {
        out += &format!("because \"{}\"\n", clean(&s.hypothesis));
    }
    if !s.universe.is_empty() {
        let classes: Vec<&str> = s.universe.iter().copied().map(Class::name).collect();
        out += &format!("universe {}\n", classes.join(", "));
    }
    out.push('\n');
    for l in &s.lets {
        out += &format!("let {} = {}\n", l.name, expression(&l.value));
    }
    if !s.lets.is_empty() {
        out.push('\n');
    }
    out + &format!("signal {}\n\n{}", expression(&s.signal), portfolio(&s.spec))
}

fn days(e: Option<&Expr>) -> String {
    match e.map(|e| &e.kind) {
        None => "one day".into(),
        Some(Kind::Number(1.0)) => "one day".into(),
        Some(Kind::Number(n)) => format!("{} days", number(*n)),
        Some(_) => "some days".into(),
    }
}

/// Describe an expression in words, for reports.
pub fn explain(e: &Expr) -> String {
    match &e.kind {
        Kind::Number(v) => number(*v),
        Kind::Name(n) => match n.as_str() {
            "close" => "the closing price".into(),
            "volume" => "the volume".into(),
            "open" | "high" | "low" => format!("the {n} price"),
            _ => n.clone(),
        },
        Kind::Not(x) => format!("not ({})", explain(x)),
        Kind::Negate(x) => format!("the negative of {}", grouped(x)),
        Kind::Binary(op, l, r) => {
            as_growth(e).unwrap_or_else(|| format!("{} {} {}", grouped(l), op.words(), grouped(r)))
        }
        Kind::Call(f, args) => explain_call(f, args),
    }
}

fn explain_call(f: &str, args: &[Expr]) -> String {
    let word = |i: usize| args.get(i).map(explain).unwrap_or_default();
    let x = word(0);
    let n = days(args.get(1));
    let window = args.len() > 1;
    match f {
        "lag" => format!("{x} {n} ago"),
        "delta" => format!("the change in {x} over {n}"),
        "returns" => format!("the return of {x} over {n}"),
        "mean" if window => format!("the {n} average of {x}"),
        "mean" => format!("the average across assets of {x}"),
        "std" if window => format!("the {n} standard deviation of {x}"),
        "std" => format!("the spread across assets of {x}"),
        "rank" if window => format!("the position of {x} within its last {n}"),
        "rank" => format!("the rank among all assets of {x}"),
        "zscore" if window => format!("how unusual {x} is against its last {n}"),
        "zscore" => format!("how far {x} is from the average asset"),
        "demean" => format!("{x}, minus the average across assets"),
        "sum" => format!("the {n} total of {x}"),
        "ema" => format!("the {n} exponential average of {x}"),
        "median" => format!("the {n} median of {x}"),
        "highest" => format!("the {n} high of {x}"),
        "lowest" => format!("the {n} low of {x}"),
        "slope" => format!("the {n} trend of {x}"),
        "corr" => format!("the {} correlation between {x} and {}", days(args.get(2)), word(1)),
        "beta" => format!("the {} sensitivity of {x} to {}", days(args.get(2)), word(1)),
        "abs" => format!("the size of {x}"),
        "sign" => format!("the direction of {x}"),
        "min" => format!("the smaller of {x} and {}", word(1)),
        "max" => format!("the larger of {x} and {}", word(1)),
        "clip" => format!("{x}, limited to between {} and {}", word(1), word(2)),
        "if" => format!("(when {x}, {}, otherwise {})", word(1), word(2)),
        _ => format!("the {f} of {x}"),
    }
}

fn grouped(e: &Expr) -> String {
    let nested = matches!(e.kind, Kind::Binary(..)) && as_growth(e).is_none();
    if nested { format!("({})", explain(e)) } else { explain(e) }
}

/// Recognise `x / lag(x, n) - 1`, which reads better as a return.
fn as_growth(e: &Expr) -> Option<String> {
    let Kind::Binary(BinaryOp::Sub, ratio, one) = &e.kind else { return None };
    let Kind::Binary(BinaryOp::Div, x, before) = &ratio.kind else { return None };
    let Kind::Call(f, args) = &before.kind else { return None };
    (one.kind == Kind::Number(1.0) && f == "lag" && args.first() == Some(x))
        .then(|| format!("the return of {} over {}", explain(x), days(args.get(1))))
}

/// The signal with every name replaced by its definition, so that it stands alone.
pub fn inline(s: &Strategy) -> Expr {
    fn fill(e: &mut Expr, known: &[(String, Expr)]) {
        if let Kind::Name(n) = &e.kind
            && let Some((_, value)) = known.iter().find(|k| k.0 == *n)
        {
            *e = value.clone();
            return;
        }
        e.children_mut().into_iter().for_each(|c| fill(c, known));
    }
    let mut known: Vec<(String, Expr)> = vec![];
    for l in &s.lets {
        let mut value = l.value.clone();
        fill(&mut value, &known);
        known.push((l.name.clone(), value));
    }
    let mut signal = s.signal.clone();
    fill(&mut signal, &known);
    signal
}
