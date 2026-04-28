//! Operations on one day of one asset.
//!
//! A missing input gives a missing result, except that `if` ignores the branch it does not take.

use super::ir::Point;
use crate::math::fp;

/// An input: a whole array, or one number for every day.
#[derive(Clone, Copy)]
pub enum Input<'a> {
    Array(&'a [f64]),
    Constant(f64),
}

impl Input<'_> {
    fn at(&self, i: usize) -> f64 {
        match self {
            Input::Array(x) => x[i],
            Input::Constant(x) => *x,
        }
    }
}

fn unary(out: &mut [f64], a: Input, f: impl Fn(f64) -> f64) {
    match a {
        Input::Array(a) => out.iter_mut().zip(a).for_each(|(o, &a)| *o = f(a)),
        Input::Constant(a) => out.fill(f(a)),
    }
}

fn binary(out: &mut [f64], a: Input, b: Input, f: impl Fn(f64, f64) -> f64) {
    match (a, b) {
        (Input::Array(a), Input::Array(b)) => {
            out.iter_mut().zip(a).zip(b).for_each(|((o, &a), &b)| *o = f(a, b));
        }
        (Input::Array(a), Input::Constant(b)) => {
            out.iter_mut().zip(a).for_each(|(o, &a)| *o = f(a, b));
        }
        (Input::Constant(a), Input::Array(b)) => {
            out.iter_mut().zip(b).for_each(|(o, &b)| *o = f(a, b));
        }
        (Input::Constant(a), Input::Constant(b)) => out.fill(f(a, b)),
    }
}

fn test(a: f64, b: f64, result: bool) -> f64 {
    if a.is_nan() || b.is_nan() { f64::NAN } else { f64::from(u8::from(result)) }
}

/// The smaller value, or missing if either is missing. `f64::min` would ignore the gap.
fn smaller(a: f64, b: f64) -> f64 {
    if a.is_nan() || b.is_nan() { f64::NAN } else { a.min(b) }
}

fn larger(a: f64, b: f64) -> f64 {
    if a.is_nan() || b.is_nan() { f64::NAN } else { a.max(b) }
}

pub fn log(a: f64) -> f64 {
    if a > 0.0 { fp::ln(a) } else { f64::NAN }
}

pub fn power(a: f64, b: f64) -> f64 {
    if a.is_nan() || b.is_nan() { f64::NAN } else { fp::pow(a, b) }
}

fn divide(a: f64, b: f64) -> f64 {
    if b == 0.0 { f64::NAN } else { a / b }
}

fn sign(a: f64) -> f64 {
    if a > 0.0 {
        1.0
    } else if a < 0.0 {
        -1.0
    } else {
        a
    }
}

fn choose(test: f64, a: f64, b: f64) -> f64 {
    if test.is_nan() {
        test
    } else if test != 0.0 {
        a
    } else {
        b
    }
}

impl Point {
    pub fn commutes(self) -> bool {
        use Point::{Add, And, Equal, Max, Min, Mul, NotEqual, Or};
        matches!(self, Add | Mul | Min | Max | Equal | NotEqual | And | Or)
    }

    /// Run the operation over whole arrays. Each arm gets its own loop, which the compiler can
    /// vectorise.
    pub fn run(self, out: &mut [f64], inputs: &[Input]) {
        let a = inputs[0];
        let b = inputs.get(1).copied().unwrap_or(Input::Constant(0.0));
        match self {
            Point::Add => binary(out, a, b, |a, b| a + b),
            Point::Sub => binary(out, a, b, |a, b| a - b),
            Point::Mul | Point::And => binary(out, a, b, |a, b| a * b),
            Point::Div => binary(out, a, b, divide),
            Point::Pow => binary(out, a, b, power),
            Point::Min => binary(out, a, b, smaller),
            Point::Max | Point::Or => binary(out, a, b, larger),
            Point::Neg => unary(out, a, |a| -a),
            Point::Abs => unary(out, a, f64::abs),
            Point::Sqrt => unary(out, a, f64::sqrt),
            Point::Log => unary(out, a, log),
            Point::Exp => unary(out, a, fp::exp),
            Point::Tanh => unary(out, a, fp::tanh),
            Point::Sign => unary(out, a, sign),
            Point::Less => binary(out, a, b, |a, b| test(a, b, a < b)),
            Point::AtMost => binary(out, a, b, |a, b| test(a, b, a <= b)),
            Point::Equal => binary(out, a, b, |a, b| test(a, b, a == b)),
            Point::NotEqual => binary(out, a, b, |a, b| test(a, b, a != b)),
            Point::Not => unary(out, a, |a| 1.0 - a),
            Point::If => {
                for (i, out) in out.iter_mut().enumerate() {
                    *out = choose(a.at(i), b.at(i), inputs[2].at(i));
                }
            }
        }
    }

    /// The operation on single numbers. Used to fold constants.
    pub fn apply(self, a: f64, b: f64, c: f64) -> f64 {
        let mut out = [0.0];
        self.run(&mut out, &[a, b, c].map(Input::Constant));
        out[0]
    }
}

pub fn lag(out: &mut [f64], x: &[f64], n: usize) {
    let n = n.min(x.len());
    out[..n].fill(f64::NAN);
    out[n..].copy_from_slice(&x[..x.len() - n]);
}
