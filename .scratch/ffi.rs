//! The functions that JavaScript and compiled strategies call. Pointers are byte addresses in the
//! linear memory of the module.
//!
//! # Safety
//!
//! Callers pass pointers from `edge_alloc` that cover the stated lengths. The wrapper in
//! `packages/engine/src/core` is the only caller, and it keeps output buffers apart from inputs.
#![allow(clippy::missing_safety_doc)]

use std::alloc::{Layout, alloc, dealloc};
use std::slice::{from_raw_parts, from_raw_parts_mut};

use crate::engine::{Action, Report};
use crate::point::Input;
use crate::simulate::Output;
use crate::{Market, Spec, engine, kernels, overfit, point, resample, simulate, targets};

fn layout(bytes: usize) -> Layout {
    Layout::from_size_align(bytes.max(8), 16).expect("a valid size")
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn edge_alloc(bytes: usize) -> *mut u8 {
    unsafe { alloc(layout(bytes)) }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn edge_free(at: *mut u8, bytes: usize) {
    unsafe { dealloc(at, layout(bytes)) }
}

#[unsafe(no_mangle)]
pub extern "C" fn edge_log(x: f64) -> f64 {
    point::log(x)
}
#[unsafe(no_mangle)]
pub extern "C" fn edge_exp(x: f64) -> f64 {
    x.exp()
}
#[unsafe(no_mangle)]
pub extern "C" fn edge_tanh(x: f64) -> f64 {
    x.tanh()
}
#[unsafe(no_mangle)]
pub extern "C" fn edge_pow(x: f64, y: f64) -> f64 {
    point::power(x, y)
}

/// Window and cross-asset kernels by number. The numbers match `KERNELS` in TypeScript.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn edge_kernel(
    kind: u32,
    out: *mut f64,
    x: *const f64,
    y: *const f64,
    assets: usize,
    days: usize,
    n: usize,
) {
    let size = assets * days;
    let (out, x, y) = unsafe {
        (from_raw_parts_mut(out, size), from_raw_parts(x, size), from_raw_parts(y, size))
    };
    match kind {
        11 => return kernels::cross_mean(out, x, days),
        12 => return kernels::cross_deviation(out, x, days),
        13 => return kernels::cross_rank(out, x, days),
        _ => {}
    }
    let rows = out.chunks_exact_mut(days).zip(x.chunks_exact(days)).zip(y.chunks_exact(days));
    for ((out, x), y) in rows {
        match kind {
            0 => kernels::mean(out, x, n),
            1 => kernels::deviation(out, x, n),
            2 => kernels::sum(out, x, n),
            3 => kernels::extreme(out, x, n, -1.0),
            4 => kernels::extreme(out, x, n, 1.0),
            5 => kernels::rank(out, x, n),
            6 => kernels::median(out, x, n),
            7 => kernels::exponential(out, x, n),
            8 => kernels::slope(out, x, n),
            9 => kernels::correlation(out, x, y, n),
            10 => kernels::beta(out, x, y, n),
            _ => unreachable!("unknown kernel"),
        }
    }
}

/// A null pointer means that the constant beside it is used.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn edge_point(
    op: u32,
    out: *mut f64,
    size: usize,
    a: *const f64,
    a0: f64,
    b: *const f64,
    b0: f64,
    c: *const f64,
    c0: f64,
) {
    let input = |p: *const f64, value: f64| {
        if p.is_null() {
            Input::Constant(value)
        } else {
            Input::Array(unsafe { from_raw_parts(p, size) })
        }
    };
    let out = unsafe { from_raw_parts_mut(out, size) };
    point::apply(op, out, input(a, a0), input(b, b0), input(c, c0));
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn edge_lag(
    out: *mut f64,
    x: *const f64,
    assets: usize,
    days: usize,
    n: usize,
) {
    let (out, x) =
        unsafe { (from_raw_parts_mut(out, assets * days), from_raw_parts(x, assets * days)) };
    for (out, x) in out.chunks_exact_mut(days).zip(x.chunks_exact(days)) {
        point::lag(out, x, n);
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn edge_returns(
    out: *mut f64,
    close: *const f64,
    assets: usize,
    days: usize,
) {
    let size = assets * days;
    let (out, close) = unsafe { (from_raw_parts_mut(out, size), from_raw_parts(close, size)) };
    crate::daily_returns(close, days, out);
}

unsafe fn optional<'a>(p: *const f64, size: usize) -> Option<&'a [f64]> {
    (!p.is_null()).then(|| unsafe { from_raw_parts(p, size) })
}

unsafe fn market<'a>(
    assets: usize,
    days: usize,
    close: *const f64,
    open: *const f64,
    volume: *const f64,
    fresh: *const u8,
    delisted: *const i32,
) -> Market<'a> {
    let size = assets * days;
    unsafe {
        Market {
            assets,
            days,
            close: from_raw_parts(close, size),
            open: optional(open, size),
            volume: optional(volume, size),
            fresh: from_raw_parts(fresh, size),
            delisted: from_raw_parts(delisted, assets),
        }
    }
}

unsafe fn spec(numbers: *const f64) -> Spec {
    Spec::from_numbers(unsafe { from_raw_parts(numbers, 10) })
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn edge_targets(
    signal: *const f64,
    close: *const f64,
    returns: *const f64,
    assets: usize,
    days: usize,
    numbers: *const f64,
    rebalance: *mut u8,
    weights: *mut f64,
) -> usize {
    let size = assets * days;
    unsafe {
        targets::build(
            from_raw_parts(signal, size),
            from_raw_parts(close, size),
            from_raw_parts(returns, size),
            days,
            &spec(numbers),
            from_raw_parts_mut(rebalance, days),
            from_raw_parts_mut(weights, size),
        )
    }
}

/// `out` receives net returns, gross returns, and turnover, one after the other.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn edge_simulate(
    weights: *const f64,
    rebalance: *const u8,
    assets: usize,
    days: usize,
    close: *const f64,
    open: *const f64,
    volume: *const f64,
    fresh: *const u8,
    delisted: *const i32,
    numbers: *const f64,
    out: *mut f64,
) -> usize {
    unsafe {
        let (net, rest) = from_raw_parts_mut(out, days * 3).split_at_mut(days);
        let (gross, turnover) = rest.split_at_mut(days);
        simulate::run(
            from_raw_parts(weights, assets * days),
            from_raw_parts(rebalance, days),
            &market(assets, days, close, open, volume, fresh, delisted),
            &spec(numbers),
            &mut Output { net, gross, turnover },
        )
    }
}

/// Runs the event-driven backtest and returns a handle to its report. `actions` holds four numbers
/// for each action: asset, day, 1 for a split, and the value.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn edge_backtest(
    weights: *const f64,
    rebalance: *const u8,
    assets: usize,
    days: usize,
    close: *const f64,
    open: *const f64,
    adjusted: *const f64,
    volume: *const f64,
    fresh: *const u8,
    delisted: *const i32,
    actions: *const f64,
    action_count: usize,
    numbers: *const f64,
) -> *mut Report {
    unsafe {
        let actions: Vec<Action> = from_raw_parts(actions, action_count * 4)
            .as_chunks::<4>()
            .0
            .iter()
            .map(|&[asset, day, split, value]| Action {
                asset: asset as usize,
                day: day as usize,
                split: split != 0.0,
                value,
            })
            .collect();
        let quoted = market(assets, days, close, open, std::ptr::null(), fresh, delisted);
        let sized = market(assets, days, adjusted, std::ptr::null(), volume, fresh, delisted);
        let report = engine::run(
            from_raw_parts(weights, assets * days),
            from_raw_parts(rebalance, days),
            &quoted,
            &sized,
            &actions,
            &spec(numbers),
        );
        Box::into_raw(Box::new(report))
    }
}

