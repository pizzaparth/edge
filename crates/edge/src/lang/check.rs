//! Type, dimension, and causality checks. Lowers the syntax tree to the IR in the same walk.

use std::collections::{HashMap, HashSet};

use super::ast::{BinaryOp, Expr, Kind, Strategy};
use super::diagnostic::{Problem, Severity};
use super::functions::{FUNCTIONS, find};
use super::ir::{Cross, Graph, Point, Window};
use super::print::digits;
use crate::data::Unit;

/// Powers of price and volume. Both zero means a plain number.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Dimension {
    price: f64,
    volume: f64,
}

const PLAIN: Dimension = Dimension { price: 0.0, volume: 0.0 };

impl Dimension {
    fn of(unit: Unit) -> Dimension {
        match unit {
            Unit::Price => Dimension { price: 1.0, volume: 0.0 },
            Unit::Volume => Dimension { price: 0.0, volume: 1.0 },
            Unit::Number => PLAIN,
        }
    }

    fn plus(self, other: Dimension, sign: f64) -> Dimension {
        Dimension {
            price: self.price + sign * other.price,
            volume: self.volume + sign * other.volume,
        }
    }

    fn times(self, n: f64) -> Dimension {
        Dimension { price: self.price * n, volume: self.volume * n }
    }
}

impl std::fmt::Display for Dimension {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        let part = |n: f64, name: &str| match n {
            0.0 => None,
            1.0 => Some(name.to_string()),
            _ => Some(format!("{name}^{}", digits(n, 3))),
        };
        match (self.price, self.volume) {
            (0.0, 0.0) => f.write_str("a plain number"),
            (1.0, 0.0) => f.write_str("a price"),
            (0.0, 1.0) => f.write_str("a volume"),
            (1.0, 1.0) => f.write_str("an amount of money"),
            (p, v) => {
                let parts: Vec<String> =
                    [part(p, "price"), part(v, "volume")].into_iter().flatten().collect();
                f.write_str(&parts.join(" times "))
            }
        }
    }
}

#[derive(Clone, Copy)]
struct Value {
    id: usize,
    dim: Dimension,
    /// True or false, and not a number.
    truth: bool,
}

/// `None` means that the cause was already reported elsewhere.
type Checked<T> = Result<T, Option<Problem>>;

fn fail<T>(message: impl Into<String>, at: &Expr) -> Checked<T> {
    Err(Some(Problem::new(message, at.span)))
}

fn fail_with<T>(message: impl Into<String>, at: &Expr, hint: impl Into<String>) -> Checked<T> {
    Err(Some(Problem::new(message, at.span).hint(hint)))
}

/// The longest window, about ten years.
const LONGEST: f64 = 2520.0;

pub struct Checker<'a> {
    pub graph: Graph,
    pub issues: Vec<(Problem, Severity)>,
    columns: &'a [(String, Unit)],
    names: HashMap<String, Option<Value>>,
    used: HashSet<String>,
}

