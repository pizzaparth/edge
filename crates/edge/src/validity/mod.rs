//! The referee: every test that could reject a strategy, and the verdict.

pub mod judge;
pub mod leakage;
pub mod overfit;
pub mod robustness;
pub mod rolling;
pub mod sharpe;

pub use judge::{Check, JudgeOptions, Judgement, Status, Verdict, judge};
