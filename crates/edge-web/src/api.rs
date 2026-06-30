//! Requests from the page and their answers.

use std::collections::HashMap;

use edge::backtest::metrics::{cumulative, drawdowns, rolling_sharpe, yearly};
use edge::backtest::resample::{monte_carlo, walk_forward};
use edge::backtest::{measure, simulate, targets};
use edge::data::build::Dataset;
use edge::data::{Class, Panel, csv, quality};
use edge::discovery::grammar::FAMILIES;
use edge::discovery::nested::Nested;
use edge::discovery::relations as rel;
use edge::discovery::search::{Search, SearchOptions};
use edge::discovery::symbolic::SymbolicOptions;
use edge::lab::experiment::{self as lab, Experiment, Origin, Setting, finish_search};
use edge::lab::ledger::{Entry, Past, market_key};
use edge::lab::report::{assumptions, describe, render};
use edge::lang::functions::FUNCTIONS;
use edge::lang::parser::SETTINGS;
use edge::lang::program::market_schema;
use edge::lang::{Program, compile, compile_or_explain};
use edge::math::linalg::{Matrix, dot};
use edge::math::pca::correlation_matrix;
use edge::math::regression::complete_rows;
use edge::math::stationarity::{Trend, adf, kpss};
use edge::math::{process, stats, tails, timeseries};
use edge::portfolio::allocate::{HISTORY, Method, allocate};
use edge::portfolio::covariance::shrunk;
use edge::portfolio::optimize::{Limits, frontier, risk_contributions};
use edge::validity::judge::locked_start;
use edge::validity::robustness::neighbours;
use edge::validity::sharpe::deflated;
use edge::{Error, Result};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::host;

#[derive(Deserialize)]
#[serde(tag = "op", rename_all = "camelCase", rename_all_fields = "camelCase")]
enum Request<'a> {
    /// Load a dataset under a name of the page's choice. `text` is the CSV file.
    Open {
        key: String,
        origin: Origin,
        #[serde(default)]
        text: String,
    },
    /// Prices of one asset, and what kind of series it is.
    Explore {
        key: &'a str,
        asset: usize,
    },
    Relations {
        key: &'a str,
        kind: Relation,
    },
    /// Two assets: their spread, a simple trade on it, and how they fall together.
    Pair {
        key: &'a str,
        a: String,
        b: String,
    },
    Language,
    Compile {
        key: Option<String>,
        source: String,
    },
    /// Run both backends and compare their answers.
    Race {
        key: &'a str,
        source: String,
    },
    /// A fast result while a number is being dragged, without any checks. `attempts` counts the
    /// strategies tried so far, including this one.
    Preview {
        key: &'a str,
        source: String,
        attempts: usize,
    },
    Test {
        key: &'a str,
        source: String,
        seed: u32,
        past: Past,
        created: String,
    },
    SearchStart {
        key: &'a str,
        options: SearchOptions,
    },
    /// Do a little more of the search, and then of its repeats at earlier dates.
    SearchStep {
        key: &'a str,
    },
    SearchFinish {
        key: &'a str,
        seed: u32,
        past: Past,
        created: String,
        choice: usize,
    },
    /// The line that a search leaves in the log when it is stopped before the end.
    SearchStop {
        key: &'a str,
        created: String,
    },
    /// Everything the charts of one result need.
    Series {
        returns: Vec<f64>,
        days: Vec<i32>,
        locked: usize,
        seed: u32,
    },
    WalkForward {
        key: &'a str,
        source: String,
    },
    Allocate {
        series: Vec<Series>,
        drawdown_limit: Option<f64>,
    },
    /// The line that an experiment leaves in the log.
    Entry {
        experiment: Box<Experiment>,
    },
    /// What the log says about one market.
    Past {
        entries: Vec<Entry>,
        market: &'a str,
    },
    /// Check the text of an experiment file.
    Read {
        text: String,
    },
    Report {
        experiment: Box<Experiment>,
    },
    Rerun {
        key: &'a str,
        experiment: Box<Experiment>,
    },
}