/// Sizes of the variable parts of a report: trades when `part` is 0, stops when it is 1.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn edge_report_count(report: *const Report, part: u32) -> usize {
    let r = unsafe { &*report };
    if part == 0 { r.trades.len() } else { r.stops.len() }
}

/// Copies a report into `out` as one run of numbers, then frees it. The order is: start, costs,
/// dividends, borrowing, six daily series, weights, profit by asset, trades, and stops.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn edge_report_take(report: *mut Report, out: *mut f64, length: usize) {
    let r = unsafe { Box::from_raw(report) };
    let mut out = unsafe { from_raw_parts_mut(out, length) }.iter_mut();
    let mut put = |v: f64| *out.next().expect("room for the report") = v;
    put(r.start as f64);
    put(r.ledger.costs);
    put(r.ledger.dividends);
    put(r.ledger.borrowing);
    let series = [&r.equity, &r.returns, &r.gross, &r.turnover, &r.gross_exposure, &r.net_exposure];
    for s in series.into_iter().chain([&r.weights, &r.ledger.profit]) {
        s.iter().for_each(|v| put(*v));
    }
    for t in &r.trades {
        put(t.day as f64);
        put(t.asset as f64);
        put(t.shares);
        put(t.price);
        put(t.cost);
        put(t.delay as f64);
    }
    r.stops.iter().for_each(|d| put(*d as f64));
}

/// `out` receives the ratios, then the drawdowns, then the levels at each mark.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn edge_monte_carlo(
    returns: *const f64,
    n: usize,
    paths: usize,
    block: f64,
    seed: u32,
    step: usize,
    marks: usize,
    out: *mut f64,
) {
    unsafe {
        let out = from_raw_parts_mut(out, paths * (2 + marks));
        let (ratios, rest) = out.split_at_mut(paths);
        let (falls, levels) = rest.split_at_mut(paths);
        let returns = from_raw_parts(returns, n);
        resample::monte_carlo(returns, paths, block, seed, step, ratios, falls, levels);
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn edge_split_count(blocks: usize) -> usize {
    overfit::split_count(blocks)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn edge_cross_validate(
    trials: *const f32,
    count: usize,
    length: usize,
    blocks: usize,
    per_year: f64,
    out: *mut f64,
) {
    unsafe {
        let out = from_raw_parts_mut(out, overfit::split_count(blocks) * 3);
        let trials = from_raw_parts(trials, count * length);
        overfit::cross_validate(trials, length, blocks, per_year, out);
    }
}

/// `out` receives the statistic and the p-value.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn edge_superior_ability(
    trials: *const f32,
    count: usize,
    length: usize,
    samples: usize,
    block: f64,
    seed: u32,
    out: *mut f64,
) {
    unsafe {
        let trials = from_raw_parts(trials, count * length);
        let (statistic, p) = overfit::superior_ability(trials, length, samples, block, seed);
        *out = statistic;
        *out.add(1) = p;
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn edge_average_correlation(
    trials: *const f32,
    count: usize,
    length: usize,
    step: usize,
) -> f64 {
    let trials = unsafe { from_raw_parts(trials, count * length) };
    overfit::average_correlation(trials, length, step)
}
