//! The engine as a WebAssembly module.
//!
//! The page writes a request as JSON into the memory of the module and calls `edge_call`, which
//! answers with JSON. Strategies that were compiled to WebAssembly are started by the page, and
//! they use the same memory and the kernels exported here.

pub mod api;
mod host;

use std::cell::RefCell;

use api::Engine;
use edge::lang::point;
use edge::lang::wasm::run_kernel;
use edge::math::fp;

thread_local! {
    static ENGINE: RefCell<Engine> = RefCell::new(Engine::default());
}

/// Reserve memory for a request. The module takes it back in `edge_call`.
#[unsafe(no_mangle)]
pub extern "C" fn edge_alloc(length: usize) -> *mut u8 {
    Box::into_raw(vec![0u8; length].into_boxed_slice()).cast()
}

/// Answer a request. Returns the address of the length of the answer (four bytes), which is
/// followed by the answer itself. Release it with `edge_free`.
///
/// # Safety
/// `request` must come from `edge_alloc(length)`, and be used only once.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn edge_call(request: *mut u8, length: usize) -> *mut u8 {
    host::report_panics();
    let request = unsafe { Box::from_raw(std::ptr::slice_from_raw_parts_mut(request, length)) };
    let answer = ENGINE.with_borrow_mut(|e| e.answer(&request));
    let mut out = (answer.len() as u32).to_le_bytes().to_vec();
    out.extend_from_slice(answer.as_bytes());
    Box::into_raw(out.into_boxed_slice()).cast()
}

/// # Safety
/// `answer` must come from `edge_call`, and be released only once.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn edge_free(answer: *mut u8) {
    unsafe {
        let length = u32::from_le_bytes(*answer.cast::<[u8; 4]>()) as usize + 4;
        drop(Box::from_raw(std::ptr::slice_from_raw_parts_mut(answer, length)));
    }
}

// The functions that compiled strategies import.

#[unsafe(no_mangle)]
pub extern "C" fn edge_log(x: f64) -> f64 {
    point::log(x)
}

#[unsafe(no_mangle)]
pub extern "C" fn edge_exp(x: f64) -> f64 {
    fp::exp(x)
}

#[unsafe(no_mangle)]
pub extern "C" fn edge_tanh(x: f64) -> f64 {
    fp::tanh(x)
}

#[unsafe(no_mangle)]
pub extern "C" fn edge_pow(x: f64, y: f64) -> f64 {
    point::power(x, y)
}

/// # Safety
/// The addresses must lie in the block given to the compiled strategy, which is large enough for
/// `assets * days` numbers at each of them. The output never overlaps an input.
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
    unsafe {
        let out = std::slice::from_raw_parts_mut(out, size);
        let (x, y) = (std::slice::from_raw_parts(x, size), std::slice::from_raw_parts(y, size));
        run_kernel(kind, out, x, y, days, n);
    }
}
