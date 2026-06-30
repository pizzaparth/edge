//! A log of everything that was tried on a market. Entries are only ever added.
//!
//! The locked years are a fair test once. Each look at them, by any strategy, makes the next look
//! worth less, and removing an experiment from the notebook does not undo what was learned.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

use super::experiment::{Experiment, Origin, digest};
use crate::data::Panel;
use crate::discovery::search::SearchOptions;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    /// A search that was judged.
    Search,
    /// A strategy that a person wrote or changed.
    Test,
    /// A search that was started. It counts even if nobody waited for the end.
    Started,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Entry {
    /// The experiment, or a name for a search without one.
    pub id: String,
    pub created: String,
    pub kind: Kind,
    /// The market, whatever the version of the data.
    pub market: String,
    /// Fingerprint of the exact data.
    pub dataset: String,
    pub name: String,
    /// What was tried. The same thing twice teaches nothing new, so it counts once.
    pub tried: String,
    pub attempts: usize,
    /// The strategy that the locked years were opened for.
    pub opened: Option<String>,
}

fn short(value: &impl Serialize) -> String {
    digest(value)[..16].to_string()
}

/// Two spellings that differ only in the space around them are the same strategy.
pub fn strategy_key(source: &str) -> String {
    short(&source.trim())
}

pub fn search_key(options: &SearchOptions) -> String {
    short(options)
}

/// Name of a market that stays the same when days are added to its data. Otherwise one new day
/// would wipe the record clean.
pub fn market_key(origin: &Origin, panel: &Panel) -> String {
    match origin {
        Origin::Import { .. } => {
            let symbols: BTreeSet<&str> = panel.assets.iter().map(|a| a.symbol.as_str()).collect();
            format!("file:{}", short(&symbols))
        }
        other => origin_key(other),
    }
}

/// The same, for old experiments that did not store it.
fn origin_key(origin: &Origin) -> String {
    match origin {
        Origin::Macro => "macro".into(),
        Origin::Simulated { options } => format!("sim:{}", short(options)),
        Origin::Import { name } => format!("name:{name}"),
    }
}

impl Entry {
    pub fn of(e: &Experiment) -> Entry {
        let source = strategy_key(&e.source);
        let search = e.search.as_ref();
        Entry {
            id: e.id.clone(),
            created: e.created.clone(),
            kind: if search.is_some() { Kind::Search } else { Kind::Test },
            market: if e.dataset.market.is_empty() {
                origin_key(&e.dataset.origin)
            } else {
                e.dataset.market.clone()
            },
            dataset: e.dataset.hash.clone(),
            name: e.name.clone(),
            tried: search.map_or(source.clone(), |s| search_key(&s.options)),
            attempts: search.map_or(1, |s| s.trials.len()),
            opened: Some(source),
        }
    }

    /// To be written before a search shows any result.
    pub fn started(
        origin: &Origin,
        panel: &Panel,
        options: &SearchOptions,
        attempts: usize,
        created: &str,
    ) -> Entry {
        let tried = search_key(options);
        Entry {
            id: format!("search-{tried}"),
            created: created.into(),
            kind: Kind::Started,
            market: market_key(origin, panel),
            dataset: panel.hash(),
            name: "Search".into(),
            tried,
            attempts,
            opened: None,
        }
    }
}

/// What was done to a market before.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Past {
    pub attempts: usize,
    /// Strategies that the locked years were opened for.
    pub opened: Vec<String>,
    /// The attempts, by what was tried.
    #[serde(default)]
    pub tried: BTreeMap<String, usize>,
}

impl Past {
    pub fn of<'a>(entries: impl IntoIterator<Item = &'a Entry>, market: &str) -> Past {
        let mut tried: BTreeMap<String, usize> = BTreeMap::new();
        let mut opened = BTreeSet::new();
        for e in entries.into_iter().filter(|e| e.market == market) {
            let most = tried.entry(e.tried.clone()).or_default();
            *most = e.attempts.max(*most);
            opened.extend(e.opened.clone());
        }
        let attempts = tried.values().fold(0, |s: usize, n| s.saturating_add(*n));
        Past { attempts, opened: opened.into_iter().collect(), tried }
    }

    /// Attempts without those of `key`, for when the same thing is about to be tried again.
    pub fn attempts_besides(&self, key: &str) -> usize {
        self.attempts.saturating_sub(self.tried.get(key).copied().unwrap_or(0))
    }

    /// How many strategies will have opened the locked years, once this one has.
    pub fn openings(&self, source: &str) -> usize {
        let key = strategy_key(source);
        self.opened.iter().filter(|o| **o != key).count() + 1
    }
}