#[derive(Deserialize)]
#[serde(rename_all = "lowercase")]
enum Relation {
    Correlation,
    Pairs,
    Leads,
    Features,
    Factors,
    Formula,
}

/// Returns of a strategy or an asset, with the day of each.
#[derive(Deserialize)]
struct Series {
    name: String,
    days: Vec<i32>,
    returns: Vec<f64>,
}

struct Open {
    dataset: Dataset,
    origin: Origin,
}

#[derive(Default)]
pub struct Engine {
    open: HashMap<String, Open>,
    search: Option<Search>,
    /// The same search at earlier points in time, once the main one has finished.
    again: Option<Nested>,
}

fn value(v: impl serde::Serialize) -> Value {
    serde_json::to_value(v).expect("plain data")
}

impl Engine {
    /// Answer with `{"ok": ...}` or `{"error": "..."}`.
    pub fn answer(&mut self, request: &[u8]) -> String {
        let result = serde_json::from_slice(request)
            .map_err(|e| Error::new(format!("The request is not valid: {e}.")))
            .and_then(|r| self.run(r));
        match result {
            Ok(v) => json!({ "ok": v }).to_string(),
            Err(e) => json!({ "error": e.to_string() }).to_string(),
        }
    }

    fn get(&self, key: &str) -> Result<&Open> {
        self.open.get(key).ok_or_else(|| Error::new("This dataset is not open."))
    }

    fn panel(&self, key: &str) -> Result<&Panel> {
        Ok(&self.get(key)?.dataset.panel)
    }

    fn program(&self, key: &str, source: &str) -> Result<(Program, Panel)> {
        let panel = self.panel(key)?;
        let program = compile_or_explain(source, &panel.schema())?;
        let panel = program.universe(panel)?;
        Ok((program, panel))
    }

