//! Experiments: everything needed to repeat a result, and the result itself.

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use super::ledger::{Past, market_key, search_key, strategy_key};
use crate::data::panel::hex;
use crate::data::simulator::Simulation;
use crate::data::{Panel, Unit, build::Dataset, macros, simulator};
use crate::discovery::nested;
use crate::discovery::search::{Search, SearchOptions, Trial, run as run_search, trial_source};
use crate::lang::compile_or_explain;
use crate::validity::rolling::Rolling;
use crate::validity::{JudgeOptions, Judgement, judge};
use crate::{Error, Result};

pub const ENGINE_VERSION: &str = env!("CARGO_PKG_VERSION");

/// Version of the file format. Files of older versions can still be read.
const SCHEMA: u32 = 2;

/// The code and the settings that an engine was built from.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Build {
    /// SHA-256 of the engine's source code and of the versions of its dependencies. The same code
    /// gives the same value on every system, in the browser too.
    pub source: String,
    /// The git commit, for builds made by CI.
    pub commit: Option<String>,
    pub compiler: String,
    pub target: String,
    pub profile: String,
    /// Processor features that the compiler was allowed to use.
    pub features: String,
}

impl Build {
    pub fn current() -> Build {
        Build {
            source: env!("EDGE_SOURCE").into(),
            commit: option_env!("EDGE_COMMIT").filter(|c| !c.is_empty()).map(String::from),
            compiler: env!("EDGE_COMPILER").into(),
            target: env!("EDGE_TARGET").into(),
            profile: env!("EDGE_PROFILE").into(),
            features: env!("EDGE_FEATURES").into(),
        }
    }
}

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
            Origin::Simulated { options } => {
                options.check()?;
                Ok(simulator::simulate(options))
            }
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
    /// Which market this is, whatever the version of the data. See the ledger.
    #[serde(default)]
    pub market: String,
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
    /// Missing in older files.
    #[serde(default)]
    pub build: Option<Build>,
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
    /// What was tried on this market before.
    pub past: &'a Past,
    pub created: &'a str,
}

/// Judge one strategy and record it.
pub fn test(setting: Setting, source: &str) -> Result<Experiment> {
    let earlier = setting.past.attempts_besides(&strategy_key(source));
    record(setting, source, None, earlier, setting.past.openings(source))
}

/// Run a search, then judge its best candidate against every attempt that was made.
pub fn search(setting: Setting, options: SearchOptions) -> Result<Experiment> {
    let rolling = nested::run(setting.panel, &options)?;
    let found = run_search(setting.panel, options)?;
    finish_search(setting, &found, rolling.as_ref(), 0)
}

/// Judge one of the finalists of a finished search. `rolling` is the same search at earlier points
/// in time.
pub fn finish_search(
    setting: Setting,
    found: &Search,
    rolling: Option<&Rolling>,
    choice: usize,
) -> Result<Experiment> {
    let (source, id) = finalist(found, choice)?;
    let openings = setting.past.openings(&source);
    let earlier = setting.past.attempts_besides(&search_key(&found.options));
    let found = Found { search: found, chosen: id, rolling };
    record(setting, &source, Some(found), earlier, openings)
}

fn finalist(found: &Search, choice: usize) -> Result<(String, usize)> {
    let finalists = found.finalists();
    let chosen = finalists.get(choice).ok_or_else(|| {
        Error::new("The search found no strategy that trades. Try a larger budget.")
    })?;
    Ok((trial_source(chosen, &found.options.spec), chosen.id))
}

struct Found<'a> {
    search: &'a Search,
    chosen: usize,
    rolling: Option<&'a Rolling>,
}

