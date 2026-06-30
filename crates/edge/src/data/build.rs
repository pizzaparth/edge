//! Turn loose observations into a clean panel: align, check, adjust, and fill short gaps.

use std::collections::{BTreeMap, HashMap, HashSet};

use serde::Serialize;

use super::panel::{Action, ActionKind, Asset, Class, Column, Panel, Source, Unit};
use crate::math::fp::ln;
use crate::{Error, Result};

#[derive(Clone, Debug)]
pub struct AssetInput {
    pub asset: Asset,
    /// Day, and one value for each column. Missing values are NaN.
    pub rows: Vec<(i32, Vec<f64>)>,
    /// Splits and dividends by calendar day.
    pub actions: Vec<(i32, ActionKind, f64)>,
    /// Last calendar day, for assets that stopped trading.
    pub delisted: Option<i32>,
}

impl AssetInput {
    pub fn new(symbol: &str, name: &str, class: Class, rows: Vec<(i32, Vec<f64>)>) -> AssetInput {
        AssetInput {
            asset: Asset { symbol: symbol.into(), name: name.into(), class },
            rows,
            actions: vec![],
            delisted: None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum IssueKind {
    NonPositive,
    Inconsistent,
    Jump,
    Filled,
    Gap,
    Stale,
    Dividend,
}

impl IssueKind {
    pub fn detail(self) -> &'static str {
        match self {
            Self::NonPositive => {
                "Zero or negative prices were treated as missing, because returns are undefined."
            }
            Self::Inconsistent => {
                "The high or low did not contain the open and close, so it was widened."
            }
            Self::Jump => "Very large moves with no recorded split. They were kept, so check them.",
            Self::Filled => "Missing days repeat the last price, and no order can fill on them.",
            Self::Gap => "These days stay empty, and the asset is not traded on them.",
            Self::Stale => "The price did not move for ten days or more.",
            Self::Dividend => "A dividend as large as the price itself was ignored.",
        }
    }
}

#[derive(Clone, Debug, Serialize)]
pub struct Issue {
    pub asset: String,
    pub kind: IssueKind,
    pub count: usize,
}

#[derive(Clone, Debug)]
pub struct Dataset {
    pub panel: Panel,
    pub issues: Vec<Issue>,
}

/// How loose observations became a panel. Part of the fingerprint of a dataset.
#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
pub struct Rules {
    /// Raised when the meaning of any rule in this file changes.
    pub version: u32,
    /// Longest gap, in days of data, that is filled with the last known value.
    pub max_fill: usize,
    /// Leave out days on which fewer than this share of assets have a price.
    pub min_coverage: f64,
}

impl Default for Rules {
    fn default() -> Rules {
        Rules { version: 2, max_fill: 5, min_coverage: 0.25 }
    }
}

pub struct Options {
    pub name: String,
    pub source: Source,
    pub columns: Vec<(String, Unit)>,
    pub rules: Rules,
    pub notes: Vec<String>,
}

impl Options {
    pub fn new(name: &str, source: Source, columns: &[(&str, Unit)]) -> Options {
        Options {
            name: name.into(),
            source,
            columns: columns.iter().map(|(n, u)| (n.to_string(), *u)).collect(),
            rules: Rules::default(),
            notes: vec![],
        }
    }
}

/// Unit of a column with a standard name.
pub fn unit_of(name: &str) -> Unit {
    match name {
        "open" | "high" | "low" | "close" => Unit::Price,
        "volume" => Unit::Volume,
        _ => Unit::Number,
    }
}

pub fn build(inputs: Vec<AssetInput>, options: Options) -> Result<Dataset> {
    if inputs.is_empty() {
        return Err(Error::new("There are no assets to load."));
    }
    let mut count: BTreeMap<i32, usize> = BTreeMap::new();
    for (day, _) in inputs.iter().flat_map(|a| &a.rows) {
        *count.entry(*day).or_default() += 1;
    }
    let enough = inputs.len() as f64 * options.rules.min_coverage;
    let days: Vec<i32> =
        count.into_iter().filter(|(_, c)| *c as f64 >= enough).map(|(d, _)| d).collect();
    if days.len() < 2 {
        return Err(Error::new("There are fewer than two usable days of data."));
    }
    let position: HashMap<i32, usize> = days.iter().enumerate().map(|(i, d)| (*d, i)).collect();
    let t = days.len();
    let mut raw: Vec<Vec<f64>> = vec![vec![f64::NAN; inputs.len() * t]; options.columns.len()];
    let layout = Layout::new(&options.columns)?;
    let mut issues = vec![];
    let mut fresh = vec![0; inputs.len() * t];
    let mut actions: Vec<Action> = vec![];
    let mut delisted = vec![];
    for (a, input) in inputs.iter().enumerate() {
        for (day, values) in &input.rows {
            if let Some(d) = position.get(day) {
                raw.iter_mut().zip(values).for_each(|(c, v)| c[a * t + d] = *v);
            }
        }
        let mut report = |kind, count| {
            if count > 0 {
                issues.push(Issue { asset: input.asset.symbol.clone(), kind, count });
            }
        };
        let span = a * t..(a + 1) * t;
        let (bad, mixed) = check_prices(&mut raw, &layout, span.clone());
        report(IssueKind::NonPositive, bad);
        report(IssueKind::Inconsistent, mixed);
        // An action on a day without data takes effect on the next day that has some.
        let index = |day: i32| days.partition_point(|d| *d < day);
        let mut own: Vec<Action> = input
            .actions
            .iter()
            .map(|&(day, kind, value)| Action { asset: a, day: index(day), kind, value })
            .filter(|x| x.day < t && x.value > 0.0 && x.value.is_finite())
            .filter(|x| x.kind == ActionKind::Dividend || x.value != 1.0)
            .collect();
        own.sort_by_key(|x| x.day);
        let end = input.delisted.map(|day| index(day + 1).saturating_sub(1));
        let last = end.unwrap_or(t - 1);
        own.retain(|x| x.day <= last);
        delisted.push(end.map_or(-1, |d| d as i32));
        for i in span.clone() {
            fresh[i] = u8::from(!raw[layout.close][i].is_nan());
            // Orders fill at the open, so a day that trades must have one.
            if let Some(o) = layout.open
                && raw[o][i].is_nan()
            {
                raw[o][i] = raw[layout.close][i];
            }
        }
        let before = own.len();
        let (filled, gaps) =
            fill_gaps(&mut raw, &layout, span.start, last, options.rules.max_fill, &mut own);
        report(IssueKind::Dividend, before - own.len());
        report(IssueKind::Filled, filled);
        report(IssueKind::Gap, gaps);
        let explained = own.iter().map(|x| x.day).collect();
        let (jumps, stale) = unusual(&raw[layout.close][span], &explained);
        report(IssueKind::Jump, jumps);
        report(IssueKind::Stale, stale);
        actions.extend(own);
    }
    actions.sort_by_key(|x| (x.day, x.asset));
    let adjusted = (!actions.is_empty()).then(|| adjust_forward(&raw, &layout, &actions, t));
    let columns = options
        .columns
        .into_iter()
        .enumerate()
        .map(|(i, (name, unit))| {
            let raw = std::mem::take(&mut raw[i]);
            match &adjusted {
                Some(data) => Column { name, unit, data: data[i].clone(), quoted: Some(raw) },
                None => Column { name, unit, data: raw, quoted: None },
            }
        })
        .collect();
    let panel = Panel {
        name: options.name,
        source: options.source,
        rules: options.rules,
        days,
        assets: inputs.into_iter().map(|i| i.asset).collect(),
        columns,
        fresh,
        delisted,
        actions,
        notes: options.notes,
    };
    Ok(Dataset { panel, issues })
}

/// Where each standard column is.
struct Layout {
    units: Vec<Unit>,
    close: usize,
    open: Option<usize>,
    high: Option<usize>,
    low: Option<usize>,
}

impl Layout {
    fn new(columns: &[(String, Unit)]) -> Result<Layout> {
        let find = |name: &str| columns.iter().position(|c| c.0 == name);
        Ok(Layout {
            units: columns.iter().map(|c| c.1).collect(),
            close: find("close").ok_or_else(|| Error::new("Every dataset needs a close price."))?,
            open: find("open"),
            high: find("high"),
            low: find("low"),
        })
    }
}

/// Counts of prices that are not positive, and of days whose range had to be widened.
fn check_prices(
    raw: &mut [Vec<f64>],
    layout: &Layout,
    span: std::ops::Range<usize>,
) -> (usize, usize) {
    let (mut bad, mut mixed) = (0, 0);
    for i in span {
        for (column, unit) in raw.iter_mut().zip(&layout.units) {
            if *unit == Unit::Price && column[i] <= 0.0 {
                column[i] = f64::NAN;
                bad += 1;
            }
        }
        let close = raw[layout.close][i];
        let open = layout.open.map_or(close, |o| raw[o][i]);
        let slack = 1e-9 * close.abs();
        if let Some(h) = layout.high
            && (raw[h][i] < close - slack || raw[h][i] < open - slack)
        {
            raw[h][i] = raw[h][i].max(close).max(open);
            mixed += 1;
        }
        if let Some(l) = layout.low
            && (raw[l][i] > close + slack || raw[l][i] > open + slack)
        {
            raw[l][i] = raw[l][i].min(close).min(open);
            mixed += 1;
        }
    }
    (bad, mixed)
}

/// Repeat the last value over short gaps. Returns the days filled and the days left empty.
///
/// Whether a gap is short is only known in hindsight, so filling never looks ahead: each missing
/// day repeats the last value, up to the limit, whether or not a price returns.
///
/// A split or dividend during a gap changes what the last price means, so the repeated price
/// follows it. Without that, a holder would seem to gain a fortune until trading resumed. A
/// dividend that is not smaller than the price is a mistake in the data, and is removed.
fn fill_gaps(
    raw: &mut [Vec<f64>],
    layout: &Layout,
    base: usize,
    last: usize,
    max_fill: usize,
    actions: &mut Vec<Action>,
) -> (usize, usize) {
    let (mut filled, mut gaps) = (0, 0);
    let mut previous: Option<(usize, f64)> = None;
    let mut possible = Vec::with_capacity(actions.len());
    let mut waiting = std::mem::take(actions).into_iter().peekable();
    for d in 0..=last {
        while let Some(act) = waiting.next_if(|x| x.day == d) {
            if let Some((_, price)) = &mut previous {
                match act.kind {
                    ActionKind::Split => *price /= act.value,
                    ActionKind::Dividend if act.value < *price => *price -= act.value,
                    ActionKind::Dividend => continue,
                }
            }
            possible.push(act);
        }
        let price = raw[layout.close][base + d];
        if !price.is_nan() {
            previous = Some((d, price));
            continue;
        }
        let Some((seen, price)) = previous else { continue };
        if d - seen > max_fill {
            gaps += 1;
            continue;
        }
        for (column, unit) in raw.iter_mut().zip(&layout.units) {
            column[base + d] = match unit {
                Unit::Price => price,
                Unit::Volume => 0.0,
                Unit::Number => column[base + d - 1],
            };
        }
        filled += 1;
    }
    *actions = possible;
    (filled, gaps)
}

/// Counts of unexplained jumps, and of days in long runs without any movement.
fn unusual(close: &[f64], explained: &HashSet<usize>) -> (usize, usize) {
    let moves: Vec<f64> = close.windows(2).map(|w| ln(w[1] / w[0]).abs()).collect();
    let mut sizes: Vec<f64> = moves.iter().copied().filter(|r| *r > 0.0).collect();
    sizes.sort_by(f64::total_cmp);
    let typical = sizes.get(sizes.len() / 2).copied().unwrap_or(0.0);
    let (mut jumps, mut stale, mut run) = (0, 0, 0);
    for (i, r) in moves.iter().enumerate() {
        if *r > 25.0 * typical && *r > 0.1 && !explained.contains(&(i + 1)) {
            jumps += 1;
        }
        run = if *r == 0.0 { run + 1 } else { 0 };
        stale += usize::from(run >= 10);
    }
    (jumps, stale)
}

/// Adjust prices for splits and dividends, going forward from the first day.
///
/// The usual method scales old prices down after each split, which rewrites history: a price from
/// 2010 then depends on a split in 2020. Scaling later prices up keeps every value on day `d` a
/// function of what was known on day `d`, and gives the same returns.
fn adjust_forward(
    raw: &[Vec<f64>],
    layout: &Layout,
    actions: &[Action],
    t: usize,
) -> Vec<Vec<f64>> {
    let mut out = raw.to_vec();
    for a in 0..raw[0].len() / t {
        let mut own = actions.iter().filter(|x| x.asset == a).peekable();
        if own.peek().is_none() {
            continue;
        }
        let (mut price, mut shares) = (1.0, 1.0);
        // The last price, in the shares of today and without the dividends paid since.
        let mut before = f64::NAN;
        for d in 0..t {
            while let Some(act) = own.next_if(|x| x.day == d) {
                match act.kind {
                    ActionKind::Split => {
                        price *= act.value;
                        shares *= act.value;
                        before /= act.value;
                    }
                    ActionKind::Dividend => {
                        if before > act.value {
                            price *= before / (before - act.value);
                            before -= act.value;
                        }
                    }
                }
            }
            let close = raw[layout.close][a * t + d];
            if !close.is_nan() {
                before = close;
            }
            for (column, unit) in out.iter_mut().zip(&layout.units) {
                match unit {
                    Unit::Price => column[a * t + d] *= price,
                    Unit::Volume => column[a * t + d] /= shares,
                    Unit::Number => {}
                }
            }
        }
    }
    out
}
