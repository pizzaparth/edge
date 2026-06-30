//! Syntax tree of the Edge strategy language.

use serde::{Deserialize, Serialize};

use crate::data::Class;

/// Byte range in the source.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Span {
    pub start: usize,
    pub end: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BinaryOp {
    Add,
    Sub,
    Mul,
    Div,
    Pow,
    Less,
    Greater,
    AtMost,
    AtLeast,
    Equal,
    NotEqual,
    And,
    Or,
}

impl BinaryOp {
    /// Text, binding strength, and the words used in explanations.
    const TABLE: [(BinaryOp, &'static str, u8, &'static str); 13] = [
        (BinaryOp::Or, "or", 1, "or"),
        (BinaryOp::And, "and", 2, "and"),
        (BinaryOp::Less, "<", 4, "is below"),
        (BinaryOp::Greater, ">", 4, "is above"),
        (BinaryOp::AtMost, "<=", 4, "is at most"),
        (BinaryOp::AtLeast, ">=", 4, "is at least"),
        (BinaryOp::Equal, "==", 4, "equals"),
        (BinaryOp::NotEqual, "!=", 4, "differs from"),
        (BinaryOp::Add, "+", 5, "plus"),
        (BinaryOp::Sub, "-", 5, "minus"),
        (BinaryOp::Mul, "*", 6, "times"),
        (BinaryOp::Div, "/", 6, "divided by"),
        (BinaryOp::Pow, "^", 8, "to the power"),
    ];

    fn row(self) -> &'static (BinaryOp, &'static str, u8, &'static str) {
        Self::TABLE.iter().find(|r| r.0 == self).expect("every operator is in the table")
    }
    pub fn parse(text: &str) -> Option<BinaryOp> {
        Self::TABLE.iter().find(|r| r.1 == text).map(|r| r.0)
    }
    pub fn text(self) -> &'static str {
        self.row().1
    }
    pub fn strength(self) -> u8 {
        self.row().2
    }
    pub fn words(self) -> &'static str {
        self.row().3
    }
    pub fn compares(self) -> bool {
        self.strength() == 4
    }
}

#[derive(Clone, Debug)]
pub struct Expr {
    pub kind: Kind,
    pub span: Span,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Kind {
    Number(f64),
    Name(String),
    Negate(Box<Expr>),
    Not(Box<Expr>),
    Binary(BinaryOp, Box<Expr>, Box<Expr>),
    Call(String, Vec<Expr>),
}

/// Two expressions are equal when they say the same thing, wherever they were written.
impl PartialEq for Expr {
    fn eq(&self, other: &Expr) -> bool {
        self.kind == other.kind
    }
}

impl Expr {
    pub fn number(v: f64) -> Expr {
        Kind::Number(v).into()
    }
    pub fn name(n: &str) -> Expr {
        Kind::Name(n.into()).into()
    }
    pub fn call(f: &str, args: Vec<Expr>) -> Expr {
        Kind::Call(f.into(), args).into()
    }
    pub fn binary(op: BinaryOp, left: Expr, right: Expr) -> Expr {
        Kind::Binary(op, Box::new(left), Box::new(right)).into()
    }

    pub fn children(&self) -> Vec<&Expr> {
        match &self.kind {
            Kind::Number(_) | Kind::Name(_) => vec![],
            Kind::Negate(x) | Kind::Not(x) => vec![x],
            Kind::Binary(_, l, r) => vec![l, r],
            Kind::Call(_, args) => args.iter().collect(),
        }
    }

    pub fn children_mut(&mut self) -> Vec<&mut Expr> {
        match &mut self.kind {
            Kind::Number(_) | Kind::Name(_) => vec![],
            Kind::Negate(x) | Kind::Not(x) => vec![x],
            Kind::Binary(_, l, r) => vec![l, r],
            Kind::Call(_, args) => args.iter_mut().collect(),
        }
    }

