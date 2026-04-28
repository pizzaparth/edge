//! Random strategies: the building blocks the search is allowed to combine.

use serde::Serialize;

use crate::data::Unit;
use crate::lang::ast::{BinaryOp, Expr, Kind};
use crate::lang::parser::parse_expression;
use crate::math::random::Random;

/// Windows used by the search: days, weeks, months, and quarters up to a year.
const WINDOWS: [f64; 11] = [2.0, 3.0, 5.0, 10.0, 15.0, 21.0, 42.0, 63.0, 126.0, 189.0, 252.0];

#[derive(Clone, Copy, Debug, Serialize)]
pub struct Family {
    pub key: &'static str,
    pub name: &'static str,
    /// Why such strategies might work.
    pub why: &'static str,
    #[serde(skip)]
    pub seeds: &'static [&'static str],
}

/// Starting points from published research. The search changes and combines them.
pub const FAMILIES: [Family; 5] = [
    Family {
        key: "momentum",
        name: "Momentum",
        why: "Prices that rose tend to keep rising, because investors react slowly to news.",
        seeds: &[
            "(close / lag(close, 252) - 1) / std(returns(close), 63)",
            "close / mean(close, 126) - 1",
            "rank(close / lag(close, 126)) - 0.5",
            "(mean(close, 21) / mean(close, 126) - 1) / std(returns(close), 63)",
            "rank(close, 252) - 0.5",
        ],
    },
    Family {
        key: "reversal",
        name: "Mean reversion",
        why: "Prices that moved too far too fast tend to come back, because sellers or buyers were in a hurry.",
        seeds: &[
            "-zscore(close, 10)",
            "-returns(close, 5) / std(returns(close), 63)",
            "0.5 - rank(returns(close, 5))",
            "-(close / mean(close, 21) - 1)",
            "1 - close / mean(close, 1260)",
        ],
    },
    Family {
        key: "arbitrage",
        name: "Statistical arbitrage",
        why: "When an asset drifts away from what its peers imply, the gap tends to close.",
        seeds: &[
            "-demean(returns(close, 5))",
            "-sum(returns(close) - beta(returns(close), mean(returns(close)), 126) * mean(returns(close)), 10)",
            "-zscore(demean(returns(close, 10)))",
        ],
    },
    Family {
        key: "risk",
        name: "Risk premium",
        why: "Calm assets are often underpriced for their risk, because many investors cannot borrow.",
        seeds: &[
            "1 / std(returns(close), 63)",
            "0.5 - rank(std(returns(close), 126))",
            "-returns(std(returns(close), 21), 21)",
        ],
    },
    Family {
        key: "season",
        name: "Seasonality",
        why: "Some flows repeat every year, such as harvests, heating demand, and tax dates.",
        seeds: &["returns(lag(close, 231), 21)", "mean(returns(lag(close, 231), 21), 5)"],
    },
];

pub fn seed(text: &str) -> Expr {
    parse_expression(text).expect("seeds are valid")
}

/// What a part of an expression holds. Prices are kept apart from plain numbers, so that random
/// strategies pass the type checker.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Slot {
    Price,
    Number,
    Window,
}

const SWAPS: [&[&str]; 4] =
    [&["mean", "ema", "median"], &["highest", "lowest"], &["rank", "zscore"], &["tanh", "sign"]];
/// Functions of a price whose result is still a price.
const OF_PRICE: [&str; 9] =
    ["mean", "ema", "highest", "lowest", "median", "lag", "std", "delta", "slope"];

fn number(v: f64) -> Expr {
    Expr::number(v)
}

fn call(f: &str, args: Vec<Expr>) -> Expr {
    Expr::call(f, args)
}

fn returns(x: Expr) -> Expr {
    call("returns", vec![x])
}

fn close() -> Expr {
    Expr::name("close")
}

fn binary(op: BinaryOp, l: Expr, r: Expr) -> Expr {
    Expr::binary(op, l, r)
}

pub struct Grammar {
    pub rng: Random,
    prices: Vec<String>,
    volume: bool,
}

impl Grammar {
    pub fn new(rng: Random, schema: &[(String, Unit)]) -> Grammar {
        let prices = schema.iter().filter(|c| c.1 == Unit::Price).map(|c| c.0.clone()).collect();
        Grammar { rng, prices, volume: schema.iter().any(|c| c.0 == "volume") }
    }

