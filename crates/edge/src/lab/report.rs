//! A research report in one HTML file, with no links to anything outside it.

use std::fmt::Write;

use super::charts::{Line, bars, escape, line};
use super::experiment::Experiment;
use crate::Result;
use crate::backtest::Metrics;
use crate::backtest::metrics::{cumulative, drawdowns, rolling_sharpe, yearly};
use crate::backtest::resample::monte_carlo;
use crate::lang::{Program, Spec, Weights, compile_or_explain, print};
use crate::validity::judge::thousands;
use crate::validity::{Check, Status, Verdict};

const YEAR: usize = 252;

fn percent(v: f64, places: usize) -> String {
    format!("{:.places$}%", v * 100.0)
}

fn number(v: f64) -> String {
    if v.abs() < 0.005 { "0.00".into() } else { format!("{v:.2}") }
}

/// What the simulation takes for granted.
pub fn assumptions(s: &Spec, open: bool) -> Vec<String> {
    let when = if open { "open" } else { "close" };
    let mut out = vec![
        format!(
            "A signal uses data up to the close. Orders fill at the next {when}, and never on a day without a quoted price."
        ),
        format!("Every trade costs {:.1} basis points of its value.", s.cost * 10_000.0),
        if s.impact > 0.0 {
            format!(
                "Large trades also move the price, by {} times daily volatility times the square root of their share of volume.",
                s.impact
            )
        } else {
            "Trades do not move the price.".into()
        },
        if s.borrow > 0.0 {
            format!("Short positions pay {} a year.", percent(s.borrow, 2))
        } else {
            "Short positions are free to hold and always available.".into()
        },
        "Positions can be any fraction of a share or contract.".into(),
        "Cash earns nothing.".into(),
    ];
    if let Some(v) = s.volatility {
        out.push(format!("Positions are scaled to {} yearly volatility, estimated from the last 63 days, with at most {} times equity invested.", percent(v, 0), s.leverage));
    }
    if let Some(v) = s.max_drawdown {
        out.push(format!(
            "After a fall of {} from the peak, it stays out of the market for 63 days.",
            percent(v, 0)
        ));
    }
    out
}

/// The strategy in plain words.
pub fn describe(p: &Program) -> String {
    let s = &p.ast.spec;
    let mut how = match s.weights {
        Weights::Proportional => "Positions are proportional to it",
        Weights::Rank => "Positions depend only on its order across assets",
        Weights::Equal => "Positions depend only on its sign",
    }
    .to_string();
    if s.neutral {
        how += ", long and short positions balance";
    }
    if s.long_only {
        how += ", nothing is sold short";
    }
    if s.max_weight < s.leverage {
        let _ = write!(how, ", no position is larger than {} of equity", percent(s.max_weight, 0));
    }
    let signal = print::explain(&print::inline(&p.ast));
    let every = print::rebalance(s.rebalance);
    format!("For each asset, the signal is {signal}. {how}. Positions are updated {every}.")
}

/// Failed and doubtful checks, the most serious first.
fn weaknesses(checks: &[Check]) -> Vec<&Check> {
    let mut out: Vec<&Check> =
        checks.iter().filter(|c| matches!(c.status, Status::Fail | Status::Warn)).collect();
    out.sort_by_key(|c| (c.status != Status::Fail, !c.core));
    out
}

