//! Runs every check and explains the verdict.

use serde::{Deserialize, Serialize};

use super::leakage;
use super::overfit::{Ability, History, Overfit, overfitting, superior_ability};
use super::robustness::{Neighbour, Regimes, Timing, regimes, sensitivity, wrong_dates};
use super::sharpe::{Deflated, Track, deflated};
use crate::backtest::{Backtest, Metrics, engine, measure, sharpe, simulate, targets};
use crate::data::{Panel, date, quality};
use crate::lang::{Program, Spec};
use crate::portfolio::factors::{Exposure, build_factors, exposure};
use crate::{Error, Result};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Status {
    Pass,
    Warn,
    Fail,
    Skip,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Verdict {
    Survives,
    Inconclusive,
    Rejected,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Check {
    pub id: String,
    pub title: String,
    /// The question the check answers.
    pub question: String,
    pub status: Status,
    /// What was found, in a sentence or two.
    pub finding: String,
    /// Failing a core check rejects the strategy.
    pub core: bool,
}

pub struct JudgeOptions<'a> {
    /// How many strategies were tried in total, including this one.
    pub trials: usize,
    /// Weekly returns of the attempts, when they were kept.
    pub history: Option<&'a History>,
    /// First locked day, as an index. Defaults to the last fifth of the data.
    pub locked: Option<usize>,
    pub seed: u32,
    /// Skips the slower supporting checks. Used by the calibration study.
    pub quick: bool,
}

impl Default for JudgeOptions<'_> {
    fn default() -> Self {
        JudgeOptions { trials: 1, history: None, locked: None, seed: 1, quick: false }
    }
}

/// Days as indexes: first day with a position, first locked day, and end.
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub struct Range {
    pub start: usize,
    pub locked: usize,
    pub end: usize,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub struct CostPoint {
    pub multiple: f64,
    pub sharpe: f64,
}

/// Everything found about a strategy.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Judgement {
    pub verdict: Verdict,
    pub summary: String,
    pub checks: Vec<Check>,
    pub trials: usize,
    pub range: Range,
    pub from: String,
    pub locked: String,
    pub to: String,
    /// Results before the locked period, and in it.
    pub research: Metrics,
    pub later: Metrics,
    pub deflated: Deflated,
    pub overfit: Option<Overfit>,
    pub ability: Option<Ability>,
    pub regimes: Regimes,
    pub neighbours: Vec<Neighbour>,
    pub timing: Option<Timing>,
    pub exposure: Option<Exposure>,
    pub costs: Vec<CostPoint>,
}

/// The last fifth of the data is locked.
pub fn locked_start(panel: &Panel) -> usize {
    panel.days.len() * 4 / 5
}

fn two(v: f64) -> String {
    // Avoids "-0.00".
    if v.abs() < 0.005 { "0.00".into() } else { format!("{v:.2}") }
}

fn percent(v: f64) -> String {
    format!("{:.0}%", v * 100.0)
}

/// A whole number with commas between thousands.
pub fn thousands(n: usize) -> String {
    let digits = n.to_string();
    let mut out = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}

/// Pass, warn, or fail, by whether a value clears a high or a low bar.
fn grade(passes: bool, tolerable: bool) -> Status {
    if passes {
        Status::Pass
    } else if tolerable {
        Status::Warn
    } else {
        Status::Fail
    }
}

struct Checks(Vec<Check>);

impl Checks {
    fn add(&mut self, id: &str, core: bool, title: &str, question: &str, found: (Status, String)) {
        self.0.push(Check {
            id: id.into(),
            title: title.into(),
            question: question.into(),
            status: found.0,
            finding: found.1,
            core,
        });
    }
}

const NEEDS_SEARCH: &str = "This needs the results of at least ten attempts from a search.";

