//! Symbolic regression: search for a short formula that predicts one column from others.

use std::collections::{BTreeMap, HashSet};

use serde::Serialize;

use super::grammar::replace;
use crate::lang::ast::{BinaryOp, Expr, Kind};
use crate::lang::print;
use crate::math::fp::{sq, tanh};
use crate::math::optimize::minimize;
use crate::math::random::Random;
use crate::math::stats::{correlation, line, mean};

#[derive(Clone, Debug, Serialize)]
pub struct Formula {
    pub expression: String,
    pub size: usize,
    /// Share of variance explained on the data used for fitting, and on data kept back.
    pub train: f64,
    pub test: f64,
}

pub struct SymbolicOptions {
    pub generations: usize,
    pub population: usize,
    pub seed: u32,
    /// Rows dropped between fitting and testing, for targets that overlap.
    pub gap: usize,
}

impl Default for SymbolicOptions {
    fn default() -> SymbolicOptions {
        SymbolicOptions { generations: 30, population: 200, seed: 1, gap: 0 }
    }
}

const MAX_SIZE: usize = 15;
/// Share of rows, from the start, used for fitting.
const SPLIT: f64 = 0.7;

#[derive(Clone)]
struct Member {
    expr: Expr,
    r2: f64,
    size: usize,
    score: f64,
}

struct Problem<'a> {
    columns: &'a [(&'a str, Vec<f64>)],
    y: &'a [f64],
    cut: usize,
}

impl Problem<'_> {
    fn evaluate(&self, e: &Expr) -> Vec<f64> {
        let one = |x: &Expr, f: &dyn Fn(f64) -> f64| self.evaluate(x).into_iter().map(f).collect();
        match &e.kind {
            Kind::Number(v) => vec![*v; self.y.len()],
            Kind::Name(n) => {
                self.columns.iter().find(|c| c.0 == n).expect("a known column").1.clone()
            }
            Kind::Negate(x) | Kind::Not(x) => one(x, &|v| -v),
            Kind::Call(f, args) => match f.as_str() {
                "tanh" => one(&args[0], &tanh),
                "abs" => one(&args[0], &f64::abs),
                _ => one(&args[0], &sq),
            },
            Kind::Binary(op, l, r) => {
                let pairs = self.evaluate(l).into_iter().zip(self.evaluate(r));
                let f: fn((f64, f64)) -> f64 = match op {
                    BinaryOp::Add => |(a, b)| a + b,
                    BinaryOp::Sub => |(a, b)| a - b,
                    BinaryOp::Mul => |(a, b)| a * b,
                    _ => |(a, b)| a / b,
                };
                pairs.map(f).collect()
            }
        }
    }

    /// Share of variance explained by the best straight line on the formula. Evolution can then
    /// ignore the scale.
    fn fit(&self, e: &Expr) -> Option<f64> {
        let v = self.evaluate(e);
        if v.iter().any(|x| !x.is_finite()) {
            return None;
        }
        let r = correlation(&v[..self.cut], &self.y[..self.cut]);
        (r.abs() > 0.0).then_some(r * r)
    }

    /// Tune the numbers inside a formula.
    fn tune(&self, e: &Expr) -> Expr {
        let spots: Vec<(Vec<usize>, f64)> = parts(e)
            .into_iter()
            .filter_map(|(path, node)| match node.kind {
                Kind::Number(v) => Some((path, v)),
                _ => None,
            })
            .collect();
        if spots.is_empty() || spots.len() > 4 {
            return e.clone();
        }
        let put = |x: &[f64]| {
            spots
                .iter()
                .zip(x)
                .fold(e.clone(), |e, ((path, _), v)| replace(&e, path, Expr::number(*v)))
        };
        let start: Vec<f64> = spots.iter().map(|s| s.1).collect();
        let step = |v: f64| 0.25 * if v == 0.0 { 1.0 } else { v.abs() };
        let best = minimize(|x| -self.fit(&put(x)).unwrap_or(0.0), &start, step, 1e-8, 60);
        let short: Vec<f64> =
            best.x.iter().map(|v| print::digits(*v, 4).parse().expect("a number")).collect();
        put(&short)
    }
}

/// Every part of an expression, with the path that leads to it.
fn parts(e: &Expr) -> Vec<(Vec<usize>, &Expr)> {
    let mut out = vec![(vec![], e)];
    for (i, c) in e.children().into_iter().enumerate() {
        out.extend(parts(c).into_iter().map(|(mut path, node)| {
            path.insert(0, i);
            (path, node)
        }));
    }
    out
}

