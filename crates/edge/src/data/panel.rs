//! The shared data format: one array per column, laid out asset by asset.

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use super::build::Rules;
use crate::Market;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Class {
    Equity,
    Fx,
    Rates,
    Commodity,
    Crypto,
    Other,
}

impl Class {
    pub const ALL: [Class; 6] =
        [Class::Equity, Class::Fx, Class::Rates, Class::Commodity, Class::Crypto, Class::Other];

    pub fn name(self) -> &'static str {
        match self {
            Class::Equity => "equity",
            Class::Fx => "fx",
            Class::Rates => "rates",
            Class::Commodity => "commodity",
            Class::Crypto => "crypto",
            Class::Other => "other",
        }
    }

    pub fn parse(text: &str) -> Option<Class> {
        Class::ALL.into_iter().find(|c| c.name() == text)
    }
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Asset {
    pub symbol: String,
    pub name: String,
    pub class: Class,
}

/// What a column measures. The strategy language uses this to catch meaningless arithmetic.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Unit {
    Price,
    Volume,
    Number,
}

#[derive(Clone, Debug)]
pub struct Column {
    pub name: String,
    pub unit: Unit,
    /// Values adjusted for splits and dividends.
    pub data: Vec<f64>,
    /// Values as they were quoted, when they differ.
    pub quoted: Option<Vec<f64>>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum ActionKind {
    /// New shares per old share.
    Split,
    /// Cash per share.
    Dividend,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
pub struct Action {
    pub asset: usize,
    /// First day, as an index, on which the action applies.
    pub day: usize,
    pub kind: ActionKind,
    pub value: f64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Source {
    Macro,
    Simulated,
    Import,
}

#[derive(Clone, Debug)]
pub struct Panel {
    pub name: String,
    pub source: Source,
    /// How the observations were cleaned.
    pub rules: Rules,
    /// Days since 1970-01-01, increasing.
    pub days: Vec<i32>,
    pub assets: Vec<Asset>,
    pub columns: Vec<Column>,
    /// 1 where a price was really observed. Orders cannot fill on a repeated price.
    pub fresh: Vec<u8>,
    /// Index of the last day of each asset that stopped trading, and -1 for the others.
    pub delisted: Vec<i32>,
    pub actions: Vec<Action>,
    /// Anything a reader of the results should know.
    pub notes: Vec<String>,
}

impl Panel {
    pub fn column(&self, name: &str) -> Option<&[f64]> {
        self.columns.iter().find(|c| c.name == name).map(|c| c.data.as_slice())
    }

    /// Every dataset has closing prices.
    pub fn close(&self) -> &[f64] {
        self.column("close").expect("a close column")
    }

    /// Closing prices of one asset.
    pub fn prices(&self, asset: usize) -> &[f64] {
        let t = self.days.len();
        &self.close()[asset * t..(asset + 1) * t]
    }

    /// Daily returns of each asset. A gap in prices gives a missing return, never a jump.
    pub fn returns(&self) -> Vec<Vec<f64>> {
        (0..self.assets.len()).map(|a| returns_of(self.prices(a))).collect()
    }

    /// Name and unit of each column.
    pub fn schema(&self) -> Vec<(String, Unit)> {
        self.columns.iter().map(|c| (c.name.clone(), c.unit)).collect()
    }

    /// Adjusted prices, for signals and for the fast simulator.
    pub fn market(&self) -> Market<'_> {
        self.view(|c| &c.data)
    }

    /// Prices as they traded, for the event-driven backtest.
    pub fn quotes(&self) -> Market<'_> {
        self.view(|c| c.quoted.as_ref().unwrap_or(&c.data))
    }

    fn view<'a>(&'a self, read: impl Fn(&'a Column) -> &'a Vec<f64>) -> Market<'a> {
        let find = |name: &str| self.columns.iter().find(|c| c.name == name);
        let get = |name: &str| find(name).map(|c| read(c).as_slice());
        let quoted =
            |name: &str| find(name).map(|c| c.quoted.as_ref().unwrap_or(&c.data).as_slice());
        Market {
            assets: self.assets.len(),
            days: self.days.len(),
            close: get("close").expect("a close column"),
            open: get("open"),
            traded: quoted("close").zip(quoted("volume")),
            fresh: &self.fresh,
            delisted: &self.delisted,
        }
    }