pub fn judge(
    program: &Program,
    dataset: &Panel,
    options: &JudgeOptions,
) -> Result<(Judgement, Backtest)> {
    let JudgeOptions { trials, seed, quick, .. } = *options;
    let panel = program.universe(dataset)?;
    let end = panel.days.len();
    let locked = options.locked.unwrap_or_else(|| locked_start(&panel));
    let spec = program.ast.spec;
    let signal = program.evaluate(&panel);
    let targets = targets::build(&signal, &panel, &spec);
    let backtest = engine::run(&targets, &panel, &spec);
    let start = backtest.start;
    if start + 252 > locked || locked + 60 > end {
        return Err(Error::new(format!(
            "There is too little data after the {}-day warm-up. At least one year before the locked period is needed.",
            program.warmup
        )));
    }
    let (early, late) = (&backtest.returns[start..locked], &backtest.returns[locked..end]);
    let (research, later) = (measure(early), measure(late));
    let mut checks = Checks(vec![]);

    let leak = leakage::detect(|p| program.evaluate(p), &panel, if quick { 1 } else { 4 });
    checks.add(
        "causality",
        true,
        "No view of the future",
        "Does any signal change when later data is hidden?",
        if leak.changed == 0.0 {
            (Status::Pass, format!("Nothing changed when the data was cut at {} different days.", leak.cuts))
        } else {
            let share = percent(leak.changed);
            (Status::Fail, format!("{share} of the signals changed, so the strategy uses data it could not have had."))
        },
    );

    let costs = [0.0, 1.0, 2.0, 4.0].map(|multiple| {
        let s = Spec { cost: spec.cost * multiple, impact: spec.impact * multiple, ..spec };
        let run = simulate::run(&targets, &panel.market(), &s);
        CostPoint { multiple, sharpe: sharpe(&run.net[start..locked]) }
    });
    let [free, once, twice, _] = costs.map(|c| c.sharpe);
    let turnover =
        backtest.turnover[start..locked].iter().sum::<f64>() / early.len() as f64 * 252.0;
    checks.add(
        "costs",
        true,
        "Pays for its trading",
        "Is anything left after costs, and after twice the costs?",
        (
            grade(once > 0.0 && twice > 0.0, once > 0.0),
            format!(
                "Sharpe is {} before costs, {} after, and {} at double cost. It trades {turnover:.0} times its value each year.",
                two(free), two(once), two(twice)
            ),
        ),
    );

    let luck = deflated(early, trials);
    let sure = percent(luck.probability);
    checks.add(
        "luck",
        true,
        "Better than luck",
        "Would the best of this many random strategies look as good?",
        (
            grade(luck.probability >= 0.95, luck.probability >= 0.8),
            if trials > 1 {
                format!(
                    "The best of {} random strategies would reach a Sharpe near {}. This one has {}, which beats luck with {sure} confidence.",
                    thousands(trials), two(luck.hurdle), two(luck.observed)
                )
            } else {
                format!("With a single attempt, a Sharpe of {} beats zero with {sure} confidence.", two(luck.observed))
            },
        ),
    );

    let history = options.history.filter(|h| h.len() >= 10);
    let overfit = history.map(|h| overfitting(h, 252.0 / 5.0));
    let ability = history.map(|h| superior_ability(h, if quick { 200 } else { 400 }, seed));
    checks.add(
        "selection",
        true,
        "The search picks real winners",
        "Do the best attempts in one half of the data stay good in the other half?",
        match &overfit {
            None => (Status::Skip, NEEDS_SEARCH.into()),
            Some(o) => (
                grade(o.probability < 0.2, o.probability < 0.5),
                format!(
                    "The winner fell into the worse half of all attempts in {} of {} splits.",
                    percent(o.probability),
                    o.points.len()
                ),
            ),
        },
    );
    checks.add(
        "multiple",
        false,
        "Holds up against all attempts",
        "Is the best attempt better than zero once every attempt is counted?",
        match &ability {
            None => (Status::Skip, NEEDS_SEARCH.into()),
            Some(a) => (
                grade(a.p < 0.05, a.p < 0.2),
                format!("The superior predictive ability test gives p = {:.3}.", a.p),
            ),
        },
    );

    let kept = research.sharpe > 0.0
        && later.sharpe >= 0.4 * research.sharpe
        && Track::of(late).confidence_above(0.0) >= 0.8;
    checks.add(
        "locked",
        true,
        "Works on locked data",
        "Does it still work on the years that were set aside?",
        (
            grade(later.sharpe > 0.0 && kept, later.sharpe > 0.0),
            format!(
                "From {}, Sharpe is {}, against {} before.",
                date::format(panel.days[locked]),
                two(later.sharpe),
                two(research.sharpe)
            ),
        ),
    );

    let parts = regimes(&backtest.returns, &panel, start, locked);
    let slices: Vec<_> = parts.conditions.iter().chain(&parts.periods).collect();
    let bad: Vec<String> =
        slices.iter().filter(|s| s.sharpe <= 0.0).map(|s| s.name.to_lowercase()).collect();
    let widest = parts.periods.iter().map(|s| s.profit).fold(f64::NEG_INFINITY, f64::max);
    checks.add(
        "regimes",
        false,
        "Works in different markets",
        "Does the profit come from one period or one kind of market?",
        (
            grade(bad.is_empty() && widest < 0.7, bad.len() <= 2),
            if bad.is_empty() {
                format!(
                    "It made money in all {} slices. The best quarter of the data gave {} of the profit.",
                    slices.len(), percent(widest)
                )
            } else {
                format!("It lost money in {} of {} slices: {}.", bad.len(), slices.len(), bad.join(", "))
            },
        ),
    );

    let near = if quick { vec![] } else { sensitivity(&program.ast, &panel, locked) };
    checks.add(
        "settings",
        false,
        "Not tuned to one setting",
        "Does it survive small changes to its numbers?",
        nearby(&near, research.sharpe, quick),
    );

    let timing =
        (!quick).then(|| wrong_dates(&signal, &panel, &spec, free, program.warmup, locked, seed));
    checks.add(
        "timing",
        false,
        "Timing matters",
        "Does the same signal on the wrong dates do worse?",
        match &timing {
            None => (Status::Skip, "Not run.".into()),
            Some(t) => (
                grade(t.p < 0.05, t.p < 0.2),
                format!(
                    "On random wrong dates the typical Sharpe before costs is {}, against {} on the right ones (p = {:.2}).",
                    two(t.typical), two(free), t.p
                ),
            ),
        },
    );

    // A small universe can make two factors identical, and then there is no answer.
    let known = if quick || panel.assets.len() < 3 {
        None
    } else {
        exposure(&backtest.gross[start.max(320)..locked], &build_factors(&panel), start.max(320))
            .ok()
    };
    checks.add(
        "factors",
        false,
        "More than a known effect",
        "Is there return left after common factors are removed?",
        match &known {
            None => (Status::Skip, "Not enough assets to build the factors.".into()),
            Some(x) => (
                grade(x.alpha_t > 2.0, x.alpha_t > 0.0),
                format!(
                    "Known factors explain {} of its moves, mostly \"{}\". The rest earns {:.1}% a year (t = {:.1}).",
                    percent(x.r2), x.strongest().to_lowercase(), x.alpha * 100.0, x.alpha_t
                ),
            ),
        },
    );

    let failures = panel.delisted.iter().filter(|d| **d >= 0).count();
    checks.add(
        "survivorship",
        false,
        "Includes the failures",
        "Does the dataset contain assets that later disappeared?",
        match quality::survivorship(&panel) {
            Some(warning) => (Status::Warn, warning),
            None if failures > 0 => (
                Status::Pass,
                format!("{failures} of {} assets stopped trading and were included.", panel.assets.len()),
            ),
            None => (
                Status::Warn,
                "No asset stopped trading. The list was chosen with hindsight, which can flatter results.".into(),
            ),
        },
    );

    let need = Track::of(early).days_needed();
    let trades = backtest.trades.len();
    let enough = need.is_some_and(|n| n <= early.len() as f64) && trades >= 50;
    checks.add(
        "evidence",
        false,
        "Enough history",
        "Is the record long enough to support the result?",
        (
            grade(enough, true),
            match need {
                Some(n) => format!(
                    "A Sharpe of {} needs {:.1} years to stand out from zero. There are {:.1}, with {} trades.",
                    two(research.sharpe), n / 252.0, early.len() as f64 / 252.0, thousands(trades)
                ),
                None => "No amount of history helps, because the strategy lost money.".into(),
            },
        ),
    );

    let (verdict, summary) = decide(&checks.0);
    let day = |i: usize| date::format(panel.days[i]);
    let judgement = Judgement {
        verdict,
        summary,
        checks: checks.0,
        trials,
        range: Range { start, locked, end },
        from: day(start),
        locked: day(locked),
        to: day(end - 1),
        research,
        later,
        deflated: luck,
        overfit,
        ability,
        regimes: parts,
        neighbours: near,
        timing,
        exposure: known,
        costs: costs.to_vec(),
    };
    Ok((judgement, backtest))
}

