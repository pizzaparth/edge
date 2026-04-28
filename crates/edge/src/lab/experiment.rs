//! Experiments: everything needed to repeat a result, and the result itself.

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::data::panel::hex;
use crate::data::simulator::Simulation;
use crate::data::{Panel, Unit, build::Dataset, macros, simulator};
use crate::discovery::search::{Search, SearchOptions, Trial, run as run_search, trial_source};
use crate::lang::compile_or_explain;
use crate::validity::{JudgeOptions, Judgement, judge};
use crate::{Error, Result};

pub const ENGINE_VERSION: &str = env!("CARGO_PKG_VERSION");

/// How to get a dataset again.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum Origin {
    Macro,
    Simulated { options: Simulation },
    Import { name: String },
}

impl Origin {
    /// Load the data, if it does not depend on a file of the user. `macro_csv` is the bundled
    /// dataset.
    pub fn open(&self, macro_csv: &str) -> Result<Dataset> {
        match self {
            Origin::Macro => macros::load(macro_csv),
            Origin::Simulated { options } => Ok(simulator::simulate(options)),
            Origin::Import { name } => Err(Error::new(format!(
                "This experiment used the file {name}. Open it again first."
            ))),
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct DatasetRecord {
    pub origin: Origin,
    pub name: String,
    pub hash: String,
    pub assets: usize,
    pub notes: Vec<String>,
    /// Name and unit of each column, which the strategy was compiled for.
    pub columns: Vec<(String, Unit)>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SearchRecord {
    pub options: SearchOptions,
    pub discarded: usize,
    pub trials: Vec<Trial>,
    /// The attempt that was judged.
    pub chosen: usize,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Outcome {
    #[serde(flatten)]
    pub judgement: Judgement,
    /// Daily returns from the first position on, and their days.
    pub returns: Vec<f64>,
    pub days: Vec<i32>,
    pub trades: usize,
    /// All costs paid, as a share of the starting capital.
    pub costs_paid: f64,
    /// Profit of each asset, as a share of the starting capital.
    pub profit: Vec<(String, f64)>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Experiment {
    pub schema: u32,
    pub id: String,
    /// When it was run, as given by the caller. The engine does not read the clock.
    pub created: String,
    pub engine: String,
    pub name: String,
    pub dataset: DatasetRecord,
    pub source: String,
    pub seed: u32,
    /// Attempts counted against this result, including earlier ones on the same data.
    pub attempts: usize,
    /// Attempts made before this experiment started.
    pub earlier: usize,
    pub search: Option<SearchRecord>,
    pub result: Outcome,
    /// Fingerprint of the result, to compare a rerun with.
    pub result_hash: String,
}

/// What an experiment needs besides the strategy.
#[derive(Clone, Copy)]
pub struct Setting<'a> {
    pub panel: &'a Panel,
    pub origin: &'a Origin,
    pub seed: u32,
    pub earlier: usize,
    pub created: &'a str,
}

/// Judge one strategy and record it.
pub fn test(setting: Setting, source: &str) -> Result<Experiment> {
    record(setting, source, None)
}

/// Run a search, then judge its best candidate against every attempt that was made.
pub fn search(setting: Setting, options: SearchOptions) -> Result<Experiment> {
    let found = run_search(setting.panel, options)?;
    finish_search(setting, &found, 0)
}

/// Judge one of the finalists of a finished search.
pub fn finish_search(setting: Setting, found: &Search, choice: usize) -> Result<Experiment> {
    let finalists = found.finalists();
    let chosen = finalists.get(choice).ok_or_else(|| {
        Error::new("The search found no strategy that trades. Try a larger budget.")
    })?;
    record(setting, &trial_source(chosen, &found.options.spec), Some((found, chosen.id)))
}

fn record(s: Setting, source: &str, found: Option<(&Search, usize)>) -> Result<Experiment> {
    let program = compile_or_explain(source, &s.panel.schema())?;
    let options = JudgeOptions {
        trials: s.earlier + found.map_or(1, |f| f.0.trials.len()),
        history: found.map(|f| &f.0.history),
        locked: found.map(|f| f.0.locked),
        seed: s.seed,
        quick: false,
    };
    let (judgement, backtest) = judge(&program, s.panel, &options)?;
    let start = judgement.range.start;
    let traded = program.universe(s.panel)?;
    let result = Outcome {
        returns: backtest.returns[start..].to_vec(),
        days: s.panel.days[start..].to_vec(),
        trades: backtest.trades.len(),
        costs_paid: backtest.ledger.costs / crate::backtest::costs::CAPITAL,
        profit: traded
            .assets
            .iter()
            .zip(&backtest.ledger.profit)
            .map(|(a, p)| (a.symbol.clone(), p / crate::backtest::costs::CAPITAL))
            .collect(),
        judgement,
    };
    let hash = s.panel.hash();
    let search = found.map(|(f, chosen)| SearchRecord {
        options: f.options.clone(),
        discarded: f.discarded,
        trials: f.trials.clone(),
        chosen,
    });
    let settings = search.as_ref().map(|r| (&r.options, r.chosen));
    let identity = (ENGINE_VERSION, &hash, source, s.seed, s.earlier, settings);
    Ok(Experiment {
        schema: 1,
        id: digest(&identity)[..12].to_string(),
        created: s.created.into(),
        engine: ENGINE_VERSION.into(),
        name: program.ast.name.clone(),
        dataset: DatasetRecord {
            origin: s.origin.clone(),
            name: s.panel.name.clone(),
            hash,
            assets: s.panel.assets.len(),
            notes: s.panel.notes.clone(),
            columns: s.panel.schema(),
        },
        source: source.into(),
        seed: s.seed,
        attempts: result.judgement.trials,
        earlier: s.earlier,
        search,
        result_hash: digest(&result),
        result,
    })
}

/// SHA-256 of a value written as JSON. Equal digests mean that every number is identical.
fn digest(value: &impl Serialize) -> String {
    hex(&Sha256::digest(serde_json::to_vec(value).expect("plain data")))
}

#[derive(Clone, Debug, Serialize)]
pub struct Rerun {
    pub same: bool,
    /// Why the comparison is not exact, if it is not.
    pub reasons: Vec<&'static str>,
}

/// Repeat an experiment and compare every number.
pub fn rerun(old: &Experiment, panel: &Panel) -> Result<Rerun> {
    let setting = Setting {
        panel,
        origin: &old.dataset.origin,
        seed: old.seed,
        earlier: old.earlier,
        created: &old.created,
    };
    let new = match &old.search {
        None => test(setting, &old.source)?,
        Some(s) => {
            let found = run_search(panel, s.options.clone())?;
            // The judged attempt may have been any of the finalists.
            let choice = found.finalists().iter().position(|t| t.id == s.chosen);
            finish_search(setting, &found, choice.unwrap_or(0))?
        }
    };
    let mut reasons = vec![];
    if new.dataset.hash != old.dataset.hash {
        reasons.push("The data has changed.");
    }
    if new.engine != old.engine {
        reasons.push("The engine version has changed.");
    }
    if new.result_hash != old.result_hash {
        reasons.push("The results differ.");
    }
    Ok(Rerun { same: new.result_hash == old.result_hash, reasons })
}

/// Read an experiment from a file, and explain if it is something else.
pub fn read(json: &str) -> Result<Experiment> {
    let e: Experiment = serde_json::from_str(json)
        .map_err(|e| Error::new(format!("This is not an Edge experiment: {e}.")))?;
    if e.schema != 1 {
        return Err(Error::new("This experiment comes from a newer version of Edge."));
    }
    if !valid_id(&e.id) {
        return Err(Error::new("This experiment has a damaged id."));
    }
    Ok(e)
}

/// Ids become file names, so nothing but the expected form is accepted.
pub fn valid_id(id: &str) -> bool {
    id.len() == 12 && id.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

/// The parts of an experiment that matter for counting attempts.
#[derive(Clone, Debug, Deserialize)]
pub struct Attempt<'a> {
    /// Fingerprint of the dataset.
    pub hash: &'a str,
    #[serde(borrow)]
    pub source: std::borrow::Cow<'a, str>,
    /// Number of strategies tried, for a search.
    pub trials: Option<usize>,
}

impl<'a> From<&'a Experiment> for Attempt<'a> {
    fn from(e: &'a Experiment) -> Attempt<'a> {
        Attempt {
            hash: &e.dataset.hash,
            source: e.source.as_str().into(),
            trials: e.search.as_ref().map(|s| s.trials.len()),
        }
    }
}

/// Attempts already made on a dataset. Each one makes the next result less convincing. Testing
/// the same strategy twice is one attempt.
pub fn attempts_on<'a>(
    made: impl IntoIterator<Item = impl Into<Attempt<'a>>>,
    hash: &str,
) -> usize {
    let mut seen = std::collections::HashSet::new();
    made.into_iter()
        .map(Into::into)
        .filter(|a| a.hash == hash)
        .map(|a| a.trials.unwrap_or_else(|| usize::from(seen.insert(a.source))))
        .sum()
}