    /// The part of a panel with some of its assets.
    pub fn select(&self, keep: impl Fn(&Asset) -> bool) -> Panel {
        let t = self.days.len();
        let index: Vec<usize> = (0..self.assets.len()).filter(|&a| keep(&self.assets[a])).collect();
        let rows =
            |data: &[f64]| index.iter().flat_map(|a| &data[a * t..(a + 1) * t]).copied().collect();
        Panel {
            assets: index.iter().map(|&a| self.assets[a].clone()).collect(),
            columns: self.map_columns(rows),
            fresh: index.iter().flat_map(|a| &self.fresh[a * t..(a + 1) * t]).copied().collect(),
            delisted: index.iter().map(|&a| self.delisted[a]).collect(),
            actions: self
                .actions
                .iter()
                .filter_map(|act| {
                    let asset = index.iter().position(|&a| a == act.asset)?;
                    Some(Action { asset, ..*act })
                })
                .collect(),
            ..self.shell(self.days.clone())
        }
    }

    /// The first `to` days. Used to hide the locked part of the data from the search.
    pub fn until(&self, to: usize) -> Panel {
        self.slice(0, to)
    }

    pub fn slice(&self, from: usize, to: usize) -> Panel {
        let t = self.days.len();
        let rows =
            |data: &[f64]| data.chunks_exact(t).flat_map(|row| &row[from..to]).copied().collect();
        Panel {
            assets: self.assets.clone(),
            columns: self.map_columns(rows),
            fresh: self.fresh.chunks_exact(t).flat_map(|row| &row[from..to]).copied().collect(),
            // A failure that has not happened yet must not be visible.
            delisted: self
                .delisted
                .iter()
                .map(|&d| if d >= 0 && (d as usize) < to { d - from as i32 } else { -1 })
                .collect(),
            actions: self
                .actions
                .iter()
                .filter(|a| (from..to).contains(&a.day))
                .map(|a| Action { day: a.day - from, ..*a })
                .collect(),
            ..self.shell(self.days[from..to].to_vec())
        }
    }

    fn map_columns(&self, rows: impl Fn(&[f64]) -> Vec<f64>) -> Vec<Column> {
        self.columns
            .iter()
            .map(|c| Column {
                name: c.name.clone(),
                unit: c.unit,
                data: rows(&c.data),
                quoted: c.quoted.as_deref().map(&rows),
            })
            .collect()
    }

    fn shell(&self, days: Vec<i32>) -> Panel {
        Panel {
            name: self.name.clone(),
            source: self.source,
            rules: self.rules,
            days,
            assets: vec![],
            columns: vec![],
            fresh: vec![],
            delisted: vec![],
            actions: vec![],
            notes: self.notes.clone(),
        }
    }

    /// Fingerprint of everything that can affect a result: calendar, assets, corporate actions,
    /// which prices were real, cleaning rules, and every column with its unit, both adjusted and
    /// as quoted. Only `name` and `notes` are left out, because they are for people.
    pub fn hash(&self) -> String {
        // Naming each field here means that a new one cannot be forgotten: this stops compiling.
        let Panel {
            name: _,
            notes: _,
            source,
            rules,
            days,
            assets,
            columns,
            fresh,
            delisted,
            actions,
        } = self;
        let mut h = Sha256::new();
        // The text carries every length, so no two datasets can give the same stream of bytes.
        let shape: Vec<_> =
            columns.iter().map(|c| (&c.name, c.unit, c.data.len(), c.quoted.is_some())).collect();
        let head = (source, rules, days, assets, delisted, actions, shape);
        let text = serde_json::to_string(&head).expect("plain data");
        h.update(b"edge dataset 2\n");
        h.update((text.len() as u64).to_le_bytes());
        h.update(text);
        h.update(fresh);
        for v in columns.iter().flat_map(|c| c.data.iter().chain(c.quoted.iter().flatten())) {
            // Every missing value must look the same.
            let v = if v.is_nan() { f64::NAN } else { *v };
            h.update(v.to_bits().to_le_bytes());
        }
        hex(&h.finalize())
    }
}

pub fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

pub fn returns_of(prices: &[f64]) -> Vec<f64> {
    let mut out = vec![f64::NAN];
    out.extend(prices.windows(2).map(|w| w[1] / w[0] - 1.0));
    out
}
