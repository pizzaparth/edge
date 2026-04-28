//! WebAssembly backend.
//!
//! The graph is cut into stages. Every pointwise operation and lag in a stage runs inside one
//! loop, so `close / lag(close, 252) - 1` reads memory once per day and never stores its
//! intermediate results. Between the loops, the program calls the window kernels of the engine.
//! Both work on the memory of the engine, so nothing crosses into JavaScript until the signal is
//! finished. The module is written byte by byte; there is no toolchain behind it.

use serde::Serialize;

use super::ir::{Cross, Node, Op, Point, Window};

/// Functions the module imports from `edge`, besides its memory. The position is the number that
/// a call uses.
pub const IMPORTS: [&str; 5] = ["log", "exp", "tanh", "pow", "kernel"];
const POW: u8 = 3;
const KERNEL: u8 = 4;

const I32: u8 = 0x7f;
const F64: u8 = 0x7c;
const VOID: u8 = 0x40;

mod code {
    pub const LOOP: u8 = 0x03;
    pub const IF: u8 = 0x04;
    pub const ELSE: u8 = 0x05;
    pub const END: u8 = 0x0b;
    pub const BR_IF: u8 = 0x0d;
    pub const CALL: u8 = 0x10;
    pub const SELECT: u8 = 0x1b;
    pub const GET: u8 = 0x20;
    pub const SET: u8 = 0x21;
    pub const TEE: u8 = 0x22;
    pub const LOAD: u8 = 0x2b;
    pub const STORE: u8 = 0x39;
    pub const I32_CONST: u8 = 0x41;
    pub const F64_CONST: u8 = 0x44;
    pub const I32_LT_U: u8 = 0x49;
    pub const I32_GE_U: u8 = 0x4f;
    pub const I32_ADD: u8 = 0x6a;
    pub const I32_AND: u8 = 0x71;
    pub const EQ: u8 = 0x61;
    pub const NE: u8 = 0x62;
    pub const LT: u8 = 0x63;
    pub const GT: u8 = 0x64;
    pub const LE: u8 = 0x65;
    pub const ABS: u8 = 0x99;
    pub const NEG: u8 = 0x9a;
    pub const SQRT: u8 = 0x9f;
    pub const ADD: u8 = 0xa0;
    pub const SUB: u8 = 0xa1;
    pub const MUL: u8 = 0xa2;
    pub const DIV: u8 = 0xa3;
    pub const MIN: u8 = 0xa4;
    pub const MAX: u8 = 0xa5;
}

/// Number of a kernel, as passed to the imported function.
pub fn kernel_number(op: Op) -> u32 {
    let at = match op {
        Op::Window(w, _) => Window::ALL.iter().position(|x| *x == w),
        Op::Cross(c) => Cross::ALL.iter().position(|x| *x == c).map(|i| i + Window::ALL.len()),
        _ => None,
    };
    at.expect("only kernels have numbers") as u32
}

/// Run a kernel by number.
pub fn run_kernel(number: u32, out: &mut [f64], x: &[f64], y: &[f64], days: usize, n: usize) {
    let i = number as usize;
    match Window::ALL.get(i) {
        Some(w) => w.run(out, x, y, days, n),
        None => Cross::ALL[i - Window::ALL.len()].run(out, x, days),
    }
}

/// Bytes of a module under construction.
#[derive(Clone, Default)]
struct Code(Vec<u8>);

impl Code {
    fn op(&mut self, bytes: &[u8]) -> &mut Code {
        self.0.extend_from_slice(bytes);
        self
    }
    /// Unsigned LEB128.
    fn count(&mut self, mut v: usize) -> &mut Code {
        loop {
            let byte = (v & 0x7f) as u8;
            v >>= 7;
            self.0.push(if v > 0 { byte | 0x80 } else { byte });
            if v == 0 {
                return self;
            }
        }
    }
    /// Push a whole number, in signed LEB128.
    fn int(&mut self, v: usize) -> &mut Code {
        self.0.push(code::I32_CONST);
        let mut v = v as i64;
        loop {
            let byte = (v & 0x7f) as u8;
            v >>= 7;
            let done = v == 0 && byte & 0x40 == 0;
            self.0.push(if done { byte } else { byte | 0x80 });
            if done {
                return self;
            }
        }
    }
    fn float(&mut self, v: f64) -> &mut Code {
        self.0.push(code::F64_CONST);
        self.op(&v.to_le_bytes())
    }
    fn local(&mut self, op: u8, index: usize) -> &mut Code {
        self.0.push(op);
        self.count(index)
    }
    fn text(&mut self, s: &str) -> &mut Code {
        self.count(s.len()).op(s.as_bytes())
    }
    /// Append something with its length in front.
    fn sized(&mut self, body: &Code) -> &mut Code {
        self.count(body.0.len()).op(&body.0)
    }
    fn section(&mut self, id: u8, build: impl FnOnce(&mut Code)) {
        let mut body = Code::default();
        build(&mut body);
        self.op(&[id]).sized(&body);
    }
}

