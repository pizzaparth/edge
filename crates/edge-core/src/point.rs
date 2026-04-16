//! Operations on one day of one asset. The numbers are shared with TypeScript.
//!
//! A missing input gives a missing result, except that `if` ignores the branch it does not take.

/// An input: a whole array, or one number for every day.
#[derive(Clone, Copy)]
pub enum Input<'a> {
    Array(&'a [f64]),
    Constant(f64),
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
    if a > 0.0 { a.ln() } else { f64::NAN }
}

pub fn power(a: f64, b: f64) -> f64 {
    if a.is_nan() || b.is_nan() { f64::NAN } else { a.powf(b) }
}

pub fn apply(op: u32, out: &mut [f64], a: Input, b: Input, c: Input) {
    match op {
        0 => binary(out, a, b, |a, b| a + b),
        1 => binary(out, a, b, |a, b| a - b),
        2 | 18 => binary(out, a, b, |a, b| a * b),
        3 => binary(out, a, b, |a, b| if b == 0.0 { f64::NAN } else { a / b }),
        4 => binary(out, a, b, power),
        5 => binary(out, a, b, smaller),
        6 | 19 => binary(out, a, b, larger),
        7 => unary(out, a, |a| -a),
        8 => unary(out, a, f64::abs),
        9 => unary(out, a, f64::sqrt),
        10 => unary(out, a, log),
        11 => unary(out, a, f64::exp),
        12 => unary(out, a, f64::tanh),
        13 => unary(out, a, |a| {
            if a > 0.0 {
                1.0
            } else if a < 0.0 {
                -1.0
            } else {
                a
            }
        }),
        14 => binary(out, a, b, |a, b| test(a, b, a < b)),
        15 => binary(out, a, b, |a, b| test(a, b, a <= b)),
        16 => binary(out, a, b, |a, b| test(a, b, a == b)),
        17 => binary(out, a, b, |a, b| test(a, b, a != b)),
        20 => unary(out, a, |a| 1.0 - a),
        21 => {
            let read = |x: Input, i: usize| match x {
                Input::Array(x) => x[i],
                Input::Constant(x) => x,
            };
            for i in 0..out.len() {
                let t = read(a, i);
                out[i] = if t.is_nan() {
                    t
                } else if t != 0.0 {
                    read(b, i)
                } else {
                    read(c, i)
                };
            }
        }
        _ => unreachable!("unknown operation"),
    }
}

pub fn lag(out: &mut [f64], x: &[f64], n: usize) {
    let n = n.min(x.len());
    out[..n].fill(f64::NAN);
    out[n..].copy_from_slice(&x[..x.len() - n]);
}
