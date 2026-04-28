//! Interpreter backend: runs one operation at a time over whole arrays.
//!
//! Strategies in a search share most of their parts, so results can be kept between runs.

use std::collections::HashMap;
use std::rc::Rc;

use super::ir::{Node, Op};
use super::point::{Input, lag};
use crate::data::Panel;

/// Remembers results between runs on the same panel, dropping the least recently used.
pub struct Cache {
    /// A number for each distinct operation, with its inputs given by their numbers.
    ids: HashMap<(Op, Vec<u64>), u64>,
    values: HashMap<u64, (Rc<[f64]>, u64)>,
    limit: usize,
    clock: u64,
}

impl Cache {
    pub fn new(limit: usize) -> Cache {
        Cache { ids: HashMap::new(), values: HashMap::new(), limit, clock: 0 }
    }

    fn id(&mut self, op: Op, args: Vec<u64>) -> u64 {
        let next = self.ids.len() as u64;
        *self.ids.entry((op, args)).or_insert(next)
    }

    fn get(&mut self, id: u64) -> Option<Rc<[f64]>> {
        self.clock += 1;
        let (value, used) = self.values.get_mut(&id)?;
        *used = self.clock;
        Some(value.clone())
    }

    fn set(&mut self, id: u64, value: Rc<[f64]>) {
        if self.values.len() >= self.limit
            && let Some(oldest) = self.values.iter().min_by_key(|(_, v)| v.1).map(|(k, _)| *k)
        {
            self.values.remove(&oldest);
        }
        self.values.insert(id, (value, self.clock));
    }
}

/// Values of the last node. `columns` gives the position in the panel of each column.
pub fn run(nodes: &[Node], panel: &Panel, columns: &[usize], cache: &mut Cache) -> Vec<f64> {
    let days = panel.days.len();
    let size = panel.assets.len() * days;
    let mut ids: Vec<u64> = vec![];
    let mut values: Vec<Option<Rc<[f64]>>> = vec![];
    for node in nodes {
        let id = cache.id(node.op, node.args.iter().map(|a| ids[*a]).collect());
        ids.push(id);
        if matches!(node.op, Op::Const(_) | Op::Field(_)) {
            values.push(None);
            continue;
        }
        if let Some(known) = cache.get(id) {
            values.push(Some(known));
            continue;
        }
        let array = |a: usize| -> &[f64] {
            match nodes[a].op {
                Op::Field(c) => &panel.columns[columns[c]].data,
                _ => values[a].as_deref().expect("kernels never read constants"),
            }
        };
        let mut out = vec![0.0; size];
        match node.op {
            Op::Const(_) | Op::Field(_) => unreachable!("handled above"),
            Op::Lag(n) => {
                let x = array(node.args[0]);
                out.chunks_exact_mut(days)
                    .zip(x.chunks_exact(days))
                    .for_each(|(out, x)| lag(out, x, n));
            }
            Op::Window(w, n) => {
                let x = array(node.args[0]);
                w.run(&mut out, x, node.args.get(1).map_or(x, |a| array(*a)), days, n);
            }
            Op::Cross(c) => c.run(&mut out, array(node.args[0]), days),
            Op::Point(p) => {
                let inputs: Vec<Input> = node
                    .args
                    .iter()
                    .map(|a| match nodes[*a].constant() {
                        Some(v) => Input::Constant(v),
                        None => Input::Array(array(*a)),
                    })
                    .collect();
                p.run(&mut out, &inputs);
            }
        }
        let out: Rc<[f64]> = out.into();
        cache.set(id, out.clone());
        values.push(Some(out));
    }
    let last = nodes.len() - 1;
    match (nodes[last].op, &values[last]) {
        (Op::Field(c), _) => panel.columns[columns[c]].data.clone(),
        (_, Some(v)) => v.to_vec(),
        _ => unreachable!("the signal is never a constant"),
    }
}
