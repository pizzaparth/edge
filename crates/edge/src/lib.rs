//! Edge: a research engine for trading strategies.
//!
//! It proposes strategies, tests them on historical data, and then tries to show that the ones
//! that look good are luck. Data is laid out asset by asset: the value of asset `a` on day `d` is
//! at `a * days + d`. Missing values are NaN.

pub mod backtest;
pub mod data;
pub mod discovery;
pub mod lab;
pub mod lang;
pub mod math;
pub mod portfolio;
pub mod validity;

/// A problem that the user can act on, in plain words.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Error(String);

pub type Result<T> = std::result::Result<T, Error>;

impl Error {
    pub fn new(message: impl Into<String>) -> Error {
        Error(message.into())
    }
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for Error {}

impl From<math::linalg::MatrixError> for Error {
    fn from(e: math::linalg::MatrixError) -> Error {
        Error(e.to_string())
    }
}

/// Prices and quotes for a set of assets, as the simulators see them.
#[derive(Clone, Copy)]
pub struct Market<'a> {
    pub assets: usize,
    pub days: usize,
    pub close: &'a [f64],
    /// Orders fill at the open when there is one, and at the close otherwise.
    pub open: Option<&'a [f64]>,
    /// Close and volume as they were quoted. Their product is the money that changed hands, which
    /// adjusted prices would overstate.
    pub traded: Option<(&'a [f64], &'a [f64])>,
    /// 1 where a price was really quoted.
    pub fresh: &'a [u8],
    /// Last trading day of each asset, or a negative number if it never stopped trading.
    pub delisted: &'a [i32],
}

impl Market<'_> {
    /// Has this asset stopped trading before day `d`?
    pub fn gone(&self, asset: usize, d: usize) -> bool {
        let last = self.delisted[asset];
        last >= 0 && d > last as usize
    }
}