impl<'a> Checker<'a> {
    pub fn new(columns: &'a [(String, Unit)]) -> Checker<'a> {
        Checker {
            graph: Graph::default(),
            issues: vec![],
            columns,
            names: HashMap::new(),
            used: HashSet::new(),
        }
    }

    /// Returns the node that holds the signal, or nothing if there were errors.
    pub fn strategy(&mut self, ast: &Strategy) -> Option<usize> {
        for l in &ast.lets {
            if self.columns.iter().any(|c| c.0 == l.name) {
                let message = format!("\"{}\" is already a column of the data.", l.name);
                self.report(Problem::new(message, l.span), Severity::Error);
            }
            let value = self.expression(&l.value);
            let value = self.keep(value);
            self.names.insert(l.name.clone(), value);
        }
        let signal = self.signal(&ast.signal);
        let signal = self.keep(signal)?;
        if self.issues.iter().any(|i| i.1 == Severity::Error) {
            return None;
        }
        for l in &ast.lets {
            if !self.used.contains(&l.name) {
                let message = format!("\"{}\" is never used.", l.name);
                self.report(Problem::new(message, l.span), Severity::Warning);
            }
        }
        Some(signal.id)
    }

    fn signal(&mut self, e: &Expr) -> Checked<Value> {
        let v = self.expression(e)?;
        self.need_number(v, e)?;
        if self.graph.value(v.id).is_some() {
            return fail("The signal is the same number every day.", e);
        }
        if v.dim != PLAIN {
            return fail_with(
                format!("The signal is {}, so assets cannot be compared.", v.dim),
                e,
                "Divide by something with the same unit, or use rank(...) or zscore(...).",
            );
        }
        Ok(v)
    }

    fn report(&mut self, problem: Problem, severity: Severity) {
        self.issues.push((problem, severity));
    }

    fn keep(&mut self, result: Checked<Value>) -> Option<Value> {
        match result {
            Ok(v) => Some(v),
            Err(problem) => {
                if let Some(problem) = problem {
                    self.report(problem, Severity::Error);
                }
                None
            }
        }
    }

    fn expression(&mut self, e: &Expr) -> Checked<Value> {
        match &e.kind {
            Kind::Number(v) => Ok(plain(self.graph.constant(*v))),
            Kind::Name(name) => self.name(name, e),
            Kind::Not(x) => {
                let v = self.expression(x)?;
                self.need_truth(v, x)?;
                Ok(truth(self.graph.point(Point::Not, &[v.id])))
            }
            Kind::Negate(x) => {
                let v = self.expression(x)?;
                self.need_number(v, x)?;
                Ok(Value { id: self.graph.point(Point::Neg, &[v.id]), ..v })
            }
            Kind::Binary(op, l, r) => self.binary(*op, l, r, e),
            Kind::Call(name, args) => self.call(name, args, e),
        }
    }

    fn name(&mut self, name: &str, at: &Expr) -> Checked<Value> {
        if let Some(v) = self.names.get(name) {
            self.used.insert(name.to_string());
            return v.ok_or(None);
        }
        if let Some(c) = self.columns.iter().position(|c| c.0 == name) {
            let dim = Dimension::of(self.columns[c].1);
            return Ok(Value { id: self.graph.field(c), dim, truth: false });
        }
        if let Some(f) = find(name) {
            let message = format!("\"{name}\" is a function and needs inputs.");
            return fail_with(message, at, format!("For example, {}.", f.usage));
        }
        let columns: Vec<&str> = self.columns.iter().map(|c| c.0.as_str()).collect();
        if ["open", "high", "low", "volume"].contains(&name) {
            let hint = format!("It has {}.", columns.join(", "));
            return fail_with(format!("This dataset has no {name}."), at, hint);
        }
        let mut known: Vec<&str> = self.names.keys().map(String::as_str).collect();
        known.sort_unstable();
        known.extend(&columns);
        let otherwise = format!("Columns: {}.", columns.join(", "));
        let problem = Problem::new(format!("\"{name}\" is not defined."), at.span);
        Err(Some(problem.suggest(name, known, otherwise)))
    }

    fn need_number(&self, v: Value, at: &Expr) -> Checked<()> {
        if v.truth {
            return fail_with(
                "This is true or false, not a number.",
                at,
                "Use if(test, 1, 0) to turn it into a number.",
            );
        }
        Ok(())
    }

    fn need_truth(&self, v: Value, at: &Expr) -> Checked<()> {
        if !v.truth {
            return fail_with(
                "This is a number, but a true or false value is needed.",
                at,
                "Compare it with something, such as \"x > 0\".",
            );
        }
        Ok(())
    }

    fn need_plain(&self, v: Value, at: &Expr, what: &str) -> Checked<()> {
        self.need_number(v, at)?;
        if v.dim != PLAIN {
            return fail_with(
                format!("{what} needs a plain number, and this is {}.", v.dim),
                at,
                "Divide by an earlier value first, such as close / lag(close, 1).",
            );
        }
        Ok(())
    }

    fn need_same(&self, a: Value, b: Value, at: &Expr, verb: &str) -> Checked<()> {
        if a.dim != b.dim {
            return fail_with(
                format!("Cannot {verb} {} and {}.", a.dim, b.dim),
                at,
                "Both sides need the same unit. A ratio such as close / lag(close, 20) is a plain number.",
            );
        }
        Ok(())
    }

    fn binary(&mut self, op: BinaryOp, l: &Expr, r: &Expr, at: &Expr) -> Checked<Value> {
        let a = self.expression(l)?;
        let b = self.expression(r)?;
        if matches!(op, BinaryOp::And | BinaryOp::Or) {
            self.need_truth(a, l)?;
            self.need_truth(b, r)?;
            let point = if op == BinaryOp::And { Point::And } else { Point::Or };
            return Ok(truth(self.graph.point(point, &[a.id, b.id])));
        }
        self.need_number(a, l)?;
        self.need_number(b, r)?;
        let constant = |v: Value| self.graph.value(v.id);
        let (point, x, y) = match op {
            BinaryOp::Mul => {
                let id = self.graph.point(Point::Mul, &[a.id, b.id]);
                return Ok(Value { id, dim: a.dim.plus(b.dim, 1.0), truth: false });
            }
            BinaryOp::Div => {
                if constant(b) == Some(0.0) {
                    return fail("This divides by zero.", r);
                }
                let id = self.graph.point(Point::Div, &[a.id, b.id]);
                return Ok(Value { id, dim: a.dim.plus(b.dim, -1.0), truth: false });
            }
            BinaryOp::Pow => {
                let power = constant(b);
                if power.is_none() {
                    self.need_plain(a, l, "A changing power")?;
                }
                self.need_plain(b, r, "An exponent")?;
                let dim = power.map_or(PLAIN, |n| a.dim.times(n));
                return Ok(Value {
                    id: self.graph.point(Point::Pow, &[a.id, b.id]),
                    dim,
                    truth: false,
                });
            }
            BinaryOp::Add | BinaryOp::Sub => {
                let (point, verb) = if op == BinaryOp::Add {
                    (Point::Add, "add")
                } else {
                    (Point::Sub, "subtract")
                };
                self.need_same(a, b, at, verb)?;
                return Ok(Value { id: self.graph.point(point, &[a.id, b.id]), ..a });
            }
            BinaryOp::Less => (Point::Less, a, b),
            BinaryOp::Greater => (Point::Less, b, a),
            BinaryOp::AtMost => (Point::AtMost, a, b),
            BinaryOp::AtLeast => (Point::AtMost, b, a),
            BinaryOp::Equal => (Point::Equal, a, b),
            _ => (Point::NotEqual, a, b),
        };
        // A fixed level such as "close > 5" is allowed.
        if constant(a).is_none() && constant(b).is_none() {
            self.need_same(a, b, at, "compare")?;
        }
        Ok(truth(self.graph.point(point, &[x.id, y.id])))
    }

    fn number(&mut self, e: &Expr) -> Checked<Value> {
        let v = self.expression(e)?;
        self.need_number(v, e)?;
        Ok(v)
    }

    fn varying(&mut self, e: &Expr) -> Checked<Value> {
        let v = self.number(e)?;
        if self.graph.value(v.id).is_some() {
            return fail("This input never changes.", e);
        }
        Ok(v)
    }

    /// A window or lag: a fixed whole number of days that never points forward.
    fn days(&mut self, e: &Expr, minimum: usize) -> Checked<usize> {
        let v = self.expression(e)?;
        let Some(n) = self.graph.value(v.id) else {
            return fail_with("The number of days must be fixed.", e, "Write a number such as 20.");
        };
        if n < 0.0 {
            let plural = if n == -1.0 { "" } else { "s" };
            return fail_with(
                format!("This looks {} day{plural} into the future.", -n),
                e,
                "A strategy can only use data from today or earlier.",
            );
        }
        if n.fract() != 0.0 {
            return fail("The number of days must be a whole number.", e);
        }
        if n < minimum as f64 {
            return fail(format!("This needs at least {minimum} days."), e);
        }
        if n > LONGEST {
            return fail(format!("The longest window is {LONGEST} days, about ten years."), e);
        }
        Ok(n as usize)
    }

    fn call(&mut self, name: &str, args: &[Expr], at: &Expr) -> Checked<Value> {
        let Some(info) = find(name) else {
            let problem = Problem::new(format!("There is no function called \"{name}\"."), at.span);
            let names = FUNCTIONS.iter().map(|f| f.name);
            return Err(Some(match super::diagnostic::closest(name, names) {
                Some(guess) => problem.hint(format!("Did you mean \"{guess}\"?")),
                None => problem,
            }));
        };
        let allowed = match name {
            "returns" | "mean" | "std" | "rank" | "zscore" => 1..=2,
            "demean" | "abs" | "sign" | "log" | "exp" | "sqrt" | "tanh" => 1..=1,
            "corr" | "beta" | "clip" | "if" => 3..=3,
            _ => 2..=2,
        };
        if !allowed.contains(&args.len()) {
            let (low, high) = (allowed.start(), allowed.end());
            let need = if low == high { format!("{low}") } else { format!("{low} or {high}") };
            let plural = if *high == 1 { "" } else { "s" };
            return fail_with(
                format!("{name} takes {need} input{plural}, and this has {}.", args.len()),
                at,
                format!("For example, {}.", info.usage),
            );
        }
        match name {
            "lag" | "delta" | "returns" => {
                let x = self.varying(&args[0])?;
                let least = usize::from(name != "lag");
                let n = args.get(1).map_or(Ok(1), |e| self.days(e, least))?;
                let before = self.graph.lag(x.id, n);
                let id = match name {
                    "lag" => before,
                    "delta" => self.graph.point(Point::Sub, &[x.id, before]),
                    _ => {
                        let ratio = self.graph.point(Point::Div, &[x.id, before]);
                        let one = self.graph.constant(1.0);
                        return Ok(plain(self.graph.point(Point::Sub, &[ratio, one])));
                    }
                };
                Ok(Value { id, ..x })
            }
            "mean" | "std" | "rank" | "zscore" => self.average(name, args, at),
            "demean" => {
                let x = self.varying(&args[0])?;
                let m = self.graph.cross(Cross::Mean, x.id);
                Ok(Value { id: self.graph.point(Point::Sub, &[x.id, m]), ..x })
            }
            "sum" | "ema" | "median" | "highest" | "lowest" | "slope" => {
                let x = self.varying(&args[0])?;
                let (window, least) = match name {
                    "sum" => (Window::Sum, 1),
                    "ema" => (Window::Ema, 1),
                    "median" => (Window::Median, 1),
                    "highest" => (Window::Highest, 1),
                    "lowest" => (Window::Lowest, 1),
                    _ => (Window::Slope, 2),
                };
                let n = self.days(&args[1], least)?;
                Ok(Value { id: self.graph.window(window, n, &[x.id]), ..x })
            }
            "corr" | "beta" => {
                let x = self.varying(&args[0])?;
                let y = self.varying(&args[1])?;
                let n = self.days(&args[2], 3)?;
                if name == "corr" {
                    return Ok(plain(self.graph.window(Window::Corr, n, &[x.id, y.id])));
                }
                let id = self.graph.window(Window::Beta, n, &[x.id, y.id]);
                Ok(Value { id, dim: x.dim.plus(y.dim, -1.0), truth: false })
            }
            "abs" => {
                let x = self.number(&args[0])?;
                Ok(Value { id: self.graph.point(Point::Abs, &[x.id]), ..x })
            }
            "sign" => {
                let x = self.number(&args[0])?;
                Ok(plain(self.graph.point(Point::Sign, &[x.id])))
            }
            "sqrt" => {
                let x = self.number(&args[0])?;
                let id = self.graph.point(Point::Sqrt, &[x.id]);
                Ok(Value { id, dim: x.dim.times(0.5), truth: false })
            }
            "log" | "exp" | "tanh" => {
                let x = self.number(&args[0])?;
                self.need_plain(x, &args[0], name)?;
                let point = match name {
                    "log" => Point::Log,
                    "exp" => Point::Exp,
                    _ => Point::Tanh,
                };
                Ok(plain(self.graph.point(point, &[x.id])))
            }
            "min" | "max" => {
                let a = self.number(&args[0])?;
                let b = self.number(&args[1])?;
                self.need_same(a, b, at, "compare")?;
                let point = if name == "min" { Point::Min } else { Point::Max };
                Ok(Value { id: self.graph.point(point, &[a.id, b.id]), ..a })
            }
            "clip" => {
                let x = self.number(&args[0])?;
                let low = self.number(&args[1])?;
                let high = self.number(&args[2])?;
                self.need_same(x, low, at, "compare")?;
                self.need_same(x, high, at, "compare")?;
                if let (Some(l), Some(h)) = (self.graph.value(low.id), self.graph.value(high.id))
                    && l > h
                {
                    return fail("The lower limit is above the upper limit.", at);
                }
                let floor = self.graph.point(Point::Max, &[x.id, low.id]);
                Ok(Value { id: self.graph.point(Point::Min, &[floor, high.id]), ..x })
            }
            _ => {
                let test = self.expression(&args[0])?;
                self.need_truth(test, &args[0])?;
                let a = self.number(&args[1])?;
                let b = self.number(&args[2])?;
                self.need_same(a, b, at, "mix")?;
                Ok(Value { id: self.graph.point(Point::If, &[test.id, a.id, b.id]), ..a })
            }
        }
    }

    /// Functions that look back through time with a window, and across assets without one.
    fn average(&mut self, name: &str, args: &[Expr], at: &Expr) -> Checked<Value> {
        let x = self.varying(&args[0])?;
        let least = if name == "mean" { 1 } else { 2 };
        let n = args.get(1).map(|e| self.days(e, least)).transpose()?;
        if n.is_none() && x.dim != PLAIN && name != "rank" {
            let message = format!(
                "This compares {} across assets, and those levels have no common scale.",
                x.dim
            );
            let problem = Problem::new(message, at.span).hint("Compare returns or ratios instead.");
            self.report(problem, Severity::Warning);
        }
        let g = &mut self.graph;
        let mut over = |window: Window, cross: Cross| match n {
            Some(n) => g.window(window, n, &[x.id]),
            None => g.cross(cross, x.id),
        };
        match name {
            "rank" => Ok(plain(over(Window::Rank, Cross::Rank))),
            "mean" => Ok(Value { id: over(Window::Mean, Cross::Mean), ..x }),
            "std" => Ok(Value { id: over(Window::Std, Cross::Std), ..x }),
            _ => {
                let m = over(Window::Mean, Cross::Mean);
                let s = over(Window::Std, Cross::Std);
                let gap = self.graph.point(Point::Sub, &[x.id, m]);
                Ok(plain(self.graph.point(Point::Div, &[gap, s])))
            }
        }
    }
}

fn plain(id: usize) -> Value {
    Value { id, dim: PLAIN, truth: false }
}

fn truth(id: usize) -> Value {
    Value { id, dim: PLAIN, truth: true }
}
