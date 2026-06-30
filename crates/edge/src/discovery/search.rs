//! Genetic programming over strategies. Every attempt is recorded and counted.

use std::collections::{HashMap, HashSet};

use serde::{Deserialize, Serialize};

use super::grammar::{FAMILIES, Family, Grammar, seed};
use crate::backtest::metrics::weekly;
use crate::backtest::targets::{build_with, daily_returns};
use crate::backtest::{sharpe, simulate};
use crate::data::{Panel, Unit};
use crate::lang::ast::Expr;
use crate::lang::ir::Node;
use crate::lang::vm::Cache;
use crate::lang::{Spec, Strategy, compile_ast, print};
use crate::math::random::Random;
use crate::math::stats::correlation;
use crate::validity::judge::locked_start;
use crate::validity::overfit::History;
use crate::{Error, Result};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct SearchOptions {
    /// Number of different strategies to try.
    pub budget: usize,
    pub population: usize,
    pub seed: u32,
    /// Families to start from. Empty means all of them.
    pub families: Vec<String>,
    pub spec: Spec,
    /// Largest strategy, counted in parts.
    pub max_size: usize,
}

impl SearchOptions {
    /// Options can come from a file, and must not ask for more than a computer can do.
    pub fn check(&self) -> Result<()> {
        if let Some(unknown) = self.families.iter().find(|w| !FAMILIES.iter().any(|f| f.key == **w))
        {
            return Err(Error::new(format!("There is no family called \"{unknown}\".")));
        }
        if !(20..=100_000).contains(&self.budget) {
            return Err(Error::new("A search needs a budget of 20 to 100,000 strategies."));
        }
        if !(4..=10_000).contains(&self.population) || !(1..=200).contains(&self.max_size) {
            return Err(Error::new("The size of this search is outside the allowed range."));
        }
        if !self.spec.valid() {
            return Err(Error::new("A portfolio setting is outside its allowed range."));
        }
        Ok(())
    }
}

