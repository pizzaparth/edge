//! Every function in the language, with the help text shown in the editor.

use serde::Serialize;

#[derive(Clone, Copy, Debug, Serialize)]
pub struct Function {
    pub name: &'static str,
    pub usage: &'static str,
    pub help: &'static str,
    pub group: &'static str,
}

const fn f(
    name: &'static str,
    usage: &'static str,
    group: &'static str,
    help: &'static str,
) -> Function {
    Function { name, usage, help, group }
}

pub const FUNCTIONS: [Function; 26] = [
    f("lag", "lag(x, 5)", "time", "The value five days ago."),
    f("delta", "delta(x, 5)", "time", "The change over five days."),
    f(
        "returns",
        "returns(x, 5)",
        "time",
        "The percentage change over five days. The default is one day.",
    ),
    f(
        "mean",
        "mean(x, 20)",
        "time",
        "The average of the last 20 days. Without a window, the average across assets.",
    ),
    f(
        "std",
        "std(x, 20)",
        "time",
        "The standard deviation of the last 20 days. Without a window, across assets.",
    ),
    f("sum", "sum(x, 20)", "time", "The total of the last 20 days."),
    f("ema", "ema(x, 20)", "time", "An average that gives recent days more weight."),
    f("median", "median(x, 20)", "time", "The middle value of the last 20 days."),
    f("highest", "highest(x, 20)", "time", "The largest value of the last 20 days."),
    f("lowest", "lowest(x, 20)", "time", "The smallest value of the last 20 days."),
    f(
        "slope",
        "slope(x, 20)",
        "time",
        "The daily change of a straight line fitted to the last 20 days.",
    ),
    f("corr", "corr(x, y, 60)", "time", "The correlation of two series over 60 days."),
    f("beta", "beta(y, x, 60)", "time", "How much y moves when x moves by one, over 60 days."),
    f(
        "rank",
        "rank(x)",
        "assets",
        "Position among all assets today, from 0 to 1. With a window, position among recent days.",
    ),
    f(
        "zscore",
        "zscore(x)",
        "assets",
        "Distance from the average asset, in standard deviations. With a window, distance from the recent average.",
    ),
    f("demean", "demean(x)", "assets", "The value minus the average across assets."),
    f("abs", "abs(x)", "math", "The size without the sign."),
    f("sign", "sign(x)", "math", "Minus one, zero, or one."),
    f("log", "log(x)", "math", "The natural logarithm."),
    f("exp", "exp(x)", "math", "The exponential."),
    f("sqrt", "sqrt(x)", "math", "The square root."),
    f("tanh", "tanh(x)", "math", "Squeezes any number into the range from -1 to 1."),
    f("min", "min(x, y)", "math", "The smaller of two values."),
    f("max", "max(x, y)", "math", "The larger of two values."),
    f("clip", "clip(x, -3, 3)", "math", "Limits a value to a range."),
    f("if", "if(test, x, y)", "math", "x where the test is true, and y elsewhere."),
];

pub fn find(name: &str) -> Option<&'static Function> {
    FUNCTIONS.iter().find(|f| f.name == name)
}