pub fn render(e: &Experiment) -> Result<String> {
    let program = compile_or_explain(&e.source, &e.dataset.columns)?;
    let r = &e.result;
    let j = &r.judgement;
    let locked = j.range.locked - j.range.start;
    let mut out = String::with_capacity(80_000);
    let (verdict, class) = match j.verdict {
        Verdict::Survives => ("Survives", "survives"),
        Verdict::Inconclusive => ("Inconclusive", "inconclusive"),
        Verdict::Rejected => ("Rejected", "rejected"),
    };
    let name = escape(&e.name);
    let created = escape(e.created.get(..10).unwrap_or(&e.created));
    let _ = write!(
        out,
        "<!DOCTYPE html>\n<html lang=\"en\">\n<head>\n<meta charset=\"utf-8\">\n<meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">\n<title>{name}: research report</title>\n<style>\n{}</style>\n</head>\n<body>\n<main>\n<h1>{name}</h1>\n<p class=\"soft\">Edge research report. Experiment {}, {created}.</p>\n<div class=\"verdict {class}\"><b>{verdict}</b>{}</div>\n",
        include_str!("report.css"),
        escape(&e.id),
        escape(&j.summary)
    );

    out += "<h2>Hypothesis</h2>\n";
    let why = match program.ast.hypothesis.as_str() {
        "" => "No reason was given for why this should work. That alone is a warning sign.",
        why => why,
    };
    let _ = write!(out, "<p>{}</p>\n<p>{}</p>\n", escape(why), escape(&describe(&program)));
    let _ = writeln!(out, "<pre>{}</pre>", escape(e.source.trim()));

    let attempts = thousands(e.attempts);
    let (s, verb) = if e.attempts == 1 { ("", "counts") } else { ("s", "count") };
    let _ = write!(
        out,
        "<h2>Data and method</h2>\n<p>{}: {} assets, traded from {} to {}. The period from {} was locked. It played no part in choosing the strategy. {}</p>\n",
        escape(&e.dataset.name),
        e.dataset.assets,
        j.from,
        j.to,
        j.locked,
        match j.openings {
            0 | 1 => "It was opened once, for this report.".into(),
            n => format!(
                "It has now been opened for {} strategies, so this result has to be surer.",
                thousands(n)
            ),
        }
    );
    out += &match &e.search {
        Some(s) => format!(
            "<p>The strategy came out of a search over {} candidates by genetic programming. {} more were discarded because they did not trade. The search never received the locked data. The finalists were ranked by the weaker of their results on two consecutive periods.</p>\n",
            thousands(s.trials.len()),
            thousands(s.discarded)
        ),
        None => "<p>The strategy was written by hand.</p>\n".into(),
    };
    let _ = writeln!(
        out,
        "<p>In total, {attempts} attempt{s} on this dataset {verb} against the result.</p>"
    );
    let open = e.dataset.columns.iter().any(|c| c.0 == "open");
    list(&mut out, assumptions(&program.ast.spec, open));

    let chart =
        |label, values: &[f64], days, height, area, locked, format: &dyn Fn(f64) -> String| {
            line(&Line { label, values, days, height, format, area, locked })
        };
    let equity = cumulative(&r.returns);
    let falls = drawdowns(&r.returns);
    let whole = |v: f64| percent(v, 0);
    let _ = write!(
        out,
        "<h2>Results</h2>\n<p>Growth of one unit of capital, after costs.</p>\n{}\n<p>Loss from the previous peak.</p>\n{}\n",
        chart("Growth of one unit of capital", &equity, &r.days, 220.0, false, locked, &number),
        chart("Loss from the previous peak", &falls, &r.days, 150.0, true, locked, &whole)
    );
    out += &results_table(&j.research, &j.later);

    let mc = monte_carlo(&r.returns[..locked], 500, e.seed);
    let _ = write!(
        out,
        "<h2>Statistical significance</h2>\n<p>The research period gives a t statistic of {}. After {attempts} attempt{s}, luck alone would reach a Sharpe ratio near {}. The deflated Sharpe ratio puts the chance that this one is better than luck at {}.</p>\n<p>Replaying the research returns in random blocks {} times gives a 95% range for the Sharpe ratio of {} to {}. One run in twenty had a drawdown worse than {}.</p>\n",
        number(j.research.t),
        number(j.deflated.hurdle),
        whole(j.deflated.probability),
        mc.paths,
        number(mc.sharpe_low),
        number(mc.sharpe_high),
        whole(-mc.drawdown_bad)
    );
    if r.returns.len() > YEAR + 20 {
        let rolling = &rolling_sharpe(&r.returns, YEAR)[YEAR - 1..];
        let _ = write!(
            out,
            "<p>Sharpe ratio over the previous year.</p>\n{}\n",
            chart(
                "Sharpe ratio over the previous year",
                rolling,
                &r.days[YEAR - 1..],
                170.0,
                false,
                locked.saturating_sub(YEAR - 1),
                &|v| format!("{v:.1}")
            )
        );
    }
    let years: Vec<(String, f64)> =
        yearly(&r.returns, &r.days).into_iter().map(|(y, v)| (y.to_string(), v)).collect();
    let _ = write!(
        out,
        "<p>Return by calendar year.</p>\n{}\n",
        bars("Return by calendar year", &years, &|v| percent(v, 1))
    );

    out += "<h2>Checks</h2>\n<p>Failing any core check rejects the strategy.</p>\n<table><tbody>";
    for c in &j.checks {
        let (word, class) = match c.status {
            Status::Pass => ("Pass", "pass"),
            Status::Warn => ("Doubt", "warn"),
            Status::Fail => ("Fail", "fail"),
            Status::Skip => ("Not run", "skip"),
        };
        let support = if c.core { "" } else { " <span class=\"soft\">(supporting)</span>" };
        let _ = write!(
            out,
            "<tr class=\"{class}\"><td class=\"status\">{word}</td><td><strong>{}</strong>{support}<br>{}</td></tr>",
            escape(&c.title),
            escape(&c.finding)
        );
    }
    out += "</tbody></table>\n<h2>Weaknesses</h2>\n";
    let weak = weaknesses(&j.checks);
    if weak.is_empty() {
        out += "<p>No check raised a doubt.</p>\n";
    }
    list(&mut out, weak.iter().map(|c| format!("{}. {}", c.title, c.finding)));

    out += "<h2>Limits of this study</h2>\n";
    let always = [
        "A backtest describes the past. Markets change, and publishing an effect can remove it.",
        "Attempts made outside Edge, or before its records began, are not counted.",
        "This is research software. Nothing here is financial advice.",
    ];
    list(&mut out, e.dataset.notes.iter().cloned().chain(always.map(String::from)));

    let _ = write!(
        out,
        "<h2>Repeat this result</h2>\n<pre>edge rerun {0}</pre>\n<dl>\n<dt>Experiment</dt><dd>{0}</dd>\n<dt>Engine</dt><dd>{1}</dd>\n{5}<dt>Seed</dt><dd>{2}</dd>\n<dt>Data</dt><dd>{3}</dd>\n<dt>Result</dt><dd>{4}</dd>\n</dl>\n</main>\n</body>\n</html>\n",
        escape(&e.id),
        escape(&e.engine),
        e.seed,
        escape(&e.dataset.hash),
        escape(&e.result_hash),
        e.build.as_ref().map_or(String::new(), |b| format!(
            "<dt>Source code</dt><dd>{}</dd>\n<dt>Built with</dt><dd>{}, for {}</dd>\n",
            escape(&b.source),
            escape(&b.compiler),
            escape(&b.target)
        ))
    );
    Ok(out)
}