fn record(
    s: Setting,
    source: &str,
    found: Option<Found>,
    earlier: usize,
    openings: usize,
) -> Result<Experiment> {
    let program = compile_or_explain(source, &s.panel.schema())?;
    let options = JudgeOptions {
        trials: earlier.saturating_add(found.as_ref().map_or(1, |f| f.search.trials.len())),
        history: found.as_ref().map(|f| &f.search.history),
        chosen: found.as_ref().map(|f| f.chosen),
        rolling: found.as_ref().and_then(|f| f.rolling),
        openings,
        locked: found.as_ref().map(|f| f.search.locked),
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
    let search = found.map(|f| SearchRecord {
        options: f.search.options.clone(),
        discarded: f.search.discarded,
        trials: f.search.trials.clone(),
        chosen: f.chosen,
    });
    let settings = search.as_ref().map(|r| (&r.options, r.chosen));
    let identity = (ENGINE_VERSION, &hash, source, s.seed, earlier, openings, settings);
    Ok(Experiment {
        schema: SCHEMA,
        id: digest(&identity)[..12].to_string(),
        created: s.created.into(),
        engine: ENGINE_VERSION.into(),
        build: Some(Build::current()),
        name: program.ast.name.clone(),
        dataset: DatasetRecord {
            origin: s.origin.clone(),
            name: s.panel.name.clone(),
            hash,
            market: market_key(s.origin, s.panel),
            assets: s.panel.assets.len(),
            notes: s.panel.notes.clone(),
            columns: s.panel.schema(),
        },
        source: source.into(),
        seed: s.seed,
        attempts: result.judgement.trials,
        earlier,
        search,
        result_hash: digest(&result),
        result,
    })
}

/// SHA-256 of a value written as JSON. Equal digests mean that every number is identical.
pub fn digest(value: &impl Serialize) -> String {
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
    // The counts are those of the day it was made, whatever has been tried since.
    let past = Past::default();
    let setting = Setting {
        panel,
        origin: &old.dataset.origin,
        seed: old.seed,
        past: &past,
        created: &old.created,
    };
    let openings = old.result.judgement.openings;
    let new = match &old.search {
        None => record(setting, &old.source, None, old.earlier, openings)?,
        Some(s) => {
            let rolling = nested::run(panel, &s.options)?;
            let found = run_search(panel, s.options.clone())?;
            // The judged attempt may have been any of the finalists.
            let choice = found.finalists().iter().position(|t| t.id == s.chosen);
            let (source, chosen) = finalist(&found, choice.unwrap_or(0))?;
            let found = Found { search: &found, chosen, rolling: rolling.as_ref() };
            record(setting, &source, Some(found), old.earlier, openings)?
        }
    };
    let mut reasons = vec![];
    if new.dataset.hash != old.dataset.hash {
        reasons.push("The data has changed.");
    }
    if new.engine != old.engine {
        reasons.push("The engine version has changed.");
    } else if old.build.as_ref().is_some_and(|b| b.source != env!("EDGE_SOURCE")) {
        reasons.push("The source code of the engine has changed.");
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
    if !(1..=SCHEMA).contains(&e.schema) {
        return Err(Error::new("This experiment comes from a newer version of Edge."));
    }
    if !valid_id(&e.id) {
        return Err(Error::new("This experiment has a damaged id."));
    }
    check(&e)?;
    Ok(e)
}

/// A file can say anything. Reports, charts, and reruns rely on what is checked here.
fn check(e: &Experiment) -> Result<()> {
    const MOST: usize = 1_000_000_000;
    let r = &e.result;
    let range = &r.judgement.range;
    let sizes = r.returns.len() == r.days.len()
        && (range.start..=100_000).contains(&range.end)
        && range.end - range.start == r.returns.len()
        && (range.start + 60..range.end).contains(&range.locked);
    let dates = r.days.windows(2).all(|w| w[0] < w[1])
        && r.days.iter().all(|d| (-800_000..3_000_000).contains(d));
    let counts = [e.attempts, e.earlier, r.judgement.trials].iter().all(|n| *n <= MOST)
        && (1..=MOST).contains(&r.judgement.openings);
    // An account cannot lose more than everything in a day.
    let returns = r.returns.iter().all(|v| (-1.0..1e6).contains(v));
    if !(sizes && dates && counts && returns && e.source.len() <= 100_000) {
        return Err(Error::new("The results in this experiment are damaged."));
    }
    if let Some(s) = &e.search {
        s.options.check()?;
        let numbered = s.trials.iter().enumerate().all(|(i, t)| t.id == i);
        if !numbered || s.chosen >= s.trials.len() || s.trials.len() > s.options.budget {
            return Err(Error::new("The list of attempts in this experiment is damaged."));
        }
    }
    if let Origin::Simulated { options } = &e.dataset.origin {
        options.check()?;
    }
    Ok(())
}

/// Ids become file names, so nothing but the expected form is accepted.
pub fn valid_id(id: &str) -> bool {
    id.len() == 12 && id.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}
