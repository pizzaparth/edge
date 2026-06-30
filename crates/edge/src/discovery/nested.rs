//! Repeats a whole search at several points in the past, and trades each winner in the years that
//! followed. This tests the way of searching and not one strategy that came out of it.

use super::grammar::seed;
use super::search::{Search, SearchOptions};
use crate::Result;
use crate::backtest::{sharpe, simulate, targets};
use crate::data::Panel;
use crate::lang::{Strategy, compile_ast};
use crate::validity::judge::locked_start;
use crate::validity::rolling::{Fold, Rolling, fold, periods};

/// Fewest days that a search may learn from.
pub const LEAST: usize = 1000;

pub struct Nested {
    panel: Panel,
    options: SearchOptions,
    periods: Vec<(usize, usize)>,
    search: Option<Search>,
    folds: Vec<Fold>,
    returns: Vec<f64>,
}

impl Nested {
    /// The repeats use the same options, and never see the locked period of the dataset.
    pub fn new(dataset: &Panel, options: &SearchOptions) -> Nested {
        let locked = locked_start(dataset);
        Nested {
            panel: dataset.until(locked),
            options: options.clone(),
            periods: periods(locked, LEAST),
            search: None,
            folds: vec![],
            returns: vec![],
        }
    }

    /// Searches finished, and searches planned.
    pub fn progress(&self) -> (usize, usize) {
        (self.folds.len(), self.periods.len())
    }

    /// Do a little more work. Returns false when there is nothing left to do.
    pub fn step(&mut self) -> Result<bool> {
        let Some(&(cut, stop)) = self.periods.get(self.folds.len()) else { return Ok(false) };
        if self.search.is_none() {
            // A search locks the last fifth of what it gets, which is exactly the test period.
            self.search = Some(Search::new(&self.panel.until(stop), self.options.clone())?);
        }
        let search = self.search.as_mut().expect("just started");
        if search.step() {
            return Ok(true);
        }
        debug_assert_eq!(search.locked, cut);
        let winner = search.finalists().first().map(|t| (t.signal.clone(), t.sharpe));
        let known = self.panel.until(stop);
        let program = winner.as_ref().and_then(|w| {
            let strategy = Strategy::from_signal(seed(&w.0), self.options.spec);
            compile_ast(strategy, &known.schema())
        });
        // A search that finds nothing holds nothing.
        let net = program.map_or(vec![0.0; stop - cut], |p| {
            let t = targets::build(&p.evaluate(&known), &known, &p.ast.spec);
            simulate::run(&t, &known.market(), &p.ast.spec).net[cut..].to_vec()
        });
        let (chosen, train) = winner.unwrap_or(("Nothing".into(), 0.0));
        self.folds.push(fold(&self.panel, cut, stop, chosen, train, sharpe(&net)));
        self.returns.extend(net);
        self.search = None;
        Ok(self.folds.len() < self.periods.len())
    }

    /// The result, or nothing if there is too little data to repeat a search.
    pub fn result(&self) -> Option<Rolling> {
        Rolling::new(self.folds.clone(), &self.returns, true)
    }
}

pub fn run(dataset: &Panel, options: &SearchOptions) -> Result<Option<Rolling>> {
    let mut nested = Nested::new(dataset, options);
    while nested.step()? {}
    Ok(nested.result())
}