fn list(out: &mut String, items: impl IntoIterator<Item = String>) {
    let items: String = items.into_iter().map(|i| format!("<li>{}</li>", escape(&i))).collect();
    if !items.is_empty() {
        let _ = writeln!(out, "<ul>{items}</ul>");
    }
}

fn results_table(research: &Metrics, later: &Metrics) -> String {
    type Row = (&'static str, fn(&Metrics) -> String);
    let rows: [Row; 9] = [
        ("Sharpe ratio", |m| number(m.sharpe)),
        ("Growth per year", |m| percent(m.growth, 1)),
        ("Volatility per year", |m| percent(m.volatility, 1)),
        ("Largest drawdown", |m| percent(m.max_drawdown, 1)),
        ("Longest time below a peak", |m| format!("{:.1} years", m.underwater as f64 / 252.0)),
        ("Winning days", |m| percent(m.hit_rate, 1)),
        ("Average loss on the worst 5% of days", |m| percent(m.es95, 2)),
        ("Skew", |m| number(m.skew)),
        ("Kurtosis", |m| format!("{:.1}", m.kurtosis)),
    ];
    let mut out = String::from(
        "<table class=\"numbers\">\n<thead><tr><th scope=\"col\">Measure</th><th scope=\"col\">Research period</th><th scope=\"col\">Locked period</th></tr></thead>\n<tbody>",
    );
    for (name, get) in rows {
        let (a, b) = (get(research), get(later));
        let _ = write!(out, "<tr><th scope=\"row\">{name}</th><td>{a}</td><td>{b}</td></tr>");
    }
    out + "</tbody></table>\n"
}