fn nearby(near: &[Neighbour], research: f64, quick: bool) -> (Status, String) {
    let Some(worst) = near.iter().min_by(|a, b| a.sharpe.total_cmp(&b.sharpe)) else {
        let why = if quick { "Not run." } else { "The strategy has no numbers to change." };
        return (Status::Skip, why.into());
    };
    let mut sorted: Vec<f64> = near.iter().map(|n| n.sharpe).collect();
    sorted.sort_by(f64::total_cmp);
    let middle = sorted[sorted.len() / 2];
    let share = if research > 0.0 { middle / research } else { 0.0 };
    (
        grade(share >= 0.7 && worst.sharpe > 0.0, share >= 0.4),
        format!(
            "Across {} nearby versions the typical Sharpe is {}. The worst changes {} and gives {}.",
            near.len(),
            two(middle),
            worst.change,
            two(worst.sharpe)
        ),
    )
}

/// Rejected on any core failure. Survives only if the core checks pass and little else is in
/// doubt.
pub fn decide(checks: &[Check]) -> (Verdict, String) {
    let having = |core: bool, status: Status| -> Vec<String> {
        checks
            .iter()
            .filter(|c| c.core == core && c.status == status)
            .map(|c| c.title.to_lowercase())
            .collect()
    };
    let failed = having(true, Status::Fail);
    if !failed.is_empty() {
        let count = if failed.len() == 1 {
            "a core check".into()
        } else {
            format!("{} core checks", failed.len())
        };
        return (Verdict::Rejected, format!("Failed {count}: {}.", failed.join(", ")));
    }
    let mut doubts = having(true, Status::Warn);
    let other = having(false, Status::Fail);
    if !doubts.is_empty() || other.len() >= 2 {
        doubts.extend(other);
        let list = doubts.join(", ");
        return (
            Verdict::Inconclusive,
            format!("Nothing rules it out, but there are doubts: {list}."),
        );
    }
    let summary = match other.first() {
        Some(one) => format!("Every core check passed. One other check failed: {one}."),
        None => "No check could reject it. That is not a promise about the future.".into(),
    };
    (Verdict::Survives, summary)
}
