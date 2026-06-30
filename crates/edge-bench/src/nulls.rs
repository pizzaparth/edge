//! Markets with nothing to find, made in ways that the engine's own simulator does not know.
//!
//! The simulator in `edge::data::simulator` was written by the same hand as the referee, so passing
//! on it proves little. The markets here share only the random numbers and the panel format with
//! the engine. Every price in them is a martingale at the moments when orders can fill: no rule
//! that uses the past can have an expected profit, before or after costs. There is no upward drift
//! either, so holding everything does not pay. Any strategy that Edge approves here is an error.
//!
//! The exception is `Survivors`, which is wrong on purpose. See there.

use edge::data::build::{AssetInput, Options, Rules, build, unit_of};
use edge::data::simulator::Planted;
use edge::data::{Class, Panel, Source, date};
use edge::math::fp::{exp, pow};
use edge::math::random::Random;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Family {
    /// Independent normal returns. The textbook case.
    Plain,
    /// Student t with three degrees of freedom, which has no finite kurtosis.
    HeavyTails,
    /// Each asset has its own GARCH process, and falls raise volatility more than rises.
    Clustering,
    /// Half of the closes jump between bid and ask, and half lag behind the true price, so returns
    /// are autocorrelated. Orders fill at the open, at the true price, so nobody can earn that.
    Autocorrelation,
    /// One factor explains 80% of every asset, so forty assets are worth little more than one.
    OneFactor,
    /// Calm years are interrupted by months in which risk triples and everything moves together.
    Regimes,
    /// Missing days, long gaps, and assets that start late.
    MissingData,
    /// Real days of the macro dataset, without their average return, drawn in random order. They
    /// keep the tails and links of real markets and lose everything that depends on time.
    ShuffledReality,
    /// Tails, clustering, autocorrelation, a factor, regimes, and missing data at once.
    Everything,
    /// Only the companies that never lost 60% are listed, as in a list drawn up today. Prices were
    /// random when they happened, but this list was chosen with hindsight, so its past returns are
    /// too good. No test on the listed prices can prove that. Edge can only notice that nothing in
    /// the list ever failed.
    Survivors,
}

impl Family {
    pub const ALL: [Family; 10] = [
        Family::Plain,
        Family::HeavyTails,
        Family::Clustering,
        Family::Autocorrelation,
        Family::OneFactor,
        Family::Regimes,
        Family::MissingData,
        Family::ShuffledReality,
        Family::Everything,
        Family::Survivors,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Family::Plain => "Independent normal returns",
            Family::HeavyTails => "Heavy tails",
            Family::Clustering => "Volatility clustering",
            Family::Autocorrelation => "Autocorrelated prices",
            Family::OneFactor => "One dominant factor",
            Family::Regimes => "Regime changes",
            Family::MissingData => "Missing data",
            Family::ShuffledReality => "Shuffled real markets",
            Family::Everything => "All of these at once",
            Family::Survivors => "Only survivors listed",
        }
    }
}

const ASSETS: usize = 40;
const DAYS: usize = 2520;
const COLUMNS: [&str; 5] = ["open", "high", "low", "close", "volume"];

/// Days of trading, without weekends, from the start of 2010.
fn calendar() -> Vec<i32> {
    let start = date::parse("2010-01-01").expect("a date");
    (start..).filter(|d| !matches!(date::weekday(*d), 0 | 6)).take(DAYS).collect()
}

/// Adds a planted pattern to the part of the returns that belongs to one asset alone.
struct Pattern {
    signal: Planted,
    strength: f64,
    own: Vec<f64>,
}

impl Pattern {
    fn new(signal: Planted, strength: f64) -> Pattern {
        Pattern { signal, strength, own: Vec::with_capacity(DAYS) }
    }

    /// Expected return today, given the returns up to yesterday.
    fn edge(&self) -> f64 {
        let past =
            |n: usize| self.own[self.own.len() - n..].iter().sum::<f64>() / (n as f64).sqrt();
        match self.signal {
            _ if self.own.len() < 80 => 0.0,
            Planted::None => 0.0,
            Planted::Momentum => self.strength * past(60),
            Planted::Reversal => -self.strength * past(5),
        }
    }
}

