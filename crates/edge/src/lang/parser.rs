//! Recursive descent parser.

use super::ast::{BinaryOp, Expr, Kind, Let, Rebalance, Span, Spec, Strategy, Weights, limits};
use super::diagnostic::Problem;
use super::lexer::{Token, TokenKind, tokenize};
use crate::data::Class;

type Parsed<T> = Result<T, Problem>;

const STATEMENTS: [&str; 6] = ["strategy", "because", "universe", "let", "signal", "portfolio"];
const WORDS: [&str; 3] = ["and", "or", "not"];

/// Expressions deeper than this are refused, so that hostile input cannot exhaust the stack.
const MAX_DEPTH: usize = 100;
/// Expressions with more parts than this are refused for the same reason.
const MAX_PARTS: usize = 1000;

pub fn parse(source: &str) -> Parsed<Strategy> {
    Parser { tokens: tokenize(source)?, at: 0, depth: 0, parts: 0 }.strategy()
}

/// Parse a single expression.
pub fn parse_expression(source: &str) -> Parsed<Expr> {
    let mut p = Parser { tokens: tokenize(source)?, at: 0, depth: 0, parts: 0 };
    let e = p.expression(0)?;
    p.end_of_statement()?;
    if p.token().kind != TokenKind::End {
        return Err(p.unexpected());
    }
    Ok(e)
}

struct Parser<'a> {
    tokens: Vec<Token<'a>>,
    at: usize,
    depth: usize,
    parts: usize,
}

fn describe(t: &Token) -> String {
    match t.kind {
        TokenKind::End | TokenKind::Newline => "the end of the line".into(),
        _ => format!("\"{}\"", t.text),
    }
}

fn reserved(word: &str) -> bool {
    STATEMENTS.contains(&word) || WORDS.contains(&word)
}

