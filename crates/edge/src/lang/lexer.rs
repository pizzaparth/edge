//! Splits source text into tokens.

use super::ast::Span;
use super::diagnostic::Problem;

#[derive(Clone, Debug, PartialEq)]
pub enum TokenKind {
    Number(f64),
    Name,
    Text,
    Symbol,
    Newline,
    End,
}

#[derive(Clone, Debug)]
pub struct Token<'a> {
    pub kind: TokenKind,
    pub text: &'a str,
    pub span: Span,
}

const SYMBOLS: [&str; 17] =
    ["<=", ">=", "==", "!=", "+", "-", "*", "/", "^", "<", ">", "(", ")", "{", "}", ",", "="];
/// After one of these, a line break does not end the statement.
const OPEN_ENDED: [&str; 16] =
    ["+", "-", "*", "/", "^", "<", ">", "<=", ">=", "==", "!=", "=", ",", "and", "or", "not"];

/// Does the next line start with something that can only continue this one?
fn continues(rest: &str) -> bool {
    let rest = rest.trim_start();
    let word = |w: &str| {
        rest.strip_prefix(w)
            .is_some_and(|r| !r.starts_with(|c: char| c.is_alphanumeric() || c == '_'))
    };
    rest.starts_with(['+', '*', '^', '<', '>'])
        || (rest.starts_with('/') && !rest.starts_with("//"))
        || rest.starts_with("==")
        || rest.starts_with("!=")
        || word("and")
        || word("or")
}

pub fn tokenize(source: &str) -> Result<Vec<Token<'_>>, Problem> {
    let mut tokens: Vec<Token> = vec![];
    let mut depth = 0usize;
    let mut i = 0;
    let bytes = source.as_bytes();
    let run = |from: usize, test: fn(u8) -> bool| {
        from + bytes[from..].iter().take_while(|b| test(**b)).count()
    };
    let wordy = |b: u8| b.is_ascii_alphanumeric() || b == b'_';
    while i < source.len() {
        let start = i;
        let rest = &source[i..];
        let c = rest.chars().next().expect("text is left");
        let kind = if c == '\n' {
            i += 1;
            let joined = match tokens.last() {
                None => true,
                Some(t) => {
                    t.kind == TokenKind::Newline
                        || (t.kind != TokenKind::Text && OPEN_ENDED.contains(&t.text))
                }
            };
            if depth > 0 || joined || continues(&source[i..]) {
                continue;
            }
            TokenKind::Newline
        } else if c.is_whitespace() {
            i += c.len_utf8();
            continue;
        } else if c == '#' || rest.starts_with("//") {
            i += rest.find('\n').unwrap_or(rest.len());
            continue;
        } else if c == '"' {
            let line = &rest[1..rest.find('\n').unwrap_or(rest.len())];
            let Some(end) = line.find('"') else {
                let span = Span { start, end: start + 1 + line.len() };
                return Err(Problem::new("This text has no closing quote.", span));
            };
            i += end + 2;
            tokens.push(Token {
                kind: TokenKind::Text,
                text: &source[start + 1..i - 1],
                span: Span { start, end: i },
            });
            continue;
        } else if c.is_ascii_digit() || c == '.' {
            let (value, end) = number(source, i)?;
            i = end;
            TokenKind::Number(value)
        } else if c.is_ascii_alphabetic() || c == '_' {
            i = run(i, wordy);
            TokenKind::Name
        } else if let Some(symbol) = SYMBOLS.iter().find(|s| rest.starts_with(**s)) {
            i += symbol.len();
            match *symbol {
                "(" => depth += 1,
                ")" => depth = depth.saturating_sub(1),
                _ => {}
            }
            TokenKind::Symbol
        } else {
            let span = Span { start, end: start + c.len_utf8() };
            return Err(Problem::new(format!("\"{c}\" has no meaning here."), span));
        };
        tokens.push(Token { kind, text: &source[start..i], span: Span { start, end: i } });
    }
    let end = Span { start: source.len(), end: source.len() };
    tokens.push(Token { kind: TokenKind::Newline, text: "\n", span: end });
    tokens.push(Token { kind: TokenKind::End, text: "", span: end });
    Ok(tokens)
}

/// Reads a number with an optional exponent and unit. Returns its value and where it ends.
fn number(source: &str, start: usize) -> Result<(f64, usize), Problem> {
    let bytes = source.as_bytes();
    let digits =
        |from: usize| from + bytes[from..].iter().take_while(|b| b.is_ascii_digit()).count();
    let mut end = digits(start);
    if bytes.get(end) == Some(&b'.') {
        end = digits(end + 1);
    }
    if end == start + 1 && bytes[start] == b'.' {
        return Err(Problem::new("A lone dot is not a number.", Span { start, end }));
    }
    if matches!(bytes.get(end), Some(b'e' | b'E')) {
        let sign = usize::from(matches!(bytes.get(end + 1), Some(b'+' | b'-')));
        let last = digits((end + 1 + sign).min(bytes.len()));
        if last > end + 1 + sign {
            end = last;
        }
    }
    let value: f64 = source[start..end].parse().expect("digits are a number");
    let rest = &source[end..];
    let (value, unit) = if rest.starts_with('%') {
        (value / 100.0, 1)
    } else if rest.starts_with("bps") {
        (value / 10_000.0, 3)
    } else {
        (value, 0)
    };
    end += unit;
    let tail = bytes[end..].iter().take_while(|b| b.is_ascii_alphanumeric() || **b == b'_').count();
    if tail > 0 {
        let span = Span { start, end: end + tail };
        let text = &source[start..end + tail];
        return Err(Problem::new(format!("\"{text}\" is not a number."), span)
            .hint("The units are % and bps."));
    }
    Ok((value, end))
}
