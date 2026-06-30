//! The `edge` command.

mod server;
mod store;

/// Print a line, and stop quietly when the reader has gone away, as in `edge runs | head -1`.
macro_rules! say {
    ($($part:tt)*) => {
        if writeln!(std::io::stdout(), $($part)*).is_err() {
            std::process::exit(0);
        }
    };
}

use std::fs;
use std::io::{IsTerminal, Write};
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::{SystemTime, UNIX_EPOCH};

use clap::{Args, Parser, Subcommand};
use edge::backtest::sharpe;
use edge::data::build::Dataset;
use edge::data::simulator::{Planted, Simulation};
use edge::data::{csv, date, quality};
use edge::discovery::nested::Nested;
use edge::discovery::relations::{lead_lag, scan_features, scan_pairs, trade_pair};
use edge::discovery::search::{Search, SearchOptions};
use edge::lab::experiment::{self, Experiment, Origin, Setting, finish_search, rerun};
use edge::lab::ledger::{Entry, market_key};
use edge::lab::report::render;
use edge::lang::diagnostic::Severity;
use edge::lang::{Program, compile};
use edge::validity::judge::{locked_start, thousands};
use edge::validity::{Status, Verdict};
use edge::{Error, Result};
use store::Store;

const MACRO: &str = include_str!("../../../data/macro/macro.csv");

/// A research lab for trading strategies that tries to prove them wrong. It never places a trade.
#[derive(Parser)]
#[command(name = "edge", version)]
struct Cli {
    /// Folder where experiments are kept
    #[arg(long, global = true, default_value = "runs")]
    runs: PathBuf,
    #[command(subcommand)]
    command: Command,
}

#[derive(Args)]
struct Input {
    /// macro, sim:SEED, sim:SEED:momentum:0.03, or a CSV file
    #[arg(long, default_value = "macro")]
    data: String,
}

#[derive(Args)]
struct Counting {
    /// Random seed
    #[arg(long, default_value_t = 1)]
    seed: u32,
    /// Attempts made elsewhere, to count against the result
    #[arg(long, default_value_t = 0)]
    attempts: usize,
}

#[derive(Subcommand)]
enum Command {
    /// Look for strategies, and judge the best one
    Search {
        #[command(flatten)]
        data: Input,
        /// Number of strategies to try
        #[arg(long, default_value_t = 1000)]
        budget: usize,
        /// Where to start: momentum, reversal, arbitrage, risk, season
        #[arg(long, value_delimiter = ',')]
        families: Vec<String>,
        #[command(flatten)]
        counting: Counting,
    },
    /// Judge a strategy you wrote
    Test {
        file: PathBuf,
        #[command(flatten)]
        data: Input,
        #[command(flatten)]
        counting: Counting,
    },
    /// Compile a strategy, and show the result
    Check {
        file: PathBuf,
        #[command(flatten)]
        data: Input,
    },
    /// Describe a dataset and its problems
    Data {
        #[command(flatten)]
        data: Input,
    },
    /// Look for pairs that move together
    Pairs {
        #[command(flatten)]
        data: Input,
    },
    /// Look for variables that predict returns
    Scan {
        #[command(flatten)]
        data: Input,
    },
    /// List past experiments, including the failures
    Runs,
    /// List everything that was ever tried, also what was removed or not finished
    Log,
    /// Show one experiment
    Show { id: String },
    /// Write the report of an experiment as one HTML file
    Report {
        id: String,
        #[arg(long)]
        out: Option<PathBuf>,
    },
    /// Repeat an experiment and compare every number
    Rerun {
        id: String,
        /// The CSV file, for experiments on your own data
        #[arg(long)]
        data: Option<String>,
    },
    /// Open the lab in your browser
    Lab {
        #[arg(long, default_value_t = 4310)]
        port: u16,
        /// Folder of the built site [default: the one that came with this program]
        #[arg(long)]
        site: Option<PathBuf>,
    },
}

fn main() -> ExitCode {
    let cli = Cli::parse();
    match run(cli.command, &Store { folder: cli.runs }) {
        Ok(code) => code,
        Err(e) => {
            eprintln!("{e}");
            ExitCode::FAILURE
        }
    }
}

/// Colour text, unless the output goes to a file.
fn paint(code: &str, text: &str) -> String {
    let plain = !std::io::stdout().is_terminal() || std::env::var_os("NO_COLOR").is_some();
    if plain { text.into() } else { format!("\x1b[{code}m{text}\x1b[0m") }
}

