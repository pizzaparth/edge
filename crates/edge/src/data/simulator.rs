//! A made-up stock market. Because the truth is known, it can be used to test the referee.

use serde::{Deserialize, Serialize};

use super::build::{AssetInput, Dataset, Options, Rules, build, unit_of};
use super::calendar::{Calendar, sessions};
use super::date::day_of;
use super::panel::{ActionKind, Class, Source};
use crate::math::fp::exp;
use crate::math::random::Random;
use crate::{Error, Result};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Planted {
    #[default]
    None,
    Momentum,
    Reversal,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Simulation {
    pub seed: u32,
    pub assets: usize,
    pub years: f64,
    pub signal: Planted,
    /// Share of a stock's daily risk that the planted signal explains, as a correlation. 0.01 is
    /// realistic for a good signal, and 0.03 is very strong.
    pub strength: f64,
}

impl Default for Simulation {
    fn default() -> Simulation {
        Simulation { seed: 1, assets: 60, years: 10.0, signal: Planted::None, strength: 0.0 }
    }
}

const SECTORS: usize = 6;

impl Simulation {
    /// Options can come from a file, and must not ask for more than a computer can hold.
    pub fn check(&self) -> Result<()> {
        let valid = (1..=500).contains(&self.assets)
            && (0.5..=60.0).contains(&self.years)
            && (0.0..=1.0).contains(&self.strength);
        if valid {
            Ok(())
        } else {
            Err(Error::new(
                "A made-up market needs 1 to 500 companies, half a year to 60 years, and a strength from 0 to 1.",
            ))
        }
    }
}

pub fn simulate(options: &Simulation) -> Dataset {
    let mut rng = Random::new(options.seed);
    let start = day_of(2010, 1, 4);
    let days = sessions(Calendar::Nyse, start, start + (options.years * 365.25).round() as i32);

    // Volatility comes in waves, and the market and sectors move many stocks at once.
    let (mut h, mut shock) = (1.0, 0.0);
    let mut common = Vec::with_capacity(days.len());
    for _ in &days {
        h = 0.03 + 0.09 * shock * shock + 0.88 * h;
        shock = f64::sqrt(h) * rng.normal();
        let level = f64::sqrt(h);
        let sectors: [f64; SECTORS] = std::array::from_fn(|_| 0.004 * level * rng.normal());
        common.push((level, 0.0003 + 0.0085 * shock, sectors));
    }
    let inputs = (0..options.assets).map(|a| company(a, options, &days, &common, rng.fork()));

    let planted = if options.signal == Planted::None || options.strength == 0.0 {
        "No signal was planted, so any strategy that looks good here is luck.".to_string()
    } else {
        let kind = if options.signal == Planted::Momentum { "momentum" } else { "reversal" };
        format!("A {kind} signal was planted with strength {}.", options.strength)
    };
    let columns = ["open", "high", "low", "close", "volume"].map(|c| (c, unit_of(c)));
    let settings = Options {
        rules: Rules { min_coverage: 0.0, ..Rules::default() },
        notes: vec!["These companies do not exist. The market starts in 2010.".into(), planted],
        ..Options::new("Simulated stocks", Source::Simulated, &columns)
    };
    build(inputs.collect(), settings).expect("simulated data is always valid")
}

fn company(
    a: usize,
    options: &Simulation,
    days: &[i32],
    common: &[(f64, f64, [f64; SECTORS])],
    mut rng: Random,
) -> AssetInput {
    let beta = 0.6 + 0.8 * rng.uniform();
    let risk = 0.009 + 0.012 * rng.uniform();
    let payout = if rng.chance(0.6) { 0.01 + 0.03 * rng.uniform() } else { 0.0 };
    let turnover = 14.0 + 1.2 * rng.normal();
    let mut price = exp(3.4 + 0.7 * rng.normal());
    let mut past: Vec<f64> = Vec::with_capacity(days.len());
    let (mut slow, mut fast) = (0.0, 0.0);
    let symbol = format!("S{:02}", a + 1);
    let name = format!("Simulated company {}", a + 1);
    let mut out = AssetInput::new(&symbol, &name, Class::Equity, vec![]);
    for (d, (&day, (level, market, sectors))) in days.iter().zip(common).enumerate() {
        let noise = level.sqrt() * risk * rng.student_t(5.0) / f64::sqrt(5.0 / 3.0);
        let edge = match options.signal {
            Planted::Momentum if d > 80 => options.strength * slow / 60f64.sqrt(),
            Planted::Reversal if d > 80 => -options.strength * fast / 5f64.sqrt(),
            _ => 0.0,
        };
        let own = edge + noise;
        let r = f64::max(-0.7, beta * market + sectors[a % SECTORS] + own);
        past.push(own);
        slow += own - if d >= 60 { past[d - 60] } else { 0.0 };
        fast += own - if d >= 5 { past[d - 5] } else { 0.0 };

        let before = price;
        let overnight = 0.3 * r + 0.3 * risk * rng.normal();
        let mut close = before * (1.0 + r);
        let mut open = before * (1.0 + overnight);
        if payout > 0.0 && d > 0 && d % 63 == a * 7 % 63 {
            let cash = (before * payout * 25.0).round() / 100.0;
            if cash > 0.0 {
                out.actions.push((day, ActionKind::Dividend, cash));
                close -= cash;
                open -= cash;
            }
        }
        if before > 180.0 {
            let ratio = if before > 400.0 { 4.0 } else { 2.0 };
            out.actions.push((day, ActionKind::Split, ratio));
            close /= ratio;
            open /= ratio;
        }
        let reach = risk * f64::max(open, close) * 0.6;
        let high = f64::max(open, close) + rng.normal().abs() * reach;
        let low = f64::min(open, close) - rng.normal().abs() * reach;
        let low = f64::max(low, 0.5 * f64::min(open, close));
        let volume =
            (exp(turnover + 8.0 * r.abs() + 0.3 * rng.normal()) / f64::max(close, 1.0)).round();
        out.rows.push((day, vec![open, high, low, close, volume]));
        price = close;
        // Weak companies fail. A dataset without them would flatter every strategy.
        let hazard = if price < 6.0 { 0.0015 } else { 0.00003 };
        if d > 250 && (price < 2.0 || rng.chance(hazard)) {
            out.delisted = Some(day);
            break;
        }
    }
    out
}