impl<'a> Parser<'a> {
    fn token(&self) -> &Token<'a> {
        &self.tokens[self.at]
    }

    fn next(&mut self) -> Token<'a> {
        let t = self.tokens[self.at].clone();
        self.at = (self.at + 1).min(self.tokens.len() - 1);
        t
    }

    fn is(&self, text: &str) -> bool {
        self.token().text == text && self.token().kind != TokenKind::Text
    }

    fn unexpected(&self) -> Problem {
        let t = self.token();
        Problem::new(format!("Did not expect {} here.", describe(t)), t.span)
    }

    fn expect(&mut self, text: &str, why: &str) -> Parsed<Token<'a>> {
        if self.is(text) {
            return Ok(self.next());
        }
        let t = self.token();
        Err(Problem::new(format!("Expected \"{text}\" {why}, found {}.", describe(t)), t.span))
    }

    fn skip_lines(&mut self) {
        while self.token().kind == TokenKind::Newline {
            self.next();
        }
    }

    fn end_of_statement(&mut self) -> Parsed<()> {
        if !matches!(self.token().kind, TokenKind::Newline | TokenKind::End) {
            return Err(self.unexpected().hint("Each statement goes on its own line."));
        }
        self.skip_lines();
        Ok(())
    }

    fn strategy(&mut self) -> Parsed<Strategy> {
        let (mut name, mut hypothesis) = (None, None);
        let (mut universe, mut signal, mut spec) = (None, None, None);
        let mut lets: Vec<Let> = vec![];
        self.skip_lines();
        while self.token().kind != TokenKind::End {
            let word = self.next();
            let twice = match word.text {
                _ if word.kind != TokenKind::Name => return Err(self.bad_start(&word)),
                "strategy" => name.replace(self.text("a name in quotes")?).is_some(),
                "because" => hypothesis.replace(self.text("a reason in quotes")?).is_some(),
                "universe" => universe.replace(self.universe()?).is_some(),
                "signal" => signal.replace(self.expression(0)?).is_some(),
                "portfolio" => spec.replace(self.portfolio()?).is_some(),
                "let" => {
                    let definition = self.definition(word.span.start, &lets)?;
                    lets.push(definition);
                    false
                }
                _ => return Err(self.bad_start(&word)),
            };
            if twice {
                let message = format!("This strategy already has a \"{}\" line.", word.text);
                return Err(Problem::new(message, word.span));
            }
            self.end_of_statement()?;
        }
        let end = self.token().span.end;
        Ok(Strategy {
            name: name.unwrap_or_else(|| "Untitled strategy".into()),
            hypothesis: hypothesis.unwrap_or_default(),
            universe: universe.unwrap_or_default(),
            lets,
            signal: signal.ok_or_else(|| {
                Problem::new(
                    "This strategy has no signal.",
                    Span { start: end.saturating_sub(1), end },
                )
                .hint("Add a line such as \"signal close / lag(close, 20) - 1\".")
            })?,
            spec: spec.unwrap_or_default(),
        })
    }

    fn bad_start(&self, word: &Token) -> Problem {
        let message = format!("A line cannot start with {}.", describe(word));
        let otherwise = if self.is("=") {
            format!("To name a value, write \"let {} = ...\".", word.text)
        } else {
            format!("Lines start with {}.", STATEMENTS.join(", "))
        };
        Problem::new(message, word.span).suggest(word.text, STATEMENTS, otherwise)
    }

    fn text(&mut self, what: &str) -> Parsed<String> {
        if self.token().kind != TokenKind::Text {
            let t = self.token();
            return Err(Problem::new(format!("Expected {what}, found {}.", describe(t)), t.span));
        }
        Ok(self.next().text.to_string())
    }

    fn universe(&mut self) -> Parsed<Vec<Class>> {
        let names = Class::ALL.map(Class::name);
        let mut out = vec![];
        loop {
            let t = self.next();
            if t.text == "all" {
                return Ok(vec![]);
            }
            out.push(Class::parse(t.text).ok_or_else(|| {
                Problem::new(format!("{} is not an asset class.", describe(&t)), t.span).suggest(
                    t.text,
                    names,
                    format!("Choose from {}, or all.", names.join(", ")),
                )
            })?);
            if !self.is(",") {
                return Ok(out);
            }
            self.next();
        }
    }

    fn definition(&mut self, start: usize, lets: &[Let]) -> Parsed<Let> {
        let name = self.next();
        if name.kind != TokenKind::Name || reserved(name.text) {
            let message = format!("{} cannot be used as a name.", describe(&name));
            return Err(Problem::new(message, name.span));
        }
        if lets.iter().any(|l| l.name == name.text) {
            return Err(Problem::new(format!("\"{}\" is already defined.", name.text), name.span));
        }
        self.expect("=", &format!("after \"{}\"", name.text))?;
        let value = self.expression(0)?;
        let span = Span { start, end: value.span.end };
        Ok(Let { name: name.text.into(), value, span })
    }

    /// Parse operators that bind more tightly than `minimum`.
    fn expression(&mut self, minimum: u8) -> Parsed<Expr> {
        self.depth += 1;
        if self.depth > MAX_DEPTH {
            return Err(Problem::new("This expression is nested too deeply.", self.token().span)
                .hint("Give parts of it a name with \"let\"."));
        }
        let mut left = self.unary()?;
        loop {
            let t = self.token().clone();
            let op = if t.kind == TokenKind::Text { None } else { BinaryOp::parse(t.text) };
            let Some(op) = op.filter(|op| op.strength() > minimum) else { break };
            let chained = matches!(&left.kind, Kind::Binary(inner, ..) if inner.compares());
            if op.compares() && chained && !self.closed(&left) {
                return Err(Problem::new("Comparisons cannot be chained.", t.span)
                    .hint("Join two comparisons with \"and\"."));
            }
            self.next();
            // Powers group to the right, everything else to the left.
            let tight = if op == BinaryOp::Pow { op.strength() - 1 } else { op.strength() };
            let right = self.expression(tight)?;
            let span = Span { start: left.span.start, end: right.span.end };
            left = Expr { kind: Kind::Binary(op, Box::new(left), Box::new(right)), span };
        }
        self.depth -= 1;
        Ok(left)
    }

    /// Was this expression just closed by a bracket?
    fn closed(&self, e: &Expr) -> bool {
        let last = &self.tokens[self.at - 1];
        last.text == ")" && last.span.end > e.span.end
    }

    fn unary(&mut self) -> Parsed<Expr> {
        let start = self.token().span.start;
        if self.is("-") {
            self.next();
            let x = self.expression(7)?;
            let span = Span { start, end: x.span.end };
            let kind = match x.kind {
                Kind::Number(v) => Kind::Number(-v),
                _ => Kind::Negate(Box::new(x)),
            };
            return Ok(Expr { kind, span });
        }
        if self.is("not") {
            self.next();
            let x = self.expression(3)?;
            let span = Span { start, end: x.span.end };
            return Ok(Expr { kind: Kind::Not(Box::new(x)), span });
        }
        self.primary()
    }

    fn primary(&mut self) -> Parsed<Expr> {
        let t = self.next();
        self.parts += 1;
        if self.parts > MAX_PARTS {
            return Err(Problem::new("This strategy is too long.", t.span));
        }
        match t.kind {
            TokenKind::Number(v) => Ok(Expr { kind: Kind::Number(v), span: t.span }),
            TokenKind::Symbol if t.text == "(" => {
                let e = self.expression(0)?;
                self.expect(")", "to close the bracket")?;
                Ok(e)
            }
            TokenKind::Name if !reserved(t.text) => {
                if !self.is("(") {
                    return Ok(Expr { kind: Kind::Name(t.text.into()), span: t.span });
                }
                self.next();
                let mut args = vec![];
                while !self.is(")") {
                    args.push(self.expression(0)?);
                    if !self.is(")") {
                        self.expect(",", "between inputs")?;
                    }
                }
                let end = self.next().span.end;
                let span = Span { start: t.span.start, end };
                Ok(Expr { kind: Kind::Call(t.text.into(), args), span })
            }
            _ => Err(Problem::new(format!("Expected a value, found {}.", describe(&t)), t.span)),
        }
    }

    fn portfolio(&mut self) -> Parsed<Spec> {
        let mut spec = Spec::default();
        let mut seen: Vec<&str> = vec![];
        self.expect("{", "after \"portfolio\"")?;
        self.skip_lines();
        while !self.is("}") {
            let key = self.next();
            let Some(Setting { help, apply, .. }) = SETTINGS.iter().find(|s| s.name == key.text)
            else {
                let names = SETTINGS.map(|s| s.name);
                let message = format!("{} is not a portfolio setting.", describe(&key));
                return Err(Problem::new(message, key.span).suggest(
                    key.text,
                    names,
                    format!("Settings: {}.", names.join(", ")),
                ));
            };
            if seen.contains(&key.text) {
                return Err(Problem::new(format!("\"{}\" is set twice.", key.text), key.span));
            }
            seen.push(key.text);
            if matches!(self.token().kind, TokenKind::Newline | TokenKind::End) {
                let message = format!("\"{}\" needs a value.", key.text);
                return Err(Problem::new(message, key.span).hint(*help));
            }
            let value = self.next();
            apply(&mut spec, &value).map_err(|m| Problem::new(m, value.span).hint(*help))?;
            if !self.is("}") {
                self.end_of_statement()?;
            }
        }
        self.next();
        if !seen.contains(&"leverage") {
            spec.leverage = Spec::default_leverage(spec.volatility);
        }
        Ok(spec)
    }
}

