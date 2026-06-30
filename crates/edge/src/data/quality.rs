//! A plain summary of how complete and trustworthy a dataset is.

use serde::Serialize;

use super::build::Issue;
use super::calendar::{Calendar, match_calendar};
use super::date;
use super::panel::{Class, Panel};

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Quality {
    pub from: String,
    pub to: String,
    pub days: usize,
    pub calendar: Calendar,
    pub missing_sessions: usize,
    pub assets: Vec<AssetQuality>,
    pub issues: Vec<Issue>,
    pub delisted: usize,
    /// Set when failed companies seem to be missing.
    pub survivorship: Option<String>,
    pub notes: Vec<String>,
}

#[derive(Clone, Debug, Serialize)]
pub struct AssetQuality {
    pub symbol: String,
    pub name: String,
    pub class: Class,
    pub first: String,
    pub last: String,
    /// Share of days with a price.
    pub coverage: f64,
    pub delisted: bool,
}

/// A warning if many companies over many years contain no failure.
pub fn survivorship(panel: &Panel) -> Option<String> {
    let years = f64::from(panel.days[panel.days.len() - 1] - panel.days[0]) / 365.25;
    let companies =
        panel.assets.iter().filter(|a| matches!(a.class, Class::Equity | Class::Other)).count();
    let suspicious = panel.delisted.iter().all(|d| *d < 0) && companies >= 10 && years >= 5.0;
    suspicious.then(|| {
        format!(
            "None of these {companies} assets stopped trading in {years:.0} years. Failed companies are probably missing, which makes results look better than they were. If these are not companies, give them another class, such as fx or rates."
        )
    })
}

pub fn inspect(panel: &Panel, issues: &[Issue]) -> Quality {
    let found = match_calendar(&panel.days);
    let assets = panel
        .assets
        .iter()
        .enumerate()
        .map(|(a, asset)| {
            let close = panel.prices(a);
            let day = |i: Option<usize>| i.map_or(String::new(), |i| date::format(panel.days[i]));
            AssetQuality {
                symbol: asset.symbol.clone(),
                name: asset.name.clone(),
                class: asset.class,
                first: day(close.iter().position(|v| !v.is_nan())),
                last: day(close.iter().rposition(|v| !v.is_nan())),
                coverage: close.iter().filter(|v| !v.is_nan()).count() as f64 / close.len() as f64,
                delisted: panel.delisted[a] >= 0,
            }
        })
        .collect();
    Quality {
        from: date::format(panel.days[0]),
        to: date::format(panel.days[panel.days.len() - 1]),
        days: panel.days.len(),
        calendar: found.calendar,
        missing_sessions: found.missing.len(),
        assets,
        issues: issues.to_vec(),
        delisted: panel.delisted.iter().filter(|d| **d >= 0).count(),
        survivorship: survivorship(panel),
        notes: panel.notes.clone(),
    }
}