    fn window(&mut self) -> Expr {
        number(*self.rng.pick(&WINDOWS))
    }

    fn price(&mut self, depth: usize) -> Expr {
        if depth == 0 || self.rng.chance(0.5) {
            if self.rng.chance(0.7) {
                return close();
            }
            return Expr::name(self.rng.pick(&self.prices));
        }
        let f = *self.rng.pick(&["mean", "ema", "highest", "lowest", "median", "lag"]);
        let x = self.price(depth - 1);
        call(f, vec![x, self.window()])
    }

    /// A random signal, at most `depth` operations deep.
    pub fn number(&mut self, depth: usize) -> Expr {
        if depth <= 1 || self.rng.chance(0.3) {
            return self.leaf();
        }
        let d = depth - 1;
        match self.rng.below(9) {
            0 | 1 => {
                let x = self.number(d);
                binary(BinaryOp::Mul, x, self.number(d))
            }
            2 => {
                let op = *self.rng.pick(&[BinaryOp::Add, BinaryOp::Sub]);
                let x = self.number(d);
                binary(op, x, self.number(d))
            }
            3 => {
                let x = self.number(d);
                let p = self.price(0);
                binary(BinaryOp::Div, x, call("std", vec![returns(p), self.window()]))
            }
            4 => {
                let f = *self.rng.pick(&["rank", "zscore", "demean"]);
                call(f, vec![self.number(d)])
            }
            5 => {
                let f = *self.rng.pick(&["rank", "zscore", "mean", "ema", "sum"]);
                let x = self.number(d);
                call(f, vec![x, self.window()])
            }
            6 => {
                let f = *self.rng.pick(&["tanh", "sign", "abs"]);
                call(f, vec![self.number(d)])
            }
            7 => binary(BinaryOp::Sub, number(0.0), self.number(d)),
            _ => {
                let op = *self.rng.pick(&[BinaryOp::Greater, BinaryOp::Less]);
                let test = binary(op, self.number(d), number(0.0));
                let x = self.number(d);
                call("if", vec![test, x, self.number(d)])
            }
        }
    }

    fn leaf(&mut self) -> Expr {
        match self.rng.below(if self.volume { 7 } else { 6 }) {
            0 | 1 => {
                let p = self.price(1);
                call("returns", vec![p, self.window()])
            }
            2 => {
                let p = self.price(1);
                let ratio = binary(BinaryOp::Div, p, self.price(1));
                binary(BinaryOp::Sub, ratio, number(1.0))
            }
            3 => call("zscore", vec![close(), self.window()]),
            4 => call("std", vec![returns(close()), self.window()]),
            5 => {
                let n = *self.rng.pick(&[63.0, 126.0, 252.0]);
                let market = call("mean", vec![returns(close())]);
                call("corr", vec![returns(close()), market, number(n)])
            }
            _ => {
                let volume = Expr::name("volume");
                let usual = call("mean", vec![volume.clone(), self.window()]);
                binary(BinaryOp::Sub, binary(BinaryOp::Div, volume, usual), number(1.0))
            }
        }
    }