type Apply = fn(&mut Spec, &Token) -> Result<(), String>;

/// One line of the portfolio block, with the help text shown in the editor.
pub struct Setting {
    pub name: &'static str,
    pub usage: &'static str,
    /// Words that can follow the name. Empty when a number has to follow.
    pub choices: &'static [&'static str],
    pub help: &'static str,
    apply: Apply,
}

const fn setting(
    name: &'static str,
    usage: &'static str,
    choices: &'static [&'static str],
    help: &'static str,
    apply: Apply,
) -> Setting {
    Setting { name, usage, choices, help, apply }
}

const YES_NO: &[&str] = &["yes", "no"];

pub const SETTINGS: [Setting; 11] = [
    setting(
        "weights",
        "weights rank",
        &["proportional", "rank", "equal"],
        "How the signal becomes sizes: proportional to its value, by its rank, or all equal.",
        |s, t| {
            s.weights = match t.text {
                "proportional" => Weights::Proportional,
                "rank" => Weights::Rank,
                "equal" => Weights::Equal,
                _ => return Err(format!("{} is not a choice here.", describe(t))),
            };
            Ok(())
        },
    ),
    setting(
        "neutral",
        "neutral yes",
        YES_NO,
        "Write yes to buy and sell short equal amounts. The default is no.",
        |s, t| flag(t).map(|v| s.neutral = v),
    ),
    setting(
        "long_only",
        "long_only yes",
        YES_NO,
        "Write yes to only buy, and never sell short. The default is no.",
        |s, t| flag(t).map(|v| s.long_only = v),
    ),
    setting(
        "volatility",
        "volatility 10%",
        &["none"],
        "Sizes positions to aim for this much movement a year, or none.",
        |s, t| optional(t, limits::VOLATILITY).map(|v| s.volatility = v),
    ),
    setting(
        "leverage",
        "leverage 2",
        &[],
        "The most that all positions together may be worth, as a multiple of the money. The default is 1, or 4 with a volatility target.",
        |s, t| amount(t, limits::LEVERAGE).map(|v| s.leverage = v),
    ),
    setting(
        "max_weight",
        "max_weight 25%",
        &[],
        "The most money that one asset may get.",
        |s, t| amount(t, limits::MAX_WEIGHT).map(|v| s.max_weight = v),
    ),
    setting(
        "rebalance",
        "rebalance weekly",
        &["daily", "weekly", "monthly"],
        "How often to trade: daily, weekly, or monthly. The default is weekly.",
        |s, t| {
            s.rebalance = match t.text {
                "daily" => Rebalance::Daily,
                "weekly" => Rebalance::Weekly,
                "monthly" => Rebalance::Monthly,
                _ => return Err(format!("{} is not a choice here.", describe(t))),
            };
            Ok(())
        },
    ),
    setting(
        "cost",
        "cost 2bps",
        &[],
        "The price of every trade. 1bps is 0.01%. The default is 2bps.",
        |s, t| amount(t, limits::COST).map(|v| s.cost = v),
    ),
    setting(
        "impact",
        "impact 0.1",
        &[],
        "How much large trades push the price against you. It needs volume in the data. The default is 0.",
        |s, t| amount(t, limits::IMPACT).map(|v| s.impact = v),
    ),
    setting(
        "borrow",
        "borrow 50bps",
        &[],
        "The yearly fee for selling short. The default is 0.",
        |s, t| amount(t, limits::BORROW).map(|v| s.borrow = v),
    ),
    setting(
        "max_drawdown",
        "max_drawdown 20%",
        &["none"],
        "Sells everything for a while after a loss of this size, or none.",
        |s, t| optional(t, limits::MAX_DRAWDOWN).map(|v| s.max_drawdown = v),
    ),
];

fn flag(t: &Token) -> Result<bool, String> {
    match t.text {
        "yes" => Ok(true),
        "no" => Ok(false),
        _ => Err(format!("Expected yes or no, found {}.", describe(t))),
    }
}

fn amount(t: &Token, (low, high): (f64, f64)) -> Result<f64, String> {
    match t.kind {
        TokenKind::Number(v) if (low..=high).contains(&v) => Ok(v),
        TokenKind::Number(_) => {
            Err(format!("{} is outside the allowed range, {low} to {high}.", t.text))
        }
        _ => Err(format!("Expected a number, found {}.", describe(t))),
    }
}

fn optional(t: &Token, range: (f64, f64)) -> Result<Option<f64>, String> {
    if t.text == "none" { Ok(None) } else { amount(t, range).map(Some) }
}