fn grow(rng: &mut Random, names: &[&str], depth: usize) -> Expr {
    if depth == 0 || rng.chance(0.25) {
        if rng.chance(0.8) {
            return Expr::name(rng.pick(names));
        }
        return Expr::number((rng.normal() * 200.0).round() / 100.0);
    }
    if rng.chance(0.25) {
        let f = *rng.pick(&["tanh", "abs", "square"]);
        return Expr::call(f, vec![grow(rng, names, depth - 1)]);
    }
    let op = *rng.pick(&[BinaryOp::Add, BinaryOp::Sub, BinaryOp::Mul, BinaryOp::Div]);
    let left = grow(rng, names, depth - 1);
    Expr::binary(op, left, grow(rng, names, depth - 1))
}

/// Returns the best formula at each size, from simple to complex. A longer formula is listed only
/// if it fits better.
pub fn regress(columns: &[(&str, Vec<f64>)], y: &[f64], options: &SymbolicOptions) -> Vec<Formula> {
    let mut rng = Random::new(options.seed);
    let names: Vec<&str> = columns.iter().map(|c| c.0).collect();
    let problem = Problem { columns, y, cut: (y.len() as f64 * SPLIT) as usize };
    let mut front: BTreeMap<usize, Member> = BTreeMap::new();
    let mut seen: HashSet<String> = HashSet::new();
    let mut make = |expr: Expr, front: &mut BTreeMap<usize, Member>| -> Option<Member> {
        let size = expr.size();
        if size > MAX_SIZE || !seen.insert(print::expression(&expr)) {
            return None;
        }
        let r2 = problem.fit(&expr)?;
        let m = Member { expr, r2, size, score: r2 - 0.002 * size as f64 };
        if front.get(&size).is_none_or(|known| r2 > known.r2) {
            front.insert(size, m.clone());
        }
        Some(m)
    };
    let population = options.population;
    let mut pool: Vec<Member> = vec![];
    for _ in 0..population * 20 {
        if pool.len() == population {
            break;
        }
        pool.extend(make(grow(&mut rng, &names, 3), &mut front));
    }
    let by_score = |a: &Member, b: &Member| b.score.total_cmp(&a.score);
    for _ in 0..options.generations {
        if pool.is_empty() {
            break;
        }
        let parent = |rng: &mut Random| {
            (0..4).fold(rng.below(pool.len()), |a, _| {
                let b = rng.below(pool.len());
                if pool[b].score > pool[a].score { b } else { a }
            })
        };
        let mut next: Vec<Member> = vec![];
        for _ in 0..population * 3 {
            if next.len() == population {
                break;
            }
            let a = &pool[parent(&mut rng)].expr;
            let path = rng.pick(&parts(a)).0.clone();
            let part = if rng.chance(0.6) {
                let b = &pool[parent(&mut rng)].expr;
                rng.pick(&parts(b)).1.clone()
            } else {
                grow(&mut rng, &names, 2)
            };
            next.extend(make(replace(a, &path, part), &mut front));
        }
        let mut elite: Vec<Member> = front.values().cloned().collect();
        elite.sort_by(by_score);
        for m in elite.iter().take(8) {
            next.extend(make(problem.tune(&m.expr), &mut front));
        }
        pool.extend(next);
        pool.sort_by(by_score);
        pool.truncate(population);
    }

    let mut best = 0.0;
    let mut out = vec![];
    for m in front.into_values() {
        if m.r2 < best + 1e-4 {
            continue;
        }
        best = m.r2;
        let v = problem.evaluate(&m.expr);
        let (slope, intercept) = line(&v[..problem.cut], &y[..problem.cut]);
        let typical = mean(&y[..problem.cut]);
        let from = problem.cut + options.gap;
        let (wrong, base) = v[from..].iter().zip(&y[from..]).fold((0.0, 0.0), |(w, b), (v, y)| {
            (w + sq(y - intercept - slope * v), b + sq(y - typical))
        });
        let short = |x: f64| print::digits(x, 3);
        let body = print::expression(&m.expr);
        out.push(Formula {
            expression: format!("{} + {} * ({body})", short(intercept), short(slope)),
            size: m.size,
            train: m.r2,
            test: 1.0 - wrong / base,
        });
    }
    out
}