    fn run(&mut self, request: Request) -> Result<Value> {
        Ok(match request {
            Request::Open { key, origin, text } => {
                let dataset = match &origin {
                    Origin::Import { name } => csv::import(&text, name)?,
                    other => other.open(&text)?,
                };
                let p = &dataset.panel;
                let answer = json!({
                    "name": p.name,
                    "hash": p.hash(),
                    "market": market_key(&origin, p),
                    "days": p.days,
                    "locked": locked_start(p),
                    "columns": p.columns.iter().map(|c| &c.name).collect::<Vec<_>>(),
                    "quality": quality::inspect(p, &dataset.issues),
                    "issueText": dataset.issues.iter().map(|i| i.kind.detail()).collect::<Vec<_>>(),
                });
                self.open.insert(key, Open { dataset, origin });
                answer
            }
            Request::Explore { key, asset } => explore(self.panel(key)?, asset)?,
            Request::Relations { key, kind } => {
                let p = self.panel(key)?;
                // Scans suggest strategies, so they must not see the locked data either.
                let to = locked_start(p);
                match kind {
                    Relation::Correlation => {
                        let returns = p.returns();
                        let rows: Vec<&[f64]> = returns.iter().map(|r| &r[1..to]).collect();
                        let c = correlation_matrix(&rows);
                        value((0..c.rows).map(|i| c.row(i)).collect::<Vec<_>>())
                    }
                    Relation::Pairs => value(rel::scan_pairs(p, to)),
                    Relation::Leads => {
                        value(rel::lead_lag(p, to).into_iter().take(12).collect::<Vec<_>>())
                    }
                    Relation::Features => value(rel::scan_features(p, to)),
                    Relation::Factors => value(rel::factor_model(p, to)),
                    Relation::Formula => {
                        let options = SymbolicOptions {
                            generations: 12,
                            population: 120,
                            ..Default::default()
                        };
                        value(rel::discover_formula(p, to, options))
                    }
                }
            }
            Request::Pair { key, a, b } => {
                let p = self.panel(key)?;
                // The trade shows a result, so it stops where the locked years begin.
                let trade = rel::trade_pair(&p.until(locked_start(p)), &a, &b)?;
                let at = |s: &str| p.assets.iter().position(|x| x.symbol == s);
                let returns = p.returns();
                let (Some(i), Some(j)) = (at(&a), at(&b)) else {
                    return Err(Error::new("One of these assets is not in the dataset."));
                };
                let rows = complete_rows(&[&returns[i], &returns[j]]);
                json!({
                    "zscore": trade.zscore,
                    "equity": cumulative(&trade.returns),
                    "metrics": trade.metrics,
                    "copulas": tails::fit_copulas(&rows[0], &rows[1]),
                })
            }
            Request::Language => json!({
                "functions": FUNCTIONS.as_slice(),
                "settings": SETTINGS.iter().map(|s| json!({
                    "name": s.name, "usage": s.usage, "choices": s.choices, "help": s.help,
                })).collect::<Vec<_>>(),
                "classes": Class::ALL.map(Class::name),
                "families": FAMILIES.as_slice(),
            }),
            Request::Compile { key, source } => {
                let schema = match &key {
                    Some(k) => self.panel(k)?.schema(),
                    None => market_schema(),
                };
                let (program, diagnostics) = compile(&source, &schema);
                let compiled = program.map(|p| {
                    let size = key.as_ref().and_then(|k| self.panel(k).ok());
                    let days = size.map_or(1, |p| p.days.len());
                    let assets = size.map_or(1, |p| p.assets.len());
                    let module = edge::lang::wasm::compile(&p.nodes, assets, days);
                    let open = schema.iter().any(|c| c.0 == "open");
                    json!({
                        "name": p.ast.name,
                        "hypothesis": p.ast.hypothesis,
                        "words": describe(&p),
                        "assumptions": assumptions(&p.ast.spec, open),
                        "listing": p.listing(),
                        "written": p.written,
                        "operations": p.operations(),
                        "warmup": p.warmup,
                        "wasm": module.stats,
                        "spec": p.ast.spec,
                    })
                });
                json!({ "diagnostics": diagnostics, "program": compiled })
            }
            Request::Race { key, source } => {
                let (program, panel) = self.program(key, &source)?;
                race(&program, &panel)?
            }
            Request::Preview { key, source, attempts } => {
                let (program, panel) = self.program(key, &source)?;
                preview(&program, &panel, attempts)?
            }
            Request::Test { key, source, seed, past, created } => {
                let open = self.get(key)?;
                value(lab::test(setting(open, seed, &past, &created), &source)?)
            }
            Request::SearchStart { key, options } => {
                let search = Search::new(self.panel(key)?, options)?;
                self.search = Some(search);
                self.again = None;
                Value::Null
            }
            Request::SearchStep { key } => {
                let search =
                    self.search.as_mut().ok_or_else(|| Error::new("No search is running."))?;
                let before = search.trials.len();
                let more = match &mut self.again {
                    Some(again) => again.step()?,
                    None => {
                        if !search.step() {
                            let open = self.open.get(key);
                            let open =
                                open.ok_or_else(|| Error::new("This dataset is not open."))?;
                            self.again = Some(Nested::new(&open.dataset.panel, &search.options));
                        }
                        true
                    }
                };
                json!({
                    "more": more,
                    "again": self.again.as_ref().map(Nested::progress),
                    "done": search.trials.len(),
                    "budget": search.options.budget,
                    "generation": search.generation,
                    "best": search.best().map(|b| b.id),
                    "fresh": &search.trials[before..],
                })
            }
            Request::SearchFinish { key, seed, past, created, choice } => {
                let search =
                    self.search.as_ref().ok_or_else(|| Error::new("No search is running."))?;
                let open = self.get(key)?;
                let rolling = self.again.as_ref().and_then(Nested::result);
                let setting = setting(open, seed, &past, &created);
                let e = finish_search(setting, search, rolling.as_ref(), choice)?;
                let finalists: Vec<usize> = search.finalists().iter().map(|t| t.id).collect();
                json!({ "experiment": e, "finalists": finalists })
            }
            Request::SearchStop { key, created } => {
                let search =
                    self.search.as_ref().ok_or_else(|| Error::new("No search is running."))?;
                let open = self.get(key)?;
                let (panel, tried) = (&open.dataset.panel, search.trials.len());
                value(Entry::started(&open.origin, panel, &search.options, tried, &created))
            }
            Request::Series { returns, days, locked, seed } => {
                series(&returns, &days, locked, seed)?
            }
            Request::WalkForward { key, source } => {
                let (program, panel) = self.program(key, &source)?;
                walk(&program, &panel)?
            }
            Request::Allocate { series, drawdown_limit } => combine(&series, drawdown_limit)?,
            Request::Entry { experiment } => value(Entry::of(&experiment)),
            Request::Past { entries, market } => value(Past::of(&entries, market)),
            Request::Read { text } => value(lab::read(&text)?),
            Request::Report { experiment } => json!(render(&experiment)?),
            Request::Rerun { key, experiment } => value(lab::rerun(&experiment, self.panel(key)?)?),
        })
    }
}

