//! CSV import. Accepts one row per asset and day, or one column of closing prices per asset.

use std::collections::{HashMap, HashSet};

use super::build::{AssetInput, Dataset, Options, build, unit_of};
use super::date;
use super::panel::{ActionKind, Class, Source, Unit};
use super::vintage::PointInTime;
use crate::{Error, Result};

/// Split CSV text into rows, with support for quoted cells. Blank lines are dropped.
pub fn parse(text: &str) -> Vec<Vec<String>> {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let mut rows = vec![];
    let mut row = vec![];
    let mut cell = String::new();
    let mut quoted = false;
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '"' if quoted && chars.peek() == Some(&'"') => {
                cell.push('"');
                chars.next();
            }
            '"' => quoted = !quoted,
            ',' if !quoted => row.push(take(&mut cell)),
            '\n' if !quoted => {
                row.push(take(&mut cell));
                finish(&mut rows, &mut row);
            }
            '\r' if !quoted => {}
            _ => cell.push(c),
        }
    }
    row.push(take(&mut cell));
    finish(&mut rows, &mut row);
    rows
}

fn take(cell: &mut String) -> String {
    std::mem::take(cell).trim().to_string()
}

fn finish(rows: &mut Vec<Vec<String>>, row: &mut Vec<String>) {
    let row = std::mem::take(row);
    if row.iter().any(|c| !c.is_empty()) {
        rows.push(row);
    }
}

fn problem(line: usize, message: impl std::fmt::Display) -> Error {
    Error::new(format!("Line {line}: {message}"))
}

/// A timestamp counts as the trading day written in it, in its own time zone.
fn read_day(text: &str, line: usize) -> Result<i32> {
    let compact = text.len() == 8 && text.bytes().all(|b| b.is_ascii_digit());
    let day = if compact {
        date::parse(&format!("{}-{}-{}", &text[..4], &text[4..6], &text[6..]))
    } else {
        let rest = text.as_bytes().get(10);
        let clean = matches!(rest, None | Some(b'T' | b' '));
        text.get(..10).filter(|_| clean).and_then(date::parse)
    };
    let message = format!("\"{text}\" is not a date. Use the form 2024-01-31.");
    day.ok_or_else(|| problem(line, message))
}

fn read_number(text: Option<&String>, line: usize, column: &str) -> Result<f64> {
    let text = text.map_or("", String::as_str);
    if ["", "-", "na", "n/a", "nan", "null"].contains(&text.to_lowercase().as_str()) {
        return Ok(f64::NAN);
    }
    text.parse()
        .ok()
        .filter(|v: &f64| v.is_finite())
        .ok_or_else(|| problem(line, format!("{column} is \"{text}\", which is not a number.")))
}

/// Some common names for the same column.
fn standard(name: &str) -> String {
    let name = name.to_lowercase();
    match name.as_str() {
        "ticker" | "asset" => "symbol",
        "datetime" | "timestamp" | "time" => "date",
        "price" => "close",
        "vol" => "volume",
        "published" => "known",
        other => other,
    }
    .to_string()
}

/// An asset whose prices end this many days before the data does has stopped trading.
const ENDED: i32 = 60;

/// A file has no other way to say that a company failed. Without this, a position in one would
/// stay open for ever at its last price.
fn mark_ended(inputs: &mut [AssetInput]) {
    let last = |a: &AssetInput| a.rows.iter().map(|r| r.0).max();
    let end = inputs.iter().filter_map(last).max().unwrap_or(0);
    for a in inputs {
        a.delisted = last(a).filter(|day| end - day > ENDED);
    }
}

pub fn import(text: &str, name: &str) -> Result<Dataset> {
    let rows = parse(text);
    if rows.len() < 3 {
        return Err(Error::new("The file needs a header and at least two rows."));
    }
    let header: Vec<String> = rows[0].iter().map(|h| standard(h)).collect();
    let Some(date_at) = header.iter().position(|h| h == "date") else {
        let have = rows[0].join(", ");
        return Err(Error::new(format!("No date column. The columns are: {have}.")));
    };
    if header.iter().any(|h| h == "close") {
        read_long(&rows, &header, date_at, name)
    } else {
        read_wide(&rows, date_at, name)
    }
}

fn read_wide(rows: &[Vec<String>], date_at: usize, name: &str) -> Result<Dataset> {
    let mut days = vec![];
    let mut seen = HashSet::new();
    for (i, row) in rows[1..].iter().enumerate() {
        let day = read_day(row.get(date_at).map_or("", String::as_str), i + 2)?;
        if !seen.insert(day) {
            return Err(problem(i + 2, "this date appears twice."));
        }
        days.push(day);
    }
    let mut inputs = vec![];
    for (c, symbol) in rows[0].iter().enumerate() {
        if c == date_at || symbol.is_empty() {
            continue;
        }
        let mut observed = vec![];
        for (i, row) in rows[1..].iter().enumerate() {
            let close = read_number(row.get(c), i + 2, symbol)?;
            if !close.is_nan() {
                observed.push((days[i], vec![close]));
            }
        }
        if !observed.is_empty() {
            inputs.push(AssetInput::new(symbol, symbol, Class::Other, observed));
        }
    }
    mark_ended(&mut inputs);
    build(inputs, Options::new(name, Source::Import, &[("close", Unit::Price)]))
}

