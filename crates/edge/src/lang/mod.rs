//! The strategy language: lexer, parser, checker, optimiser, and two backends.

pub mod ast;
pub mod check;
pub mod diagnostic;
pub mod functions;
pub mod ir;
pub mod kernels;
pub mod lexer;
pub mod parser;
pub mod point;
pub mod print;
pub mod program;
pub mod vm;
pub mod wasm;

pub use ast::{Rebalance, Spec, Strategy, Weights};
pub use diagnostic::Diagnostic;
pub use program::{Program, compile, compile_ast, compile_or_explain};