// Locals of a loop. The first is the start of the block of memory.
const BASE: usize = 0;
const DAY: usize = 1;
const ADDRESS: usize = 2;
const ASSET_END: usize = 3;
const DATA_END: usize = 4;
const FIRST_VALUE: usize = 5;

/// What the module was compiled for, and how to use its memory.
pub struct Module {
    pub bytes: Vec<u8>,
    /// Size in bytes of the block of memory that `run` works on.
    pub block: usize,
    /// Where to copy each column before the run: column number and byte offset.
    pub inputs: Vec<(usize, usize)>,
    /// Byte offset of the finished signal.
    pub output: usize,
    pub stats: Stats,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct Stats {
    pub bytes: usize,
    /// Loops in the program, and operations that run inside them.
    pub loops: usize,
    pub fused: usize,
    /// Arrays kept in memory at the same time.
    pub arrays: usize,
}

struct Plan<'a> {
    nodes: &'a [Node],
    /// The loop each node runs in, or runs after.
    stage: Vec<usize>,
    /// Byte offset of each node that is kept in memory.
    offset: Vec<Option<usize>>,
    arrays: usize,
    size: usize,
    days: usize,
    block: usize,
}

impl<'a> Plan<'a> {
    fn new(nodes: &'a [Node], assets: usize, days: usize) -> Plan<'a> {
        let mut stage: Vec<usize> = vec![];
        for node in nodes {
            let after = |a: &usize| stage[*a] + usize::from(nodes[*a].op.is_kernel());
            stage.push(node.args.iter().map(after).max().unwrap_or(0));
        }
        let output = nodes.len() - 1;
        let stages = stage[output] + 1;
        let mut last = stage.clone();
        let mut keep: Vec<bool> =
            nodes.iter().map(|n| n.op.is_kernel() || matches!(n.op, Op::Field(_))).collect();
        for (i, node) in nodes.iter().enumerate() {
            for &a in &node.args {
                last[a] = last[a].max(stage[i]);
                let reads_memory = node.op.is_kernel() || matches!(node.op, Op::Lag(_));
                if nodes[a].constant().is_none() && (reads_memory || stage[a] != stage[i]) {
                    keep[a] = true;
                }
            }
        }
        keep[output] = true;
        last[output] = stages;

        // Lags read before the current address. Leading space keeps every offset positive.
        let lags = nodes.iter().map(|n| if let Op::Lag(n) = n.op { n } else { 0 });
        let pad = 8 * lags.max().unwrap_or(0);
        let size = assets * days;
        // Reuse the memory of values that no later stage reads.
        let mut offset = vec![None; nodes.len()];
        let mut free: Vec<usize> = vec![];
        let mut busy: Vec<(usize, usize)> = vec![];
        let mut arrays = 0;
        for s in 0..stages {
            busy.retain(|&(slot, until)| {
                if until < s {
                    free.push(slot);
                }
                until >= s
            });
            for i in (0..nodes.len()).filter(|&i| stage[i] == s && keep[i]) {
                let slot = free.pop().unwrap_or_else(|| {
                    arrays += 1;
                    arrays - 1
                });
                offset[i] = Some(pad + slot * size * 8);
                busy.push((slot, last[i]));
            }
        }
        Plan { nodes, stage, offset, arrays, size, days, block: pad + arrays * size * 8 }
    }

    /// Nodes that do work inside the loop of a stage.
    fn work(&self, s: usize) -> Vec<usize> {
        (0..self.nodes.len())
            .filter(|&i| self.stage[i] == s)
            .filter(|&i| matches!(self.nodes[i].op, Op::Lag(_) | Op::Point(_)))
            .collect()
    }

    fn at(&self, id: usize) -> usize {
        self.offset[id].expect("this value is kept in memory")
    }

    fn fused_loop(&self, work: &[usize]) -> Code {
        let mut local = vec![0; self.nodes.len()];
        let mut count = 0;
        let mut claim = |i: usize| {
            if local[i] == 0 {
                local[i] = FIRST_VALUE + count;
                count += 1;
            }
        };
        let mut loads: Vec<usize> = vec![];
        for &i in work.iter().filter(|&&i| matches!(self.nodes[i].op, Op::Point(_))) {
            for &a in &self.nodes[i].args {
                if self.nodes[a].constant().is_none() && !work.contains(&a) && !loads.contains(&a) {
                    loads.push(a);
                }
            }
        }
        loads.iter().chain(work).for_each(|&i| claim(i));

        let mut body = Code::default();
        for &i in &loads {
            load(&mut body, self.at(i)).local(code::SET, local[i]);
        }
        for &i in work {
            self.emit(&mut body, i, &local);
            body.local(code::SET, local[i]);
            if let Some(offset) = self.offset[i] {
                body.local(code::GET, ADDRESS).local(code::GET, local[i]);
                body.op(&[code::STORE, 3]).count(offset);
            }
        }

        let mut out = Code::default();
        out.op(&[2]).count(4).op(&[I32]).count(count).op(&[F64]);
        out.local(code::GET, BASE).local(code::SET, ADDRESS);
        out.local(code::GET, BASE).int(self.size * 8).op(&[code::I32_ADD]);
        out.local(code::SET, DATA_END).op(&[code::LOOP, VOID]);
        out.local(code::GET, ADDRESS).int(self.days * 8).op(&[code::I32_ADD]);
        out.local(code::SET, ASSET_END).int(0).local(code::SET, DAY).op(&[code::LOOP, VOID]);
        out.op(&body.0);
        out.local(code::GET, DAY).int(1).op(&[code::I32_ADD]).local(code::SET, DAY);
        out.local(code::GET, ADDRESS).int(8).op(&[code::I32_ADD]).local(code::TEE, ADDRESS);
        for end in [ASSET_END, DATA_END] {
            if end == DATA_END {
                out.local(code::GET, ADDRESS);
            }
            out.local(code::GET, end).op(&[code::I32_LT_U, code::BR_IF, 0, code::END]);
        }
        out.op(&[code::END]);
        out
    }

    /// Leave the value of a node on the stack.
    fn emit(&self, out: &mut Code, id: usize, local: &[usize]) {
        let args = &self.nodes[id].args;
        let get = |out: &mut Code, i: usize| {
            match self.nodes[args[i]].constant() {
                Some(v) => out.float(v),
                None => out.local(code::GET, local[args[i]]),
            };
        };
        let point = match self.nodes[id].op {
            Op::Lag(n) => {
                out.local(code::GET, DAY).int(n).op(&[code::I32_GE_U, code::IF, F64]);
                load(out, self.at(args[0]) - n * 8).op(&[code::ELSE]);
                out.float(f64::NAN).op(&[code::END]);
                return;
            }
            Op::Point(p) => p,
            _ => unreachable!("only pointwise operations run inside a loop"),
        };
        let simple = |out: &mut Code, op: u8| {
            (0..args.len()).for_each(|i| get(out, i));
            out.op(&[op]);
        };
        // Pushes 1 when input `i` is not missing. Only a missing value differs from itself.
        let present = |out: &mut Code, i: usize| {
            get(out, i);
            get(out, i);
            out.op(&[code::EQ]);
        };
        match point {
            Point::Add => simple(out, code::ADD),
            Point::Sub => simple(out, code::SUB),
            Point::Mul | Point::And => simple(out, code::MUL),
            Point::Min => simple(out, code::MIN),
            Point::Max | Point::Or => simple(out, code::MAX),
            Point::Neg => simple(out, code::NEG),
            Point::Abs => simple(out, code::ABS),
            Point::Sqrt => simple(out, code::SQRT),
            Point::Not => {
                out.float(1.0);
                get(out, 0);
                out.op(&[code::SUB]);
            }
            Point::Exp | Point::Tanh => {
                get(out, 0);
                out.op(&[code::CALL, if point == Point::Exp { 1 } else { 2 }]);
            }
            Point::Log => {
                get(out, 0);
                out.op(&[code::CALL, 0]);
            }
            Point::Pow => {
                get(out, 0);
                get(out, 1);
                out.op(&[code::CALL, POW]);
            }
            Point::Div => {
                out.float(f64::NAN);
                get(out, 0);
                get(out, 1);
                out.op(&[code::DIV]);
                get(out, 1);
                out.float(0.0).op(&[code::EQ, code::SELECT]);
            }
            Point::Sign => {
                out.float(1.0).float(-1.0);
                get(out, 0);
                get(out, 0);
                out.float(0.0).op(&[code::LT, code::SELECT]);
                get(out, 0);
                out.float(0.0).op(&[code::GT, code::SELECT]);
            }
            Point::Less | Point::AtMost | Point::Equal | Point::NotEqual => {
                out.float(1.0).float(0.0);
                get(out, 0);
                get(out, 1);
                let test = match point {
                    Point::Less => code::LT,
                    Point::AtMost => code::LE,
                    Point::Equal => code::EQ,
                    _ => code::NE,
                };
                out.op(&[test, code::SELECT]).float(f64::NAN);
                present(out, 0);
                present(out, 1);
                out.op(&[code::I32_AND, code::SELECT]);
            }
            Point::If => {
                get(out, 1);
                get(out, 2);
                get(out, 0);
                out.float(0.0).op(&[code::NE, code::SELECT]);
                get(out, 0);
                present(out, 0);
                out.op(&[code::SELECT]);
            }
        }
    }

    /// Calls each loop, and then the kernels that depend on it.
    fn main(&self, loops: &[Option<usize>]) -> Code {
        let mut out = Code::default();
        out.op(&[0]);
        let address = |out: &mut Code, id: usize| {
            out.local(code::GET, BASE).int(self.at(id)).op(&[code::I32_ADD]);
        };
        for (s, function) in loops.iter().enumerate() {
            if let Some(f) = function {
                out.local(code::GET, BASE).local(code::CALL, IMPORTS.len() + f);
            }
            for (i, node) in self.nodes.iter().enumerate() {
                if self.stage[i] != s || !node.op.is_kernel() {
                    continue;
                }
                let n = if let Op::Window(_, n) = node.op { n } else { 0 };
                out.int(kernel_number(node.op) as usize);
                address(&mut out, i);
                address(&mut out, node.args[0]);
                address(&mut out, *node.args.last().expect("a kernel has an input"));
                out.int(self.size / self.days).int(self.days).int(n);
                out.op(&[code::CALL, KERNEL]);
            }
        }
        out.op(&[code::END]);
        out
    }
}

fn load(out: &mut Code, offset: usize) -> &mut Code {
    out.local(code::GET, ADDRESS).op(&[code::LOAD, 3]).count(offset)
}

/// Compile a program for a panel of a given size. The module exports `run(address)`.
pub fn compile(nodes: &[Node], assets: usize, days: usize) -> Module {
    let plan = Plan::new(nodes, assets, days);
    let stages = plan.stage[nodes.len() - 1] + 1;
    let mut bodies: Vec<Code> = vec![];
    let mut fused = 0;
    let loops: Vec<Option<usize>> = (0..stages)
        .map(|s| {
            let work = plan.work(s);
            fused += work.len();
            (!work.is_empty()).then(|| {
                bodies.push(plan.fused_loop(&work));
                bodies.len() - 1
            })
        })
        .collect();
    bodies.push(plan.main(&loops));

    let mut out = Code::default();
    out.op(b"\0asm\x01\0\0\0");
    out.section(1, |s| {
        s.count(4);
        s.op(&[0x60, 1, F64, 1, F64]);
        s.op(&[0x60, 2, F64, F64, 1, F64]);
        s.op(&[0x60, 7, I32, I32, I32, I32, I32, I32, I32, 0]);
        s.op(&[0x60, 1, I32, 0]);
    });
    out.section(2, |s| {
        s.count(IMPORTS.len() + 1);
        for (i, name) in IMPORTS.iter().enumerate() {
            let kind = match i as u8 {
                KERNEL => 2,
                POW => 1,
                _ => 0,
            };
            s.text("edge").text(name).op(&[0, kind]);
        }
        s.text("edge").text("memory").op(&[2, 0, 1]);
    });
    out.section(3, |s| {
        s.count(bodies.len()).op(&vec![3; bodies.len()]);
    });
    out.section(7, |s| {
        s.count(1).text("run").op(&[0]).count(IMPORTS.len() + bodies.len() - 1);
    });
    out.section(10, |s| {
        s.count(bodies.len());
        bodies.iter().for_each(|b| {
            s.sized(b);
        });
    });
    let inputs = nodes
        .iter()
        .enumerate()
        .filter_map(|(i, n)| if let Op::Field(c) = n.op { Some((c, plan.at(i))) } else { None })
        .collect();
    let stats = Stats { bytes: out.0.len(), loops: bodies.len() - 1, fused, arrays: plan.arrays };
    Module { output: plan.at(nodes.len() - 1), block: plan.block, inputs, stats, bytes: out.0 }
}