const RESERVED: [&str; 7] = ["date", "symbol", "class", "name", "split", "dividend", "known"];
const MARKET: [&str; 5] = ["open", "high", "low", "close", "volume"];

fn read_long(
    rows: &[Vec<String>],
    header: &[String],
    date_at: usize,
    name: &str,
) -> Result<Dataset> {
    let at = |column: &str| header.iter().position(|h| h == column);
    let values: Vec<(usize, &str)> = header
        .iter()
        .enumerate()
        .filter(|(_, h)| !h.is_empty() && !RESERVED.contains(&h.as_str()))
        .map(|(i, h)| (i, h.as_str()))
        .collect();
    for (_, h) in &values {
        let simple = h
            .bytes()
            .enumerate()
            .all(|(i, b)| b.is_ascii_lowercase() || b == b'_' || (i > 0 && b.is_ascii_digit()));
        if !simple {
            let message = format!("Column \"{h}\" needs a simple name, such as \"book_value\".");
            return Err(Error::new(message));
        }
    }
    let known_at = at("known");
    let late = |h: &str| known_at.is_some() && !MARKET.contains(&h);
    let mut inputs: Vec<AssetInput> = vec![];
    let mut index: HashMap<String, usize> = HashMap::new();
    let mut published: HashMap<(usize, usize), PointInTime> = HashMap::new();
    let mut seen = HashSet::new();
    for (i, row) in rows[1..].iter().enumerate() {
        let line = i + 2;
        let cell = |c: Option<usize>| c.and_then(|c| row.get(c)).map_or("", String::as_str);
        let symbol = if at("symbol").is_some() { cell(at("symbol")) } else { name };
        if symbol.is_empty() {
            return Err(problem(line, "the symbol is empty."));
        }
        let day = read_day(cell(Some(date_at)), line)?;
        let known = match cell(known_at) {
            "" => day,
            text => read_day(text, line)?,
        };
        if known < day {
            return Err(problem(line, "a value cannot be known before its date."));
        }
        if !seen.insert((symbol.to_string(), day, known)) {
            return Err(problem(line, format!("{symbol} has this date twice.")));
        }
        let a = match index.get(symbol) {
            Some(a) => *a,
            None => {
                let class = match cell(at("class")).to_lowercase().as_str() {
                    "" => Class::Other,
                    text => Class::parse(text).ok_or_else(|| {
                        let all = Class::ALL.map(Class::name).join(", ");
                        problem(line, format!("class must be one of {all}."))
                    })?,
                };
                let title = match cell(at("name")) {
                    "" => symbol,
                    title => title,
                };
                inputs.push(AssetInput::new(symbol, title, class, vec![]));
                index.insert(symbol.to_string(), inputs.len() - 1);
                inputs.len() - 1
            }
        };
        let mut numbers = vec![];
        for (k, (c, h)) in values.iter().enumerate() {
            let v = read_number(row.get(*c), line, h)?;
            if late(h) && !v.is_nan() {
                published.entry((a, k)).or_default().add(day, known, v);
            }
            numbers.push(if late(h) { f64::NAN } else { v });
        }
        if numbers.iter().any(|v| !v.is_nan()) {
            inputs[a].rows.push((day, numbers));
        }
        for (column, kind) in [("split", ActionKind::Split), ("dividend", ActionKind::Dividend)] {
            let v = read_number(at(column).and_then(|c| row.get(c)), line, column)?;
            if v > 0.0 {
                inputs[a].actions.push((day, kind, v));
            }
        }
    }
    // Late values enter the panel on the day they became known, not on the day they describe.
    if !published.is_empty() {
        inputs.iter_mut().for_each(|i| i.rows.sort_by_key(|r| r.0));
    }
    for ((a, k), store) in &published {
        let rows = &mut inputs[*a].rows;
        let days: Vec<i32> = rows.iter().map(|r| r.0).collect();
        for ((_, numbers), value) in rows.iter_mut().zip(store.latest_on(&days)) {
            numbers[*k] = value.unwrap_or(f64::NAN);
        }
    }
    inputs.retain(|i| !i.rows.is_empty());
    mark_ended(&mut inputs);
    let columns: Vec<(&str, Unit)> = values.iter().map(|(_, h)| (*h, unit_of(h))).collect();
    build(inputs, Options::new(name, Source::Import, &columns))
}