/// Avoids "-0.00".
fn tidy(v: f64) -> f64 {
    if v.abs() < 0.005 { 0.0 } else { v }
}

const RED: &str = "31";
const GREEN: &str = "32";
const YELLOW: &str = "33";
const GRAY: &str = "90";
const BOLD: &str = "1";

fn verdict(v: Verdict) -> String {
    match v {
        Verdict::Survives => paint("1;32", "SURVIVES"),
        Verdict::Inconclusive => paint("1;33", "INCONCLUSIVE"),
        Verdict::Rejected => paint("1;31", "REJECTED"),
    }
}

/// The current time, such as 2026-01-31T09:30:00Z.
fn now() -> String {
    let s = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs());
    let (h, m) = (s / 3600 % 24, s / 60 % 60);
    format!("{}T{h:02}:{m:02}:{:02}Z", date::format((s / 86_400) as i32), s % 60)
}

fn open(text: &str) -> Result<(Dataset, Origin)> {
    let mut parts = text.split(':');
    let origin = match parts.next() {
        Some("macro") => Origin::Macro,
        Some("sim") => {
            let number = |t: Option<&str>, usual: &str| -> Result<f64> {
                let t = t.unwrap_or(usual);
                t.parse().map_err(|_| Error::new(format!("\"{t}\" is not a number.")))
            };
            let seed = number(parts.next(), "1")? as u32;
            let signal = match parts.next() {
                None | Some("none") => Planted::None,
                Some("momentum") => Planted::Momentum,
                Some("reversal") => Planted::Reversal,
                Some(_) => {
                    let message = "The planted signal must be none, momentum, or reversal.";
                    return Err(Error::new(message));
                }
            };
            let usual = if signal == Planted::None { "0" } else { "0.03" };
            let strength = number(parts.next(), usual)?;
            let options = Simulation { seed, signal, strength, ..Simulation::default() };
            Origin::Simulated { options }
        }
        _ => {
            let content = fs::read_to_string(text).map_err(|_| {
                Error::new(format!(
                    "There is no dataset or file called \"{text}\". Use macro, sim:1, or a CSV file."
                ))
            })?;
            let path = PathBuf::from(text);
            let name = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
            return Ok((csv::import(&content, &name)?, Origin::Import { name }));
        }
    };
    Ok((origin.open(MACRO)?, origin))
}

fn read_strategy(path: &PathBuf) -> Result<String> {
    fs::read_to_string(path)
        .map_err(|e| Error::new(format!("Cannot read {}: {e}.", path.display())))
}

/// Compile, and print every message with the line it refers to.
fn checked(source: &str, data: &Dataset) -> Option<Program> {
    let (program, diagnostics) = compile(source, &data.panel.schema());
    for d in diagnostics {
        let (tone, word) = match d.severity {
            Severity::Error => (RED, "error"),
            Severity::Warning => (YELLOW, "warning"),
        };
        let line = source.lines().nth(d.line - 1).unwrap_or("");
        let room = line.chars().count().saturating_sub(d.column - 1).max(1);
        let marks = "^".repeat((d.end - d.start).clamp(1, room));
        say!("{}: {}", paint(tone, word), d.message);
        say!("{:4} | {line}\n     | {}{}", d.line, " ".repeat(d.column - 1), paint(tone, &marks));
        if let Some(hint) = d.hint {
            say!("       {hint}");
        }
    }
    program
}

fn show(e: &Experiment) {
    let j = &e.result.judgement;
    say!("\n{}  {}\n\n{}\n", paint(BOLD, &e.name), paint(GRAY, &e.id), e.source.trim());
    say!("{}  {}\n", verdict(j.verdict), j.summary);
    for c in &j.checks {
        let mark = match c.status {
            Status::Pass => paint(GREEN, "pass "),
            Status::Warn => paint(YELLOW, "doubt"),
            Status::Fail => paint(RED, "fail "),
            Status::Skip => paint(GRAY, "  -  "),
        };
        say!("{mark}  {:<34} {}", c.title, paint(GRAY, &c.finding));
    }
    say!("\nAttempts counted: {}", thousands(e.attempts));
}

fn keep(store: &Store, e: &Experiment) -> Result<ExitCode> {
    let folder = store.save(e)?;
    show(e);
    say!("Saved to {}", folder.display());
    Ok(ExitCode::SUCCESS)
}

