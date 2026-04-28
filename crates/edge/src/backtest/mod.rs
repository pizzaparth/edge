//! Simulation of trading: position sizing, two simulators, and performance statistics.

pub mod costs;
pub mod engine;
pub mod metrics;
pub mod resample;
pub mod simulate;
pub mod targets;

pub use engine::Backtest;
pub use metrics::{Metrics, measure, sharpe};
pub use simulate::Simulation;
pub use targets::Targets;
