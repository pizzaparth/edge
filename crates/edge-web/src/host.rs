//! What the module asks of the page: the time, a place for error messages, and starting compiled
//! strategies.

use edge::data::Panel;
use edge::lang::Program;

#[cfg(target_arch = "wasm32")]
mod page {
    #[link(wasm_import_module = "host")]
    unsafe extern "C" {
        /// Milliseconds since some fixed moment.
        pub fn now() -> f64;
        /// Show a message, given as UTF-8.
        pub fn report(text: *const u8, length: usize);
        /// Start a module that imports the memory and kernels of this one, and call its `run`
        /// with the address of its block of memory. Returns zero if that failed.
        pub fn run(module: *const u8, length: usize, block: *mut f64) -> u32;
    }
}

/// Send panic messages to the page. Without this, the page would only see "unreachable".
pub fn report_panics() {
    #[cfg(target_arch = "wasm32")]
    {
        static ONCE: std::sync::Once = std::sync::Once::new();
        ONCE.call_once(|| {
            std::panic::set_hook(Box::new(|info| {
                let text = info.to_string();
                unsafe { page::report(text.as_ptr(), text.len()) }
            }));
        });
    }
}

pub fn now() -> f64 {
    #[cfg(target_arch = "wasm32")]
    {
        unsafe { page::now() }
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        use std::time::{SystemTime, UNIX_EPOCH};
        SystemTime::now().duration_since(UNIX_EPOCH).map_or(0.0, |d| d.as_secs_f64() * 1000.0)
    }
}

/// Run a strategy as WebAssembly. Returns nothing if the page cannot start it. Outside a browser
/// there is no page, so this always returns nothing.
pub fn run_compiled(program: &Program, panel: &Panel) -> Option<Vec<f64>> {
    let module = program.to_wasm(panel);
    let mut block = vec![0.0f64; module.block / 8];
    for (column, offset) in &module.inputs {
        let data = &panel.columns[*column].data;
        block[offset / 8..offset / 8 + data.len()].copy_from_slice(data);
    }
    if !start(&module.bytes, &mut block) {
        return None;
    }
    let size = panel.close().len();
    let mut out = block[module.output / 8..module.output / 8 + size].to_vec();
    program.silence_warmup(&mut out, panel.days.len());
    Some(out)
}

#[cfg(target_arch = "wasm32")]
fn start(module: &[u8], block: &mut [f64]) -> bool {
    unsafe { page::run(module.as_ptr(), module.len(), block.as_mut_ptr()) != 0 }
}

#[cfg(not(target_arch = "wasm32"))]
fn start(_: &[u8], _: &mut [f64]) -> bool {
    false
}
