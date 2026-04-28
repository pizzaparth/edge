//! Functions that computers round differently. `libm` is plain Rust, so these give the same bits
//! on every system and in every browser.

pub use libm::{exp, hypot, log as ln, log1p as ln_1p, log10, pow, sin, tanh};

/// Square, without leaving the rounding to the compiler.
#[inline]
pub fn sq(x: f64) -> f64 {
    x * x
}
