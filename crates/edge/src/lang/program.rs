//! Compiles source code into a program that can run on a dataset.

use super::ast::Strategy;
use super::check::Checker;
use super::diagnostic::{Diagnostic, Problem, Severity};
use super::ir::{self, Node};
use super::parser::parse;
use super::vm::{self, Cache};
use super::wasm;
use crate::data::build::unit_of;
use crate::data::{Class, Panel, Unit};
use crate::{Error, Result};

pub type Schema = Vec<(String, Unit)>;

#[derive(Clone, Debug)]
pub struct Program {
    pub ast: Strategy,
    /// The last node is the signal.
    pub nodes: Vec<Node>,
    /// Names of the columns the program was compiled for.
    pub columns: Vec<String>,
    /// Days of history needed before the first signal.
    pub warmup: usize,
    /// Operations written, before any were simplified or shared.
    pub written: usize,
}

/// The columns of ordinary market data.
pub fn market_schema() -> Schema {
    ["open", "high", "low", "close", "volume"].map(|c| (c.to_string(), unit_of(c))).to_vec()
}

/// Compile, and report every problem found.
pub fn compile(source: &str, schema: &[(String, Unit)]) -> (Option<Program>, Vec<Diagnostic>) {
    let (program, issues) = match parse(source) {
        Ok(ast) => lower(ast, schema),
        Err(problem) => (None, vec![(problem, Severity::Error)]),
    };
    let mut out: Vec<Diagnostic> =
        issues.into_iter().map(|(p, s)| Diagnostic::new(source, p, s)).collect();
    out.sort_by_key(|d| d.start);
    (program, out)
}

/// Compile a tree directly. The search builds trees, not text.
pub fn compile_ast(ast: Strategy, schema: &[(String, Unit)]) -> Option<Program> {
    lower(ast, schema).0
}

fn lower(ast: Strategy, schema: &[(String, Unit)]) -> (Option<Program>, Vec<(Problem, Severity)>) {
    let mut checker = Checker::new(schema);
    let Some(root) = checker.strategy(&ast) else { return (None, checker.issues) };
    let nodes = checker.graph.prune(root);
    let program = Program {
        ast,
        warmup: ir::warmup(&nodes),
        nodes,
        columns: schema.iter().map(|c| c.0.clone()).collect(),
        written: checker.graph.requested,
    };
    (Some(program), checker.issues)
}

/// Compile, or fail with the first error in one sentence.
pub fn compile_or_explain(source: &str, schema: &[(String, Unit)]) -> Result<Program> {
    let (program, diagnostics) = compile(source, schema);
    program.ok_or_else(|| {
        let d = diagnostics
            .iter()
            .find(|d| d.severity == Severity::Error)
            .expect("a failed compilation has an error");
        let hint = d.hint.as_ref().map(|h| format!(" {h}")).unwrap_or_default();
        Error::new(format!("Line {}: {}{hint}", d.line, d.message))
    })
}

impl Program {
    /// Operations left after optimisation.
    pub fn operations(&self) -> usize {
        use ir::Op;
        self.nodes.iter().filter(|n| !matches!(n.op, Op::Const(_) | Op::Field(_))).count()
    }

    pub fn listing(&self) -> Vec<String> {
        ir::listing(&self.nodes, &self.columns)
    }

    /// The part of a panel that the strategy asks for.
    pub fn universe(&self, panel: &Panel) -> Result<Panel> {
        let wanted = &self.ast.universe;
        if wanted.is_empty() {
            return Ok(panel.clone());
        }
        let chosen = panel.select(|a| wanted.contains(&a.class));
        if chosen.assets.is_empty() {
            let names: Vec<&str> = wanted.iter().copied().map(Class::name).collect();
            let names = names.join(" or ");
            return Err(Error::new(format!("This dataset has no assets of class {names}.")));
        }
        Ok(chosen)
    }

    /// Signal for every asset and day. The panel must already be limited to the universe. Days
    /// before the end of the warm-up are always missing.
    pub fn evaluate(&self, panel: &Panel) -> Vec<f64> {
        self.evaluate_with(panel, &mut Cache::new(64))
    }

    /// The same, reusing results from earlier programs on the same panel.
    pub fn evaluate_with(&self, panel: &Panel, cache: &mut Cache) -> Vec<f64> {
        let mut out = vm::run(&self.nodes, panel, &self.positions(panel), cache);
        self.silence_warmup(&mut out, panel.days.len());
        out
    }

    /// Where the panel keeps each column of the program.
    pub fn positions(&self, panel: &Panel) -> Vec<usize> {
        self.columns
            .iter()
            .map(|name| panel.columns.iter().position(|c| c.name == *name).unwrap_or(usize::MAX))
            .collect()
    }

    pub fn silence_warmup(&self, signal: &mut [f64], days: usize) {
        for row in signal.chunks_exact_mut(days) {
            row[..self.warmup.min(days)].fill(f64::NAN);
        }
    }

    pub fn to_wasm(&self, panel: &Panel) -> wasm::Module {
        wasm::compile(&self.nodes, panel.assets.len(), panel.days.len())
    }
}