    /// Number of parts, as a measure of complexity.
    pub fn size(&self) -> usize {
        1 + self.children().iter().map(|c| c.size()).sum::<usize>()
    }
}

impl From<Kind> for Expr {
    fn from(kind: Kind) -> Expr {
        Expr { kind, span: Span::default() }
    }
}

#[derive(Clone, Debug)]
pub struct Let {
    pub name: String,
    pub value: Expr,
    pub span: Span,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Weights {
    Proportional,
    Rank,
    Equal,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Rebalance {
    Daily,
    Weekly,
    Monthly,
}

/// How a signal becomes positions, and what trading costs.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Spec {
    pub weights: Weights,
    pub neutral: bool,
    pub long_only: bool,
    /// Yearly volatility to aim for. Without one, gross exposure stays at `leverage`.
    pub volatility: Option<f64>,
    /// Largest sum of absolute weights.
    pub leverage: f64,
    pub max_weight: f64,
    pub rebalance: Rebalance,
    /// Commission and half the spread, as a share of the traded amount.
    pub cost: f64,
    /// Market impact: cost of trading one day's volume, in units of daily volatility.
    pub impact: f64,
    /// Yearly fee on short positions.
    pub borrow: f64,
    /// Stop trading for a quarter after losing this share from the peak.
    pub max_drawdown: Option<f64>,
}

impl Default for Spec {
    fn default() -> Spec {
        Spec {
            weights: Weights::Proportional,
            neutral: false,
            long_only: false,
            volatility: None,
            leverage: 1.0,
            max_weight: 1.0,
            rebalance: Rebalance::Weekly,
            cost: 0.0002,
            impact: 0.0,
            borrow: 0.0,
            max_drawdown: None,
        }
    }
}

/// Lowest and highest value of each number in a portfolio.
pub mod limits {
    pub const VOLATILITY: (f64, f64) = (0.005, 1.0);
    pub const LEVERAGE: (f64, f64) = (0.01, 20.0);
    pub const MAX_WEIGHT: (f64, f64) = (0.001, 20.0);
    pub const COST: (f64, f64) = (0.0, 0.05);
    pub const IMPACT: (f64, f64) = (0.0, 10.0);
    pub const BORROW: (f64, f64) = (0.0, 0.5);
    pub const MAX_DRAWDOWN: (f64, f64) = (0.01, 1.0);
}

impl Spec {
    /// Are all numbers inside their limits? The parser makes sure of it for text. Settings that
    /// come from a file have to be checked.
    pub fn valid(&self) -> bool {
        use limits::{BORROW, COST, IMPACT, LEVERAGE, MAX_DRAWDOWN, MAX_WEIGHT, VOLATILITY};
        [
            (Some(self.leverage), LEVERAGE),
            (Some(self.max_weight), MAX_WEIGHT),
            (Some(self.cost), COST),
            (Some(self.impact), IMPACT),
            (Some(self.borrow), BORROW),
            (self.volatility, VOLATILITY),
            (self.max_drawdown, MAX_DRAWDOWN),
        ]
        .iter()
        .all(|(value, (low, high))| value.is_none_or(|v| (*low..=*high).contains(&v)))
    }

    /// Leverage used when a strategy does not set it. Reaching a volatility target usually takes
    /// more than 1x exposure in quiet markets.
    pub fn default_leverage(volatility: Option<f64>) -> f64 {
        if volatility.is_some() { 4.0 } else { 1.0 }
    }
}

#[derive(Clone, Debug)]
pub struct Strategy {
    pub name: String,
    pub hypothesis: String,
    /// Asset classes to trade. Empty means all of them.
    pub universe: Vec<Class>,
    pub lets: Vec<Let>,
    pub signal: Expr,
    pub spec: Spec,
}

impl Strategy {
    pub fn from_signal(signal: Expr, spec: Spec) -> Strategy {
        Strategy {
            name: "Candidate".into(),
            hypothesis: String::new(),
            universe: vec![],
            lets: vec![],
            signal,
            spec,
        }
    }
}
