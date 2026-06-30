#![no_main]

#[path = "../../crates/edge/tests/common/hostile.rs"]
mod hostile;

libfuzzer_sys::fuzz_target!(|text: &str| {
    hostile::strategy(text);
});