fn setting<'a>(open: &'a Open, seed: u32, past: &'a Past, created: &'a str) -> Setting<'a> {
    Setting { panel: &open.dataset.panel, origin: &open.origin, seed, past, created }
}

/// Every `n`th value, always with the last one. Charts do not need thousands of points.
fn thin<T: Copy>(x: &[T], points: usize) -> Vec<T> {
    let step = (x.len() / points).max(1);
    let last = x.len().saturating_sub(1);
    x.iter().enumerate().filter(|(i, _)| i % step == 0 || *i == last).map(|(_, v)| *v).collect()
}

const POINTS: usize = 900;

fn preview(program: &Program, panel: &Panel, attempts: usize) -> Result<Value> {
    let began = host::now();
    let spec = program.ast.spec;
    let t = targets::build(&program.evaluate(panel), panel, &spec);
    let run = simulate::run(&t, &panel.market(), &spec);
    let locked = locked_start(panel);
    if run.start + 252 > locked {
        return Err(Error::new("This strategy trades too late or too rarely to measure."));
    }
    // The locked years stay out of the answer. Only a full test may open them.
    let live = &run.net[run.start..locked];
    Ok(json!({
        "days": thin(&panel.days[run.start..locked], POINTS),
        "equity": thin(&cumulative(live), POINTS),
        "locked": panel.days[locked],
        "research": measure(live),
        "luck": deflated(live, attempts),
        "milliseconds": host::now() - began,
    }))
}

fn race(program: &Program, panel: &Panel) -> Result<Value> {
    // The first run includes starting the module, so take the best of a few.
    let time = |work: &dyn Fn() -> Option<Vec<f64>>| {
        let mut best = f64::INFINITY;
        let mut out = None;
        for _ in 0..8 {
            let began = host::now();
            out = work();
            best = f64::min(best, host::now() - began);
        }
        (best, out)
    };
    let (interpreter, a) = time(&|| Some(program.evaluate(panel)));
    let (compiled, b) = time(&|| host::run_compiled(program, panel));
    let (Some(a), Some(b)) = (a, b) else {
        return Err(Error::new("This browser could not start the compiled strategy."));
    };
    let same =
        a.iter().zip(&b).filter(|(x, y)| x.to_bits() == y.to_bits() || (x.is_nan() && y.is_nan()));
    Ok(json!({
        "values": a.len(),
        "same": same.count(),
        "interpreter": interpreter,
        "compiled": compiled,
        "wasm": program.to_wasm(panel).stats,
    }))
}