fn run(command: Command, store: &Store) -> Result<ExitCode> {
    match command {
        Command::Search { data, budget, families, counting } => {
            let (data, origin) = open(&data.data)?;
            let mut past = store.past(&market_key(&origin, &data.panel));
            past.attempts += counting.attempts;
            let options =
                SearchOptions { budget, families, seed: counting.seed, ..SearchOptions::default() };
            let mut search = Search::new(&data.panel, options.clone())?;
            // Written first, because a search that is interrupted has still shown its progress.
            store.log(&Entry::started(&origin, &data.panel, &options, budget, &now()))?;
            let live = std::io::stderr().is_terminal();
            while search.step() {
                if live && let Some(best) = search.best() {
                    let line = format!(
                        "{:5} / {budget}  generation {}  best so far {:.2}, {}",
                        search.trials.len(),
                        search.generation,
                        best.train,
                        best.signal
                    );
                    eprint!("\r\x1b[2K{}", line.chars().take(100).collect::<String>());
                    let _ = std::io::stderr().flush();
                }
            }
            let mut again = Nested::new(&data.panel, &options);
            while again.step()? {
                if live {
                    let (done, all) = again.progress();
                    eprint!(
                        "\r\x1b[2KRepeating the search at earlier dates, {} of {all}",
                        done + 1
                    );
                    let _ = std::io::stderr().flush();
                }
            }
            if live {
                eprint!("\r\x1b[2K");
            }
            let created = now();
            let setting = Setting {
                panel: &data.panel,
                origin: &origin,
                seed: counting.seed,
                past: &past,
                created: &created,
            };
            keep(store, &finish_search(setting, &search, again.result().as_ref(), 0)?)
        }
        Command::Test { file, data, counting } => {
            let source = read_strategy(&file)?;
            let (data, origin) = open(&data.data)?;
            if checked(&source, &data).is_none() {
                return Ok(ExitCode::FAILURE);
            }
            let mut past = store.past(&market_key(&origin, &data.panel));
            past.attempts += counting.attempts;
            let created = now();
            let setting = Setting {
                panel: &data.panel,
                origin: &origin,
                seed: counting.seed,
                past: &past,
                created: &created,
            };
            keep(store, &experiment::test(setting, &source)?)
        }
        Command::Check { file, data } => {
            let source = read_strategy(&file)?;
            let (data, _) = open(&data.data)?;
            let Some(p) = checked(&source, &data) else { return Ok(ExitCode::FAILURE) };
            let stats = p.to_wasm(&data.panel).stats;
            say!("{}\n", p.listing().join("\n"));
            say!("{} operations written, {} after optimisation.", p.written, p.operations());
            let plural = if stats.loops == 1 { "" } else { "s" };
            say!(
                "As WebAssembly, {} run inside {} fused loop{plural}, in {} bytes.",
                stats.fused,
                stats.loops,
                stats.bytes
            );
            say!("Needs {} days of history.", p.warmup);
            Ok(ExitCode::SUCCESS)
        }
        Command::Data { data } => {
            describe(&open(&data.data)?.0);
            Ok(ExitCode::SUCCESS)
        }
        Command::Pairs { data } => {
            let panel = open(&data.data)?.0.panel;
            let locked = locked_start(&panel);
            say!("Pair                 p, adjusted   half-life   Sharpe before the lock");
            for p in scan_pairs(&panel, locked).iter().take(12) {
                let r = trade_pair(&panel, &p.a, &p.b)?.returns;
                say!(
                    "{:<20} {:>11.3} {:>6.0} days   {:>6.2}",
                    format!("{} / {}", p.a, p.b),
                    p.adjusted,
                    p.half_life,
                    tidy(sharpe(&r[252..locked]))
                );
            }
            Ok(ExitCode::SUCCESS)
        }
        Command::Scan { data } => {
            let panel = open(&data.data)?.0.panel;
            let locked = locked_start(&panel);
            say!("Does it predict the next month?   rank correlation   information   p, adjusted");
            for f in scan_features(&panel, locked) {
                let note = if f.nonlinear { "  nonlinear" } else { "" };
                say!(
                    "{:<34} {:>15.3} {:>13.4} {:>13.3}{note}",
                    f.name,
                    f.rank,
                    f.information,
                    f.adjusted
                );
            }
            say!("\nDoes one lead another by a day?   correlation   p, adjusted");
            for l in lead_lag(&panel, locked).iter().take(8) {
                let name = format!("{}, then {}", l.leader, l.follower);
                say!("{name:<34} {:>10.3} {:>13.1e}", l.correlation, l.adjusted);
            }
            Ok(ExitCode::SUCCESS)
        }
        Command::Runs => {
            let all = store.list();
            if all.is_empty() {
                say!("There are no experiments yet. Start with \"edge search\".");
            }
            for e in all {
                let j = &e.result.judgement;
                say!(
                    "{}  {}  {:<30} {:>6.2} {:>6.2}  {}",
                    e.id,
                    e.created.get(..16).unwrap_or("").replace('T', " "),
                    e.name.chars().take(30).collect::<String>(),
                    tidy(j.research.sharpe),
                    tidy(j.later.sharpe),
                    verdict(j.verdict)
                );
            }
            Ok(ExitCode::SUCCESS)
        }
        Command::Log => {
            for e in store.ledger() {
                say!(
                    "{}  {:<22} {:<30} {:>7} {}  {}",
                    e.created.get(..16).unwrap_or("").replace('T', " "),
                    e.market.chars().take(22).collect::<String>(),
                    e.name.chars().take(30).collect::<String>(),
                    thousands(e.attempts),
                    if e.attempts == 1 { "attempt " } else { "attempts" },
                    if e.opened.is_some() { "opened the locked years" } else { "started" }
                );
            }
            Ok(ExitCode::SUCCESS)
        }
        Command::Show { id } => {
            show(&store.find(&id)?);
            Ok(ExitCode::SUCCESS)
        }
        Command::Report { id, out } => {
            let e = store.find(&id)?;
            let out = out.unwrap_or_else(|| PathBuf::from(format!("{}.html", e.id)));
            fs::write(&out, render(&e)?)
                .map_err(|x| Error::new(format!("Cannot write {}: {x}.", out.display())))?;
            say!("Wrote {}", out.display());
            Ok(ExitCode::SUCCESS)
        }
        Command::Rerun { id, data } => {
            let old = store.find(&id)?;
            let data = match data {
                Some(file) => open(&file)?.0,
                None => old.dataset.origin.open(MACRO).map_err(|e| {
                    Error::new(
                        e.to_string().replace("Open it again first.", "Add --data with its path."),
                    )
                })?,
            };
            let result = rerun(&old, &data.panel)?;
            if result.same {
                say!("{}", paint(GREEN, "Every number matches."));
                return Ok(ExitCode::SUCCESS);
            }
            say!("{}", paint(RED, &result.reasons.join(" ")));
            Ok(ExitCode::FAILURE)
        }
        Command::Lab { port, site } => {
            let site = site.unwrap_or_else(built_site);
            if !site.join("index.html").exists() {
                return Err(Error::new("The site has not been built yet. Run \"make lab\"."));
            }
            let server = tiny_http::Server::http(("127.0.0.1", port)).map_err(|e| {
                Error::new(format!("Cannot use port {port}: {e}. Choose another with --port."))
            })?;
            say!("The lab is at http://localhost:{port}/lab/");
            say!("Experiments are kept in {}. Press Ctrl+C to stop.", store.folder.display());
            let store = Store { folder: store.folder.clone() };
            server::Lab { site, store }.serve(&server);
            Ok(ExitCode::SUCCESS)
        }
    }
}

