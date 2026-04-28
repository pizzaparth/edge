//! Simple, well-known factors, and how much of a strategy they explain.

use serde::{Deserialize, Serialize};

use crate::backtest::{simulate, targets};
use crate::data::{Panel, Unit};
use crate::lang::compile_or_explain;
use crate::math::regression::{Errors, default_lags, ols_with};
use crate::{Error, Result};

const RISK: &str = "std(returns(close), 63)";
/// Name and signal. `RISK` stands for recent volatility.
const FACTORS: [(&str, &str); 5] = [
    ("Holding everything", "1 / RISK"),
    ("12-month trend", "(close / lag(close, 252) - 1) / (RISK * 16)"),
    ("Winners minus losers", "rank(close / lag(close, 252)) - 0.5"),
    ("One-week reversal", "-(close / lag(close, 5) - 1) / RISK"),
    ("Calm minus volatile", "0.5 - rank(RISK)"),
];

pub struct Factor {
    pub name: &'static str,
    pub returns: Vec<f64>,
}

/// Factor returns before costs, each scaled to about 10% volatility.
pub fn build_factors(panel: &Panel) -> Vec<Factor> {
    let schema: Vec<(String, Unit)> = panel.schema();
    FACTORS
        .iter()
        .map(|&(name, signal)| {
            let signal = signal.replace("RISK", RISK);
            let source = format!("signal {signal}\nportfolio {{\nvolatility 10%\ncost 0\n}}");
            let program = compile_or_explain(&source, &schema).expect("factors are valid");
            let spec = program.ast.spec;
            let t = targets::build(&program.evaluate(panel), panel, &spec);
            Factor { name, returns: simulate::run(&t, &panel.market(), &spec).gross }
        })
        .collect()
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Beta {
    pub name: String,
    pub beta: f64,
    pub t: f64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Exposure {
    /// Yearly return that the factors do not explain, and its t statistic.
    pub alpha: f64,
    pub alpha_t: f64,
    pub r2: f64,
    pub betas: Vec<Beta>,
}

impl Exposure {
    /// The factor with the clearest link.
    pub fn strongest(&self) -> &str {
        let best = self.betas.iter().max_by(|a, b| a.t.abs().total_cmp(&b.t.abs()));
        best.map_or("none", |b| &b.name)
    }
}

/// Regress returns that start on day `from` on the factors, with errors that allow for
/// autocorrelation.
pub fn exposure(returns: &[f64], factors: &[Factor], from: usize) -> Result<Exposure> {
    let range = from..from + returns.len();
    let used: Vec<(&str, &[f64])> = factors
        .iter()
        .map(|f| (f.name, &f.returns[range.clone()]))
        .filter(|(_, r)| r.iter().any(|v| *v != 0.0))
        .collect();
    if used.is_empty() {
        return Err(Error::new("None of the factors traded in this period."));
    }
    let x: Vec<&[f64]> = used.iter().map(|u| u.1).collect();
    let fit = ols_with(returns, &x, true, Errors::NeweyWest(default_lags(returns.len())))?;
    Ok(Exposure {
        alpha: fit.beta[0] * 252.0,
        alpha_t: fit.t[0],
        r2: fit.r2,
        betas: used
            .iter()
            .enumerate()
            .map(|(i, u)| Beta { name: u.0.into(), beta: fit.beta[i + 1], t: fit.t[i + 1] })
            .collect(),
    })
}