fn explore(p: &Panel, asset: usize) -> Result<Value> {
    if asset >= p.assets.len() {
        return Err(Error::new("This asset is not in the dataset."));
    }
    let prices = p.prices(asset);
    let returns = stats::finite(&edge::data::panel::returns_of(prices));
    let logs: Vec<f64> = stats::finite(prices).iter().map(|v| edge::math::fp::ln(*v)).collect();
    if returns.len() < 500 {
        return Err(Error::new("This asset has too little history to describe."));
    }
    let m = stats::moments(&returns);
    let losses: Vec<f64> = returns.iter().map(|r| -r).collect();
    let tail = tails::fit_tail(&losses, 0.95);
    let garch = timeseries::fit_garch(&returns);
    let regimes = timeseries::fit_regimes(&returns);
    let volatility: Vec<f64> = garch.variance.iter().map(|v| (v * 252.0).sqrt()).collect();
    let (edges, counts) = stats::histogram(&returns, 60);
    let squares: Vec<f64> = returns.iter().map(|r| (r - m.mean) * (r - m.mean)).collect();
    let (_, clustered) = timeseries::ljung_box(&squares, 10);
    let (kpss_statistic, kpss_p) = kpss(&logs, None);
    Ok(json!({
        "days": thin(&p.days, POINTS),
        "prices": thin(prices, POINTS),
        "volatility": thin(&volatility, POINTS),
        "calm": 1.0 - stats::mean(&regimes.smoothed),
        "regimes": { "volatilities": regimes.volatilities.map(|v| v * 252f64.sqrt()), "stay": regimes.stay },
        "histogram": { "edges": edges, "counts": counts },
        "autocorrelation": &timeseries::autocorrelation(&returns, 20)[1..],
        "mean": m.mean * 252.0,
        "deviation": m.std * 252f64.sqrt(),
        "skew": m.skew,
        "kurtosis": m.kurtosis,
        "unitRoot": adf(&logs, Trend::Constant, Some(5))?,
        "kpss": { "statistic": kpss_statistic, "p": kpss_p },
        "hurst": timeseries::hurst(&logs),
        "clustering": clustered,
        "garch": garch,
        "diffusion": process::fit_diffusion(&returns),
        "tail": tail,
        "tailRisk": tail.map(|t| t.risk(0.99)),
        "normalRisk": -m.mean + 2.326 * m.std,
    }))
}

fn series(returns: &[f64], days: &[i32], locked: usize, seed: u32) -> Result<Value> {
    if returns.len() != days.len() || locked > returns.len() || locked < 60 {
        return Err(Error::new("This result is damaged."));
    }
    let (edges, counts) = stats::histogram(returns, 60);
    Ok(json!({
        "days": thin(days, POINTS),
        "equity": thin(&cumulative(returns), POINTS),
        "drawdown": thin(&drawdowns(returns), POINTS),
        "rolling": thin(&rolling_sharpe(returns, 252), POINTS),
        "yearly": yearly(returns, days),
        "histogram": { "edges": edges, "counts": counts },
        "monteCarlo": monte_carlo(&returns[..locked], 500, seed),
    }))
}

