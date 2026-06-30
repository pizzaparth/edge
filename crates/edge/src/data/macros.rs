//! The bundled macro dataset: currencies, energy, and Treasury bonds.

use super::build::{AssetInput, Dataset, Options, Rules, build};
use super::panel::{Class, Source, Unit};
use super::{csv, date};
use crate::math::fp::pow;
use crate::{Error, Result};

const ASSETS: [(&str, &str, Class); 16] = [
    ("EURUSD", "Euro", Class::Fx),
    ("JPYUSD", "Japanese yen", Class::Fx),
    ("GBPUSD", "British pound", Class::Fx),
    ("CHFUSD", "Swiss franc", Class::Fx),
    ("AUDUSD", "Australian dollar", Class::Fx),
    ("CADUSD", "Canadian dollar", Class::Fx),
    ("NZDUSD", "New Zealand dollar", Class::Fx),
    ("SEKUSD", "Swedish krona", Class::Fx),
    ("NOKUSD", "Norwegian krone", Class::Fx),
    ("ZARUSD", "South African rand", Class::Fx),
    ("SGDUSD", "Singapore dollar", Class::Fx),
    ("KRWUSD", "South Korean won", Class::Fx),
    ("WTI", "Crude oil, WTI", Class::Commodity),
    ("BRENT", "Crude oil, Brent", Class::Commodity),
    ("GASOLINE", "Gasoline, New York", Class::Commodity),
    ("HEATING", "Heating oil, New York", Class::Commodity),
];
/// Column in the file, symbol, name, and years to maturity.
const BONDS: [(&str, &str, &str, f64); 4] = [
    ("Y2", "UST2Y", "US Treasury, 2 years", 2.0),
    ("Y5", "UST5Y", "US Treasury, 5 years", 5.0),
    ("Y10", "UST10Y", "US Treasury, 10 years", 10.0),
    ("Y20", "UST20Y", "US Treasury, 20 years", 20.0),
];

pub const NOTES: [&str; 5] = [
    "Currency returns are spot moves and leave out the interest earned or paid.",
    "Energy prices are spot prices. A real strategy would trade futures, which also have roll costs.",
    "Treasury returns are estimated from published yields, in excess of the three-month bill.",
    "The three sources record prices at different hours of the day.",
    "The assets were chosen today, so markets that disappeared are not represented.",
];

/// Price per unit of face value of a bond with two coupons a year.
pub fn bond_price(coupon: f64, rate: f64, years: f64) -> f64 {
    let n = years * 2.0;
    if rate.abs() < 1e-12 {
        return 1.0 + coupon * n / 2.0;
    }
    let v = pow(1.0 + rate / 2.0, -n);
    coupon / rate * (1.0 - v) + v
}

/// Index of a constant-maturity bond. Each day it buys a new bond at par, earns one day of the
/// yield above the three-month bill, and is repriced at the new yield. Rows are day, yield, bill.
pub fn bond_index(rows: &[(i32, f64, f64)], years: f64) -> Vec<(i32, f64)> {
    let mut level = 100.0;
    let mut previous: Option<(i32, f64, f64)> = None;
    rows.iter()
        .map(|&(day, rate, bill)| {
            if let Some((last, coupon, cash)) = previous {
                let elapsed = f64::from(day - last) / 365.0;
                level *= bond_price(coupon, rate, years) + (coupon - cash) * elapsed;
            }
            previous = Some((day, rate, bill));
            (day, level)
        })
        .collect()
}

pub fn load(text: &str) -> Result<Dataset> {
    let rows = csv::parse(text);
    let damaged = || Error::new("The macro dataset is damaged.");
    if rows.len() < 3 || rows.iter().any(|r| r.len() != rows[0].len()) {
        return Err(damaged());
    }
    let days = rows[1..]
        .iter()
        .map(|r| date::parse(&r[0]).ok_or_else(damaged))
        .collect::<Result<Vec<i32>>>()?;
    let column = |name: &str| -> Result<Vec<f64>> {
        let c = rows[0].iter().position(|h| h == name).ok_or_else(damaged)?;
        Ok(rows[1..].iter().map(|r| r[c].parse().unwrap_or(f64::NAN)).collect())
    };
    let mut inputs = vec![];
    for (symbol, name, class) in ASSETS {
        let prices = days.iter().zip(column(symbol)?).filter(|(_, v)| !v.is_nan());
        inputs.push(AssetInput::new(
            symbol,
            name,
            class,
            prices.map(|(d, v)| (*d, vec![v])).collect(),
        ));
    }
    let bill = column("Y3M")?;
    for (code, symbol, name, years) in BONDS {
        let yields: Vec<(i32, f64, f64)> = days
            .iter()
            .zip(column(code)?)
            .zip(&bill)
            .filter(|((_, long), bill)| !long.is_nan() && !bill.is_nan())
            .map(|((day, long), bill)| (*day, long / 100.0, bill / 100.0))
            .collect();
        let index = bond_index(&yields, years).into_iter().map(|(d, v)| (d, vec![v])).collect();
        inputs.push(AssetInput::new(symbol, name, Class::Rates, index));
    }
    build(
        inputs,
        Options {
            rules: Rules { min_coverage: 0.5, ..Rules::default() },
            notes: NOTES.map(String::from).to_vec(),
            ..Options::new(
                "Currencies, energy, and bonds",
                Source::Macro,
                &[("close", Unit::Price)],
            )
        },
    )
}
