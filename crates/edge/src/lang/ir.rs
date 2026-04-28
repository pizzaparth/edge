//! Intermediate representation: a graph in which each value appears once.
//!
//! The builder folds constants and simplifies as it goes. It also reuses a node when the same
//! operation is asked for twice, which removes common subexpressions without a separate pass.

use std::collections::HashMap;

/// Operations on one day of one asset.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Point {
    Add,
    Sub,
    Mul,
    Div,
    Pow,
    Min,
    Max,
    Neg,
    Abs,
    Sqrt,
    Log,
    Exp,
    Tanh,
    Sign,
    Less,
    AtMost,
    Equal,
    NotEqual,
    And,
    Or,
    Not,
    If,
}

/// Operations over a window of days.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Window {
    Mean,
    Std,
    Sum,
    Lowest,
    Highest,
    Rank,
    Median,
    Ema,
    Slope,
    Corr,
    Beta,
}

/// Operations across all assets on one day.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Cross {
    Mean,
    Std,
    Rank,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Op {
    /// The bits of a number, so that nodes can be compared.
    Const(u64),
    /// Position of a column in the dataset.
    Field(usize),
    Lag(usize),
    Point(Point),
    Window(Window, usize),
    Cross(Cross),
}

impl Op {
    /// Needs a whole array, and cannot run inside a loop over days.
    pub fn is_kernel(self) -> bool {
        matches!(self, Op::Window(..) | Op::Cross(_))
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Node {
    pub op: Op,
    /// Earlier nodes that this one reads.
    pub args: Vec<usize>,
}

impl Node {
    pub fn constant(&self) -> Option<f64> {
        match self.op {
            Op::Const(bits) => Some(f64::from_bits(bits)),
            _ => None,
        }
    }
}

#[derive(Default)]
pub struct Graph {
    pub nodes: Vec<Node>,
    index: HashMap<Node, usize>,
    /// Operations requested before simplification, to report what the optimiser saved.
    pub requested: usize,
}

impl Graph {
    fn add(&mut self, op: Op, args: Vec<usize>) -> usize {
        let node = Node { op, args };
        if let Some(id) = self.index.get(&node) {
            return *id;
        }
        self.nodes.push(node.clone());
        self.index.insert(node, self.nodes.len() - 1);
        self.nodes.len() - 1
    }

    pub fn value(&self, id: usize) -> Option<f64> {
        self.nodes[id].constant()
    }

    pub fn constant(&mut self, v: f64) -> usize {
        // Adding zero turns -0 into 0, so that both share a node.
        self.add(Op::Const((v + 0.0).to_bits()), vec![])
    }

    pub fn field(&mut self, column: usize) -> usize {
        self.add(Op::Field(column), vec![])
    }

    pub fn point(&mut self, op: Point, args: &[usize]) -> usize {
        self.requested += 1;
        self.simplify(op, args)
    }

    fn simplify(&mut self, op: Point, args: &[usize]) -> usize {
        let values: Vec<Option<f64>> = args.iter().map(|a| self.value(*a)).collect();
        if values.iter().all(Option::is_some) {
            let v = |i: usize| values.get(i).copied().flatten().unwrap_or(0.0);
            return self.constant(op.apply(v(0), v(1), v(2)));
        }
        let (a, va) = (args[0], values[0]);
        let (b, vb) = args.get(1).map_or((a, None), |b| (*b, values[1]));
        match op {
            Point::Add if va == Some(0.0) => b,
            Point::Add | Point::Sub if vb == Some(0.0) => a,
            Point::Mul if va == Some(1.0) => b,
            Point::Mul | Point::Div | Point::Pow if vb == Some(1.0) => a,
            Point::Mul if va == Some(-1.0) => self.simplify(Point::Neg, &[b]),
            Point::Mul | Point::Div if vb == Some(-1.0) => self.simplify(Point::Neg, &[a]),
            Point::Pow if vb == Some(2.0) => self.simplify(Point::Mul, &[a, a]),
            Point::Neg if self.nodes[a].op == Op::Point(Point::Neg) => self.nodes[a].args[0],
            Point::Abs if matches!(self.nodes[a].op, Op::Point(Point::Abs | Point::Neg)) => {
                let inner = self.nodes[a].args[0];
                self.simplify(Point::Abs, &[inner])
            }
            Point::If if va.is_some() => args[if va == Some(0.0) { 2 } else { 1 }],
            _ => {
                let mut args = args.to_vec();
                if op.commutes() {
                    args.sort_unstable();
                }
                self.add(Op::Point(op), args)
            }
        }
    }

    pub fn lag(&mut self, x: usize, n: usize) -> usize {
        self.requested += 1;
        match self.nodes[x].op {
            _ if n == 0 => x,
            Op::Const(_) => x,
            Op::Lag(m) => self.add(Op::Lag(n + m), self.nodes[x].args.clone()),
            _ => self.add(Op::Lag(n), vec![x]),
        }
    }

    pub fn window(&mut self, op: Window, n: usize, args: &[usize]) -> usize {
        self.requested += 1;
        use Window::{Ema, Highest, Lowest, Mean, Median, Sum};
        if n == 1 && matches!(op, Mean | Sum | Lowest | Highest | Median | Ema) {
            return args[0];
        }
        self.add(Op::Window(op, n), args.to_vec())
    }

    pub fn cross(&mut self, op: Cross, x: usize) -> usize {
        self.requested += 1;
        self.add(Op::Cross(op), vec![x])
    }

    /// Drop everything that the output does not need. The output becomes the last node.
    pub fn prune(&self, output: usize) -> Vec<Node> {
        let mut needed = vec![false; output + 1];
        needed[output] = true;
        for id in (0..=output).rev() {
            if needed[id] {
                self.nodes[id].args.iter().for_each(|a| needed[*a] = true);
            }
        }
        let mut map = vec![0; output + 1];
        let mut nodes = vec![];
        for id in (0..=output).filter(|id| needed[*id]) {
            map[id] = nodes.len();
            let node = &self.nodes[id];
            nodes.push(Node { op: node.op, args: node.args.iter().map(|a| map[*a]).collect() });
        }
        nodes
    }
}

/// Days of history the last node needs before it is complete.
pub fn warmup(nodes: &[Node]) -> usize {
    let mut out: Vec<usize> = vec![];
    for node in nodes {
        let need = node.args.iter().map(|a| out[*a]).max().unwrap_or(0);
        out.push(match node.op {
            Op::Lag(n) => need + n,
            Op::Window(_, n) => need + n - 1,
            _ => need,
        });
    }
    out.last().copied().unwrap_or(0)
}

/// A readable listing of the graph.
pub fn listing(nodes: &[Node], columns: &[String]) -> Vec<String> {
    nodes
        .iter()
        .enumerate()
        .map(|(i, node)| {
            let (name, extra) = match node.op {
                Op::Const(bits) => {
                    ("const".to_string(), Some(super::print::digits(f64::from_bits(bits), 6)))
                }
                Op::Field(c) => ("column".to_string(), Some(columns[c].clone())),
                Op::Lag(n) => ("lag".to_string(), Some(n.to_string())),
                Op::Point(p) => (format!("{p:?}").to_lowercase(), None),
                Op::Window(w, n) => (format!("window.{w:?}").to_lowercase(), Some(n.to_string())),
                Op::Cross(c) => (format!("assets.{c:?}").to_lowercase(), None),
            };
            let args: Vec<String> =
                node.args.iter().map(|a| format!("%{a}")).chain(extra).collect();
            format!("%{i} = {name} {}", args.join(", "))
        })
        .collect()
}