/// Re-choose the settings every two years from the six years before, and see what they earn next.
/// This is a tool for choosing, so it must not show anything from the locked years.
fn walk(program: &Program, dataset: &Panel) -> Result<Value> {
    let panel = &dataset.until(locked_start(dataset));
    let schema = panel.schema();
    let mut names = vec!["as written".to_string()];
    let mut programs = vec![program.clone()];
    for (change, ast) in neighbours(&program.ast) {
        if let Some(p) = edge::lang::compile_ast(ast, &schema) {
            names.push(change);
            programs.push(p);
        }
    }
    let from = programs.iter().map(|p| p.warmup).max().unwrap_or(0) + 70;
    let variants: Vec<Vec<f64>> = programs
        .iter()
        .map(|p| {
            let t = targets::build(&p.evaluate(panel), panel, &p.ast.spec);
            simulate::run(&t, &panel.market(), &p.ast.spec).net[from.min(panel.days.len())..]
                .to_vec()
        })
        .collect();
    if variants[0].len() < 252 * 9 {
        return Err(Error::new("Walk-forward testing needs about ten years of data."));
    }
    let w = walk_forward(&variants, 252 * 6, 252 * 2, 5);
    let day = |i: usize| panel.days[(from + i).min(panel.days.len() - 1)];
    let folds: Vec<Value> = w
        .folds
        .iter()
        .map(|f| {
            json!({
                "from": day(f.test.0),
                "to": day(f.test.1 - 1),
                "chosen": names[f.chosen],
                "train": f.train_sharpe,
                "test": f.test_sharpe,
            })
        })
        .collect();
    Ok(json!({ "folds": folds, "variants": names.len(), "metrics": measure(&w.returns) }))
}

/// Combine several return series with every method, on the days they all share.
fn combine(series: &[Series], limit: Option<f64>) -> Result<Value> {
    if series.len() < 2 {
        return Err(Error::new("Choose at least two to combine."));
    }
    let maps: Vec<HashMap<i32, f64>> = series
        .iter()
        .map(|s| s.days.iter().copied().zip(s.returns.iter().copied()).collect())
        .collect();
    let days: Vec<i32> =
        series[0].days.iter().copied().filter(|d| maps.iter().all(|m| m.contains_key(d))).collect();
    if days.len() < HISTORY + 252 {
        return Err(Error::new("These need at least two years in common."));
    }
    let rows: Vec<Vec<f64>> = maps
        .iter()
        .map(|m| days.iter().map(|d| Some(m[d]).filter(|v| v.is_finite()).unwrap_or(0.0)).collect())
        .collect();
    let rows: Vec<&[f64]> = rows.iter().map(Vec::as_slice).collect();
    let mut methods = vec![];
    for method in Method::ALL {
        let a = allocate(&rows, method, 0.0002, limit)?;
        let live = &a.returns[HISTORY..];
        methods.push(json!({
            "key": method,
            "name": method.name(),
            "metrics": measure(live),
            "equity": thin(&cumulative(live), POINTS),
            "weights": a.steps.last().map(|s| &s.1),
        }));
    }
    let recent: Vec<&[f64]> = rows.iter().map(|r| &r[r.len() - HISTORY..]).collect();
    let (c, shrinkage) = shrunk(&rows);
    let mean: Vec<f64> = rows.iter().map(|r| stats::mean(r)).collect();
    let yearly = |w: &[f64]| (dot(w, &mean) * 252.0, (dot(w, &c.apply(w)) * 252.0).sqrt());
    let curve: Vec<Value> = frontier(&c, &mean, &Limits::default(), 24)?
        .iter()
        .map(|p| json!({ "mean": p.mean * 252.0, "volatility": p.volatility * 252f64.sqrt() }))
        .collect();
    let single: Vec<(f64, f64)> =
        (0..rows.len()).map(|i| yearly(Matrix::identity(rows.len()).row(i))).collect();
    let correlation = correlation_matrix(&rows);
    let parity = Method::Parity.weights(&recent)?;
    Ok(json!({
        "names": series.iter().map(|s| &s.name).collect::<Vec<_>>(),
        "days": thin(&days[HISTORY..], POINTS),
        "methods": methods,
        "frontier": curve,
        "single": single,
        "shrinkage": shrinkage,
        "correlation": (0..correlation.rows).map(|i| correlation.row(i)).collect::<Vec<_>>(),
        "equalRisk": risk_contributions(&c, &vec![1.0 / rows.len() as f64; rows.len()]),
        "parityRisk": risk_contributions(&shrunk(&recent).0, &parity),
    }))
}