pub fn market(
    family: Family,
    real: &[Vec<f64>],
    seed: u32,
    signal: Planted,
    strength: f64,
) -> Panel {
    // Another stream of numbers than the one that the engine's simulator gets from this seed.
    let mut rng = Random::new(seed ^ 0x5eed_0000);
    if family == Family::ShuffledReality {
        return shuffled(real, &mut rng, signal, strength);
    }
    let all = family == Family::Everything;
    let is = |f: Family| family == f || all;
    let heavy = is(Family::HeavyTails);
    let count = if family == Family::Survivors { 3 * ASSETS } else { ASSETS };
    let days = calendar();

    // Risk of the whole market and the share of it that all assets have in common.
    let mut crisis = false;
    let mut common = Vec::with_capacity(DAYS);
    for _ in 0..DAYS {
        crisis = rng.chance(if crisis { 1.0 - 1.0 / 60.0 } else { 1.0 / 250.0 });
        let (level, share) = match family {
            _ if is(Family::Regimes) && crisis => (2.2, 0.7),
            _ if is(Family::Regimes) => (0.7, 0.2),
            Family::OneFactor => (1.0, 0.8),
            _ => (1.0, 0.2),
        };
        common.push((level, share, shock(&mut rng, heavy), shock(&mut rng, heavy)));
    }
    let mut inputs = vec![];
    for a in 0..count {
        if inputs.len() == ASSETS {
            break;
        }
        let mut own = rng.fork();
        let risk = 0.01 + 0.01 * own.uniform();
        let start = 20.0 + 80.0 * own.uniform();
        let (mut price, mut lowest) = (start, start);
        let (mut variance, mut last) = (1.0, 0.0);
        let mut activity = 0.0;
        let mut pattern = Pattern::new(signal, strength);
        let begins = if is(Family::MissingData) && own.chance(0.25) { own.below(756) } else { 0 };
        let mut away = 0;
        let bounces = a % 2 == 0;
        let name = format!("N{:03}", a + 1);
        // Only the biased list claims to be a list of companies.
        let class = if family == Family::Survivors { Class::Equity } else { Class::Fx };
        let mut out = AssetInput::new(&name, &name, class, vec![]);
        for (d, &(level, share, night, day)) in common.iter().enumerate() {
            if is(Family::Clustering) {
                let fall = if last < 0.0 { 0.06 } else { 0.0 };
                variance = 0.03 + (0.04 + fall) * last * last + 0.90 * variance;
            }
            let size = risk * level * f64::sqrt(variance);
            let edge = pattern.edge();
            // The night and the day are separate steps, so the open is a fair price as well.
            let (mut alone, mut z) = (0.0, 0.0);
            let mut step = |weight: f64, together: f64| {
                let mine = f64::sqrt(1.0 - share) * shock(&mut own, heavy) * weight.sqrt();
                let both = f64::sqrt(share) * together * weight.sqrt();
                alone += size * mine;
                z += mine + both;
                // Cut at the same distance on both sides, which keeps the average at zero.
                (size * (mine + both)).clamp(-0.5, 0.5) + edge * weight
            };
            let open = price * (1.0 + step(0.3, night));
            let close = open * (1.0 + step(0.7, day));
            pattern.own.push(alone + edge);
            last = z * f64::sqrt(variance);
            let before = std::mem::replace(&mut price, close);
            lowest = f64::min(lowest, close);
            activity = 0.95 * activity + 0.2 * own.normal();
            if is(Family::MissingData) {
                if away == 0 && own.chance(0.002) {
                    away = 3 + own.below(23);
                }
                away = usize::max(away, 1) - 1;
                if d < begins || away > 0 || own.chance(0.04) {
                    continue;
                }
            }
            let quote = if !is(Family::Autocorrelation) {
                close
            } else if bounces {
                close * if own.chance(0.5) { 1.004 } else { 0.996 }
            } else {
                pow(close, 0.7) * pow(before, 0.3)
            };
            let reach = 0.4 * size;
            let high = f64::max(open, quote) * (1.0 + reach * own.normal().abs());
            let low = f64::min(open, quote) / (1.0 + reach * own.normal().abs());
            let volume = (1e6 * exp(activity) / quote).round();
            out.rows.push((days[d], vec![open, high, low, quote, volume]));
        }
        if family != Family::Survivors || lowest > 0.4 * start {
            inputs.push(out);
        }
    }
    finish(inputs, &COLUMNS)
}

/// A random move with a variance of one, equally likely in both directions.
fn shock(rng: &mut Random, heavy: bool) -> f64 {
    if heavy { rng.student_t(3.0) / f64::sqrt(3.0) } else { rng.normal() }
}

/// Daily returns of the macro dataset without their average, one row for each asset.
pub fn real_returns(panel: &Panel) -> Vec<Vec<f64>> {
    panel
        .returns()
        .into_iter()
        .map(|r| {
            let known: Vec<f64> = r.iter().copied().filter(|v| v.is_finite()).collect();
            let mean = known.iter().sum::<f64>() / known.len() as f64;
            r.iter().map(|v| if v.is_finite() { v - mean } else { 0.0 }).collect()
        })
        .collect()
}

fn shuffled(real: &[Vec<f64>], rng: &mut Random, signal: Planted, strength: f64) -> Panel {
    let days = calendar();
    // All assets get the same real day, which keeps the links between them.
    let order: Vec<usize> = (0..DAYS).map(|_| 1 + rng.below(real[0].len() - 1)).collect();
    let inputs = real.iter().enumerate().map(|(a, r)| {
        let mut pattern = Pattern::new(signal, strength);
        let mut price = 100.0;
        let rows = days.iter().zip(&order).map(|(day, i)| {
            let move_today = r[*i] + pattern.edge();
            pattern.own.push(move_today);
            price *= 1.0 + move_today;
            (*day, vec![price])
        });
        let name = format!("R{:03}", a + 1);
        AssetInput::new(&name, &name, Class::Fx, rows.collect())
    });
    finish(inputs.collect(), &["close"])
}

