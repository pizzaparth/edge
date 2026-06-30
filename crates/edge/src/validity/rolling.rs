//! One locked period can be lucky, and people come back to it. These tests repeat the whole choice
//! at several points in the past, and look at what it earned in the years that followed. They stay
//! inside the research period, so they never use up the locked one.

use serde::{Deserialize, Serialize};

use super::sharpe::Track;
use crate::backtest::sharpe;
use crate::data::{Panel, date};

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Fold {
    /// The period in which the choice was tested.
    pub from: String,
    pub to: String,
    pub chosen: String,
    /// Sharpe ratio before the choice, and after it.
    pub train: f64,
    pub test: f64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Rolling {
    pub folds: Vec<Fold>,
    /// Was a whole search repeated, or only the choice of settings?
    pub searched: bool,
    /// Sharpe ratio over all test periods together.
    pub sharpe: f64,
    /// Chance that the true ratio is above zero.
    pub confidence: f64,
}

/// Most points in the past at which the choice is repeated.
const FOLDS: usize = 5;

/// Pairs of days: the end of the data that a choice may use, and the end of its test. Each choice
/// uses everything before its test, and the tests follow each other without a gap. The test is the
/// last fifth of what is known, which is the rule for the locked period too.
pub fn periods(end: usize, least: usize) -> Vec<(usize, usize)> {
    let mut out = vec![];
    let mut stop = end;
    while out.len() < FOLDS && stop * 4 / 5 >= least {
        out.push((stop * 4 / 5, stop));
        stop = stop * 4 / 5;
    }
    out.reverse();
    out
}

impl Rolling {
    /// `returns` holds the days of all tests, one after the other.
    pub fn new(folds: Vec<Fold>, returns: &[f64], searched: bool) -> Option<Rolling> {
        let track = Track::of(returns);
        (!folds.is_empty()).then(|| Rolling {
            folds,
            searched,
            sharpe: sharpe(returns),
            confidence: if track.ratio == 0.0 { 0.0 } else { track.confidence_above(0.0) },
        })
    }

    /// Choose again among versions of one strategy. Each version is a name and its daily returns.
    pub fn choosing(
        versions: &[(String, Vec<f64>)],
        panel: &Panel,
        start: usize,
        end: usize,
    ) -> Option<Rolling> {
        let mut returns = vec![];
        let folds = periods(end, start + 252)
            .into_iter()
            .filter_map(|(cut, stop)| {
                let (train, best) = versions
                    .iter()
                    .map(|v| (sharpe(&v.1[start..cut]), v))
                    .reduce(|a, b| if b.0 > a.0 { b } else { a })?;
                let test = &best.1[cut..stop];
                returns.extend_from_slice(test);
                Some(fold(panel, cut, stop, best.0.clone(), train, sharpe(test)))
            })
            .collect();
        Rolling::new(folds, &returns, false)
    }
}

pub fn fold(panel: &Panel, cut: usize, stop: usize, chosen: String, train: f64, test: f64) -> Fold {
    let day = |i: usize| date::format(panel.days[i]);
    Fold { from: day(cut), to: day(stop - 1), chosen, train, test }
}