/// A release has the site in a folder next to the program. In the repository, `make lab` builds it.
fn built_site() -> PathBuf {
    let program = std::env::current_exe().and_then(|p| p.canonicalize());
    let beside = program.ok().and_then(|p| Some(p.parent()?.join("site")));
    beside
        .filter(|p| p.join("index.html").exists())
        .unwrap_or_else(|| Path::new(env!("CARGO_MANIFEST_DIR")).join("../../web/dist"))
}

fn describe(data: &Dataset) {
    let q = quality::inspect(&data.panel, &data.issues);
    say!("\n{}\n{} to {}, {} days\n", paint(BOLD, &data.panel.name), q.from, q.to, q.days);
    for a in &q.assets {
        say!(
            "{:<10} {:<26} {:<10} {} to {} {:>7.1}%{}",
            a.symbol,
            a.name,
            a.class.name(),
            a.first,
            a.last,
            a.coverage * 100.0,
            if a.delisted { "  stopped trading" } else { "" }
        );
    }
    if !q.issues.is_empty() {
        say!("\nProblems found");
    }
    for i in &q.issues {
        say!("{:<10} {:>4} days  {}", i.asset, i.count, paint(GRAY, i.kind.detail()));
    }
    if let Some(warning) = &q.survivorship {
        say!("\n{}", paint(YELLOW, warning));
    }
    say!("\n{}", q.notes.join("\n"));
}