impl Default for SearchOptions {
    fn default() -> SearchOptions {
        SearchOptions {
            budget: 1000,
            population: 80,
            seed: 1,
            families: vec![],
            spec: Spec { volatility: Some(0.1), leverage: 4.0, ..Spec::default() },
            max_size: 24,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Trial {
    pub id: usize,
    pub signal: String,
    pub family: String,
    /// Attempts this one was made from.
    pub parents: Vec<usize>,
    pub generation: usize,
    pub size: usize,
    /// Yearly Sharpe ratio on the part used for fitting, and on the part used for choosing.
    pub train: f64,
    pub validation: f64,
    /// Sharpe ratio on both parts together.
    pub sharpe: f64,
    pub turnover: f64,
}

/// Price of each extra part, in units of Sharpe. Long formulas have to earn their length.
const PARSIMONY: f64 = 0.012;

#[derive(Clone)]
struct Member {
    expr: Expr,
    trial: usize,
    fitness: f64,
}

/// A search in progress. Call `step` until it returns false. The caller can show progress or stop
/// at any time.
pub struct Search {
    pub options: SearchOptions,
    /// First locked day. The search never receives data from this day on.
    pub locked: usize,
    pub trials: Vec<Trial>,
    /// Weekly returns of every attempt, in the same order as `trials`.
    pub history: History,
    /// Attempts that did not compile or never traded.
    pub discarded: usize,
    pub generation: usize,
    panel: Panel,
    schema: Vec<(String, Unit)>,
    returns: Vec<f64>,
    cache: Cache,
    grammar: Grammar,
    families: Vec<&'static Family>,
    seen: HashSet<Vec<Node>>,
    pool: Vec<Member>,
    /// Size of the pool when the current generation started.
    parents: usize,
    tried: usize,
    started: usize,
    idle: usize,
    misses: usize,
    /// Evaluation starts after the first year, and the days from `split` on are for choosing.
    begin: usize,
    split: usize,
}

impl Search {
    pub fn new(dataset: &Panel, options: SearchOptions) -> Result<Search> {
        options.check()?;
        let locked = locked_start(dataset);
        let panel = dataset.until(locked);
        let wanted = &options.families;
        if locked < 1000 {
            return Err(Error::new("A search needs at least five years of daily data."));
        }
        let families = FAMILIES
            .iter()
            .filter(|f| wanted.is_empty() || wanted.iter().any(|w| w == f.key))
            .collect();
        let schema = panel.schema();
        let begin = 260.min(locked / 5);
        let arrays = 120_000_000 / (panel.close().len() * 8);
        Ok(Search {
            locked,
            trials: vec![],
            history: History::default(),
            discarded: 0,
            generation: 0,
            returns: daily_returns(panel.close(), locked),
            cache: Cache::new(arrays.max(24)),
            grammar: Grammar::new(Random::new(options.seed), &schema),
            families,
            seen: HashSet::new(),
            pool: vec![],
            parents: 0,
            tried: 0,
            started: 0,
            idle: 0,
            misses: 0,
            begin,
            split: begin + (locked - begin) * 3 / 4,
            options,
            panel,
            schema,
        })
    }

    /// Fraction of the budget used.
    pub fn done(&self) -> bool {
        self.trials.len() >= self.options.budget || self.idle >= 8
    }

    /// The attempt with the best result on the fitting data, allowing for its length.
    pub fn best(&self) -> Option<&Trial> {
        self.trials.iter().reduce(|a, b| if fitness(b) > fitness(a) { b } else { a })
    }

    /// Try about ten more strategies. Returns false when the search is over.
    pub fn step(&mut self) -> bool {
        let goal = self.options.budget.min(self.trials.len() + 10);
        if self.trials.is_empty() {
            for f in self.families.clone() {
                for s in f.seeds {
                    if self.trials.len() < self.options.budget {
                        self.attempt(seed(s), f.key, vec![], 0);
                    }
                }
            }
        }
        while self.trials.len() < goal && !self.done() {
            if self.generation == 0 {
                self.populate();
            } else {
                self.breed();
            }
        }
        !self.done()
    }

    /// Fill the first generation with changed seeds and random strategies.
    fn populate(&mut self) {
        if self.pool.len() >= self.options.population || self.misses >= 4000 {
            self.generation = 1;
            self.parents = self.pool.len();
            self.started = self.trials.len();
            self.idle = if self.pool.is_empty() { 8 } else { 0 };
            return;
        }
        self.misses += 1;
        let f = *self.grammar.rng.pick(&self.families);
        let e = if self.grammar.rng.chance(0.6) {
            let start = seed(self.grammar.rng.pick(f.seeds));
            self.grammar.mutate(&start)
        } else {
            self.grammar.number(3)
        };
        self.attempt(e, f.key, vec![], 0);
    }

    /// Make one attempt from the current generation, or move on to the next one.
    fn breed(&mut self) {
        let population = self.options.population;
        if self.tried >= population * 3 || self.pool.len() >= self.parents + population {
            self.pool = self.survivors();
            self.idle = if self.trials.len() == self.started { self.idle + 1 } else { 0 };
            self.generation += 1;
            self.parents = self.pool.len();
            self.started = self.trials.len();
            self.tried = 0;
            return;
        }
        self.tried += 1;
        let a = self.pick_parent();
        let family = self.trials[a.trial].family.clone();
        let roll = self.grammar.rng.uniform();
        if roll < 0.45 {
            let b = self.pick_parent();
            let e = self.grammar.cross(&a.expr, &b.expr);
            self.attempt(e, &family, vec![a.trial, b.trial], self.generation);
        } else if roll < 0.93 {
            let e = self.grammar.mutate(&a.expr);
            self.attempt(e, &family, vec![a.trial], self.generation);
        } else {
            // New blood stops the population from collapsing onto one idea.
            let e = self.grammar.number(3);
            let f = *self.grammar.rng.pick(&self.families);
            self.attempt(e, f.key, vec![], self.generation);
        }
    }

    /// The fittest of four random members.
    fn pick_parent(&mut self) -> Member {
        let mut winner = self.grammar.rng.below(self.pool.len());
        for _ in 0..3 {
            let rival = self.grammar.rng.below(self.pool.len());
            if self.pool[rival].fitness > self.pool[winner].fitness {
                winner = rival;
            }
        }
        self.pool[winner].clone()
    }

    /// Simulate a strategy and record it, unless it repeats an earlier one.
    fn attempt(&mut self, expr: Expr, family: &str, parents: Vec<usize>, generation: usize) {
        let size = expr.size();
        if size > self.options.max_size {
            return;
        }
        let spec = self.options.spec;
        let program = compile_ast(Strategy::from_signal(expr.clone(), spec), &self.schema);
        let Some(program) = program.filter(|p| p.warmup <= self.locked / 3) else {
            self.discarded += 1;
            return;
        };
        if !self.seen.insert(program.nodes.clone()) {
            return;
        }
        let signal = program.evaluate_with(&self.panel, &mut self.cache);
        let targets = build_with(&signal, &self.panel, &self.returns, &spec);
        let run = simulate::run(&targets, &self.panel.market(), &spec);
        let live = &run.net[self.begin..];
        // Losing half in a day means the strategy found a flaw in the data, not a signal.
        if run.start + 252 > self.split || live.iter().any(|r| r.is_nan() || *r <= -0.5) {
            self.discarded += 1;
            return;
        }
        let trial = Trial {
            id: self.trials.len(),
            signal: print::expression(&expr),
            family: family.into(),
            parents,
            generation,
            size,
            train: sharpe(&run.net[self.begin..self.split]),
            validation: sharpe(&run.net[self.split..]),
            sharpe: sharpe(live),
            turnover: run.turnover.iter().sum::<f64>() / live.len() as f64 * 252.0,
        };
        self.pool.push(Member { expr, trial: trial.id, fitness: fitness(&trial) });
        self.history.push(&weekly(live));
        self.trials.push(trial);
    }

    /// Keep the fittest, but give no family more than a third of the places.
    fn survivors(&self) -> Vec<Member> {
        let limit = self.options.population.div_ceil(3);
        let mut sorted: Vec<&Member> = self.pool.iter().collect();
        sorted.sort_by(|a, b| b.fitness.total_cmp(&a.fitness));
        let mut count: HashMap<&str, usize> = HashMap::new();
        sorted
            .into_iter()
            .filter(|m| {
                let c = count.entry(&self.trials[m.trial].family).or_default();
                *c += 1;
                *c <= limit
            })
            .take(self.options.population)
            .cloned()
            .collect()
    }

    /// The best attempts, ranked by the weaker of their two periods, without near-copies.
    pub fn finalists(&self) -> Vec<&Trial> {
        const LIMIT: usize = 12;
        let score = |t: &Trial| t.train.min(t.validation) - PARSIMONY * t.size as f64;
        let row = |t: &Trial| -> Vec<f64> {
            self.history.row(t.id).iter().map(|v| f64::from(*v)).collect()
        };
        let mut sorted: Vec<&Trial> = self.trials.iter().collect();
        sorted.sort_by(|a, b| score(b).total_cmp(&score(a)));
        let mut out: Vec<(&Trial, Vec<f64>)> = vec![];
        for t in sorted {
            let r = row(t);
            if out.iter().all(|(_, o)| correlation(o, &r).abs() <= 0.8) {
                out.push((t, r));
            }
            if out.len() == LIMIT {
                break;
            }
        }
        out.into_iter().map(|o| o.0).collect()
    }
}

fn fitness(t: &Trial) -> f64 {
    t.train - PARSIMONY * t.size as f64
}

/// Source code for an attempt, ready to open in the editor.
pub fn trial_source(trial: &Trial, spec: &Spec) -> String {
    let family = FAMILIES.iter().find(|f| f.key == trial.family);
    print::strategy(&Strategy {
        name: format!("{} {}", family.map_or("Candidate", |f| f.name), trial.id),
        hypothesis: family.map_or("", |f| f.why).into(),
        ..Strategy::from_signal(seed(&trial.signal), *spec)
    })
}

/// Run a search to the end.
pub fn run(panel: &Panel, options: SearchOptions) -> Result<Search> {
    let mut search = Search::new(panel, options)?;
    while search.step() {}
    Ok(search)
}
