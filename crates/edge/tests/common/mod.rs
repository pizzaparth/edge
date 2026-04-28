//! Helpers shared by the tests.
#![allow(dead_code)]

use edge::data::simulator::{Planted, Simulation, simulate};
use edge::data::{Panel, macros};
use edge::lang::point;
use edge::lang::program::market_schema;
use edge::lang::wasm::run_kernel;
use edge::lang::{Program, compile_or_explain};
use edge::math::fp;
use edge::math::random::Random;
use wasmi::{Caller, Engine, Linker, Memory, MemoryType, Module, Store};

pub fn market(seed: u32, assets: usize, years: f64) -> Panel {
    planted(seed, assets, years, Planted::None, 0.0)
}

pub fn planted(seed: u32, assets: usize, years: f64, signal: Planted, strength: f64) -> Panel {
    simulate(&Simulation { seed, assets, years, signal, strength }).panel
}

pub fn macro_panel() -> Panel {
    macros::load(include_str!("../../../../data/macro/macro.csv")).expect("the bundled data").panel
}

/// Compile a strategy for market data.
pub fn program(source: &str) -> Program {
    compile_or_explain(source, &market_schema()).unwrap_or_else(|e| panic!("{e}\n{source}"))
}

pub fn signal(text: &str) -> Program {
    program(&format!("signal {text}"))
}

/// Same values, bit for bit. Every missing value counts as the same.
#[track_caller]
pub fn same(a: &[f64], b: &[f64]) {
    assert_eq!(a.len(), b.len());
    for (i, (x, y)) in a.iter().zip(b).enumerate() {
        assert!(x.to_bits() == y.to_bits() || (x.is_nan() && y.is_nan()), "item {i}: {x}, {y}");
    }
}

/// Run a program through the WebAssembly backend, as a browser would.
pub fn run_wasm(program: &Program, panel: &Panel) -> Vec<f64> {
    let compiled = program.to_wasm(panel);
    let engine = Engine::default();
    let module = Module::new(&engine, &compiled.bytes).expect("a valid module");
    let mut store = Store::new(&engine, ());
    let pages = compiled.block.div_ceil(65536) as u32 + 1;
    let memory = Memory::new(&mut store, MemoryType::new(pages, None)).unwrap();
    let mut linker = Linker::new(&engine);
    linker.define("edge", "memory", memory).unwrap();
    linker.func_wrap("edge", "log", point::log).unwrap();
    linker.func_wrap("edge", "exp", fp::exp).unwrap();
    linker.func_wrap("edge", "tanh", fp::tanh).unwrap();
    linker.func_wrap("edge", "pow", point::power).unwrap();
    linker
        .func_wrap(
            "edge",
            "kernel",
            move |mut c: Caller<()>,
                  kind: u32,
                  out: u32,
                  x: u32,
                  y: u32,
                  assets: u32,
                  days: u32,
                  n: u32| {
                let size = (assets * days) as usize;
                let read = |c: &Caller<()>, at: u32| -> Vec<f64> {
                    let at = at as usize;
                    memory.data(c)[at..at + size * 8]
                        .as_chunks::<8>()
                        .0
                        .iter()
                        .map(|b| f64::from_le_bytes(*b))
                        .collect()
                };
                let (x, y) = (read(&c, x), read(&c, y));
                let mut result = vec![0.0; size];
                run_kernel(kind, &mut result, &x, &y, days as usize, n as usize);
                write(memory, &mut c, out as usize, &result);
            },
        )
        .unwrap();
    // Starting away from zero catches an address that forgets the start of the block.
    const START: usize = 64;
    for (column, offset) in &compiled.inputs {
        write(memory, &mut store, START + offset, &panel.columns[*column].data);
    }
    let instance = linker.instantiate_and_start(&mut store, &module).expect("imports match");
    let run = instance.get_typed_func::<u32, ()>(&store, "run").unwrap();
    run.call(&mut store, START as u32).expect("no trap");
    let size = panel.assets.len() * panel.days.len();
    let at = START + compiled.output;
    let mut out: Vec<f64> = memory.data(&store)[at..at + size * 8]
        .as_chunks::<8>()
        .0
        .iter()
        .map(|b| f64::from_le_bytes(*b))
        .collect();
    program.silence_warmup(&mut out, panel.days.len());
    out
}

fn write(memory: Memory, store: &mut impl wasmi::AsContextMut, at: usize, values: &[f64]) {
    let bytes: Vec<u8> = values.iter().flat_map(|v| v.to_le_bytes()).collect();
    memory.write(store, at, &bytes).expect("inside the block");
}

/// Random strategies that pass the type checker, as source text.
pub struct Programs {
    pub rng: Random,
}

impl Programs {
    pub fn new(seed: u32) -> Programs {
        Programs { rng: Random::new(seed) }
    }

    fn window(&mut self) -> usize {
        2 + self.rng.below(39)
    }

    fn price(&mut self, depth: usize) -> String {
        if depth == 0 || self.rng.chance(0.4) {
            return self.rng.pick(&["close", "open", "high", "low"]).to_string();
        }
        let f = *self.rng.pick(&["mean", "ema", "highest", "lowest", "median", "lag"]);
        format!("{f}({}, {})", self.price(depth - 1), self.window())
    }

    pub fn number(&mut self, depth: usize) -> String {
        if depth == 0 || self.rng.chance(0.15) {
            return if self.rng.chance(0.5) {
                format!("({} / {} - 1)", self.price(2), self.price(2))
            } else {
                format!("returns({}, {})", self.price(2), self.window())
            };
        }
        let d = depth - 1;
        match self.rng.below(7) {
            0 | 1 => {
                let op = *self.rng.pick(&["+", "-", "*", "/"]);
                format!("({} {op} {})", self.number(d), self.number(d))
            }
            2 => {
                let f = *self.rng.pick(&[
                    "abs", "sign", "tanh", "sqrt", "exp", "log", "-", "rank", "zscore", "demean",
                    "std", "mean",
                ]);
                format!("{f}({})", self.number(d))
            }
            3 => {
                let f = *self.rng.pick(&[
                    "rank", "zscore", "std", "mean", "sum", "slope", "ema", "lag", "median",
                ]);
                format!("{f}({}, {})", self.number(d), self.window())
            }
            4 => {
                let f = *self.rng.pick(&["corr", "beta"]);
                format!("{f}({}, {}, {} + 1)", self.number(d), self.number(d), self.window())
            }
            5 => format!("if({}, {}, {})", self.test(d), self.number(d), self.number(d)),
            _ => {
                let power = *self.rng.pick(&["2", "3", "0.5", "-1"]);
                format!("({}) ^ {power}", self.number(d))
            }
        }
    }

    fn test(&mut self, depth: usize) -> String {
        if depth > 0 && self.rng.chance(0.3) {
            let op = *self.rng.pick(&["and", "or"]);
            return format!("({} {op} not {})", self.test(depth - 1), self.test(depth - 1));
        }
        let op = *self.rng.pick(&["<", ">", "<=", ">=", "==", "!="]);
        format!("({} {op} {})", self.number(depth), self.number(depth))
    }

    /// A program that compiles. Some random ones do not, for example when they divide by zero.
    pub fn next(&mut self) -> Program {
        loop {
            let source = format!("signal {}", self.number(3));
            if let (Some(p), _) = edge::lang::compile(&source, &market_schema()) {
                return p;
            }
        }
    }
}