    /// Change one part of an expression at random.
    pub fn mutate(&mut self, e: &Expr) -> Expr {
        let spots = places(e);
        let windows: Vec<&Place> = spots.iter().filter(|s| s.slot == Slot::Window).collect();
        let typed: Vec<&Place> = spots.iter().filter(|s| s.slot != Slot::Window).collect();
        let roll = self.rng.uniform();
        if roll < 0.35 && !windows.is_empty() {
            let spot = *self.rng.pick(&windows);
            let Kind::Number(v) = spot.node.kind else { return e.clone() };
            // A window longer than any on the list moves to the short end of it.
            let now = WINDOWS.iter().position(|w| *w >= v).map_or(-1, |i| i as i32);
            let next = (now + *self.rng.pick(&[-2, -1, 1, 2])).clamp(0, WINDOWS.len() as i32 - 1);
            return replace(e, &spot.path, number(WINDOWS[next as usize]));
        }
        if roll < 0.5 {
            let calls: Vec<&Place> =
                spots.iter().filter(|s| matches!(s.node.kind, Kind::Call(..))).collect();
            if !calls.is_empty() {
                let spot = *self.rng.pick(&calls);
                if let Kind::Call(f, args) = &spot.node.kind
                    && let Some(group) = SWAPS.iter().find(|g| g.contains(&f.as_str()))
                {
                    let others: Vec<&str> = group.iter().copied().filter(|g| g != f).collect();
                    let next = *self.rng.pick(&others);
                    return replace(e, &spot.path, call(next, args.clone()));
                }
            }
        }
        if roll < 0.62 {
            // Replace the whole with one of its parts, which keeps strategies short.
            let inner: Vec<&&Place> = typed
                .iter()
                .filter(|s| s.slot == Slot::Number && !s.path.is_empty())
                .filter(|s| !matches!(s.node.kind, Kind::Number(_)))
                .collect();
            if !inner.is_empty() {
                return self.rng.pick(&inner).node.clone();
            }
        }
        if roll < 0.78 {
            let e = e.clone();
            return match self.rng.below(4) {
                0 => {
                    let risk = call("std", vec![returns(close()), number(63.0)]);
                    binary(BinaryOp::Div, e, risk)
                }
                1 => call("rank", vec![e]),
                2 => call("ema", vec![e, number(*self.rng.pick(&[3.0, 5.0, 10.0, 21.0]))]),
                _ => binary(BinaryOp::Mul, e, self.number(2)),
            };
        }
        let spot = *self.rng.pick(&typed);
        let part = if spot.slot == Slot::Price { self.price(2) } else { self.number(2) };
        replace(e, &spot.path, part)
    }

    /// Put a part of one expression into another, at a place that accepts the same kind.
    pub fn cross(&mut self, a: &Expr, b: &Expr) -> Expr {
        let targets: Vec<Place> =
            places(a).into_iter().filter(|s| s.slot != Slot::Window).collect();
        let into = self.rng.pick(&targets);
        let parts: Vec<Place> = places(b).into_iter().filter(|s| s.slot == into.slot).collect();
        if parts.is_empty() {
            return a.clone();
        }
        replace(a, &into.path, self.rng.pick(&parts).node.clone())
    }
}

fn is_price(e: &Expr) -> bool {
    match &e.kind {
        Kind::Name(n) => ["open", "high", "low", "close"].contains(&n.as_str()),
        Kind::Call(f, args) => OF_PRICE.contains(&f.as_str()) && is_price(&args[0]),
        _ => false,
    }
}

fn is_volume(e: &Expr) -> bool {
    e.kind == Kind::Name("volume".into())
}

/// A part of an expression that can be swapped.
struct Place<'a> {
    /// Which child to take at each level.
    path: Vec<usize>,
    node: &'a Expr,
    slot: Slot,
}

fn places(e: &Expr) -> Vec<Place<'_>> {
    fn visit<'a>(e: &'a Expr, path: &mut Vec<usize>, out: &mut Vec<Place<'a>>) {
        if !is_volume(e) {
            let slot = if is_price(e) { Slot::Price } else { Slot::Number };
            out.push(Place { path: path.clone(), node: e, slot });
        }
        // The parts of "volume / mean(volume, n)" only make sense together.
        if matches!(&e.kind, Kind::Binary(_, l, _) if is_volume(l)) {
            return;
        }
        let children = e.children();
        let windowed = matches!(&e.kind, Kind::Call(f, args)
            if args.len() > 1 && !["min", "max", "if", "clip"].contains(&f.as_str()));
        for (i, c) in children.iter().enumerate() {
            path.push(i);
            if windowed && i + 1 == children.len() {
                out.push(Place { path: path.clone(), node: c, slot: Slot::Window });
            } else if !matches!(&c.kind, Kind::Binary(op, ..) if op.compares()) {
                visit(c, path, out);
            }
            path.pop();
        }
    }
    let mut out = vec![];
    visit(e, &mut vec![], &mut out);
    out
}

pub fn replace(e: &Expr, path: &[usize], next: Expr) -> Expr {
    let mut copy = e.clone();
    let mut at = &mut copy;
    for &i in path {
        at = at.children_mut().swap_remove(i);
    }
    *at = next;
    copy
}