fn finish(inputs: Vec<AssetInput>, columns: &[&str]) -> Panel {
    let columns: Vec<_> = columns.iter().map(|c| (*c, unit_of(c))).collect();
    let rules = Rules { min_coverage: 0.0, ..Rules::default() };
    let options = Options { rules, ..Options::new("Null market", Source::Import, &columns) };
    build(inputs, options).expect("a valid market").panel
}

#[cfg(test)]
mod tests {
    use super::*;
    use edge::math::stats::{correlation, mean, moments, std};

    fn make(family: Family, seed: u32) -> Panel {
        let real = real_returns(&crate::macro_panel());
        market(family, &real, seed, Planted::None, 0.0)
    }

    /// Returns from open to open, which is what an order can earn.
    fn tradable(p: &Panel) -> Vec<Vec<f64>> {
        let t = p.days.len();
        let prices = p.column("open").unwrap_or(p.close());
        prices.chunks_exact(t).map(edge::data::panel::returns_of).collect()
    }

    fn finite(x: &[f64]) -> Vec<f64> {
        x.iter().copied().filter(|v| v.is_finite()).collect()
    }

    fn autocorrelation(x: &[f64]) -> f64 {
        let rows: Vec<(f64, f64)> = x
            .windows(2)
            .filter(|w| w[0].is_finite() && w[1].is_finite())
            .map(|w| (w[0], w[1]))
            .collect();
        let (a, b): (Vec<f64>, Vec<f64>) = rows.into_iter().unzip();
        correlation(&a, &b)
    }

    /// The average return of a tradable price must be zero in every honest family.
    #[test]
    fn there_is_nothing_to_earn() {
        for family in Family::ALL.into_iter().filter(|f| *f != Family::Survivors) {
            // Averages of whole markets, because assets move together.
            let averages: Vec<f64> = (0..24)
                .map(|seed| {
                    let r = tradable(&make(family, seed));
                    mean(&r.iter().map(|x| mean(&finite(x))).collect::<Vec<_>>())
                })
                .collect();
            let t = mean(&averages) / std(&averages) * 24f64.sqrt();
            assert!(t.abs() < 3.5, "{family:?}: t = {t:.2}");
        }
        // And in the family that is wrong on purpose, it must not be.
        let biased: Vec<f64> = (0..12)
            .map(|seed| {
                let r = tradable(&make(Family::Survivors, seed));
                mean(&r.iter().map(|x| mean(&finite(x))).collect::<Vec<_>>())
            })
            .collect();
        assert!(mean(&biased) > 0.0001, "{biased:?}");
    }

    #[test]
    fn each_family_has_the_property_it_is_named_after() {
        let returns = |f| make(f, 1).returns();
        let typical = |rows: &[Vec<f64>], get: &dyn Fn(&[f64]) -> f64| {
            mean(&rows.iter().map(|r| get(&finite(r))).collect::<Vec<_>>())
        };
        let kurtosis = |r: &[f64]| moments(r).kurtosis;
        let clustering =
            |r: &[f64]| autocorrelation(&r.iter().map(|v| v.abs()).collect::<Vec<_>>());
        let together = |rows: &[Vec<f64>]| correlation(&rows[0][1..], &rows[1][1..]);
        let plain = returns(Family::Plain);
        assert!((typical(&plain, &kurtosis) - 3.0).abs() < 0.2);
        assert!(typical(&plain, &clustering).abs() < 0.03);
        assert!(typical(&returns(Family::HeavyTails), &kurtosis) > 6.0);
        assert!(typical(&returns(Family::Clustering), &clustering) > 0.05);
        assert!(typical(&returns(Family::Regimes), &clustering) > 0.05);
        assert!(together(&returns(Family::OneFactor)) > 0.7 && together(&plain) < 0.3);
        let quoted = returns(Family::Autocorrelation);
        assert!(autocorrelation(&quoted[0]) < -0.03 && autocorrelation(&quoted[1]) > 0.1);
        // The same market at prices that can be traded has no memory.
        let fair = tradable(&make(Family::Autocorrelation, 1));
        assert!(mean(&fair.iter().map(|r| autocorrelation(r)).collect::<Vec<_>>()).abs() < 0.02);
        let gaps = make(Family::MissingData, 1);
        assert!(gaps.close().iter().any(|v| v.is_nan()) && gaps.fresh.contains(&0));
        assert_eq!(make(Family::Survivors, 1).assets.len(), 40);
        assert!(typical(&returns(Family::ShuffledReality), &kurtosis) > 6.0);
    }
}
