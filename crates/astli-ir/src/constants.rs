//! What a value is where some of the signals it reads hold a constant: the
//! graph keeps such a signal as the source has it, but a flip-flop resets
//! asynchronously only to a constant.

use std::ops::Range;
use std::sync::{Mutex, OnceLock};

use astli_sema::{Bits as Word, ChildKind};
use rustc_hash::FxHashMap;

use crate::build::Values;
use crate::follow::overlap;
use crate::{
    Bits, Direction, Instance, Link, Module, ModuleId, Modules, Node, NodeKind, Of, Op, Port,
    SignalId, Source, Value, ValueId,
};

/// How many signals that drive one another are followed.
const DEPTH: usize = 64;

/// The constant a port is given by whatever instantiates the module.
type Outside<'a> = dyn Fn(SignalId) -> Option<Word> + 'a;

/// What is known of what the inputs of modules are given.
#[derive(Default)]
pub(crate) struct Given {
    /// The modules that instantiate each: `None` where not all are known, as
    /// of a top.
    parents: OnceLock<Vec<Option<Vec<ModuleId>>>>,
    /// The constant each input asked for is given by every instance.
    found: Mutex<FxHashMap<(ModuleId, SignalId), Option<Word>>>,
}

impl Modules<'_> {
    /// Gives each asynchronous reset of `module` the constant its value is
    /// in every instance of the module, if it is one: an input it reads may
    /// be given the same constant by each. What the graph says of such a
    /// register holds in this design alone.
    pub fn settle_resets(&self, module: &mut Module) {
        let resets = |module: &mut Module, f: &mut dyn FnMut(&mut ValueId)| {
            for node in &mut module.nodes {
                if let NodeKind::Reg {
                    reset: Some(reset), ..
                } = &mut node.kind
                {
                    f(&mut reset.value);
                }
            }
        };
        let mut varying = Vec::new();
        resets(module, &mut |value| varying.push(*value));
        varying.retain(|&value| !module.is_constant(value));
        if varying.is_empty() {
            return;
        }
        let constants = self.constants(module, &varying, &[]);
        let constants: FxHashMap<_, _> = varying.into_iter().zip(constants).collect();
        resets(module, &mut |value| {
            if let Some(&Some(constant)) = constants.get(value) {
                *value = constant;
            }
        });
    }

    /// The constant each of `of` is in every instance of `module`, which the
    /// modules `below` stand in.
    fn constants(
        &self,
        module: &mut Module,
        of: &[ValueId],
        below: &[ModuleId],
    ) -> Vec<Option<ValueId>> {
        let mut values = Values::default();
        values.0 = std::mem::take(&mut module.values);
        let mut constants = Constants::new(&module.ports, &module.nodes, &module.instances);
        let below = [below, &[module.id]].concat();
        let outside = |signal: SignalId| self.given(module, signal, &below);
        let found = (of.iter())
            .map(|&value| constants.of(&mut values, value, &outside))
            .collect();
        module.values = values.0;
        found
    }

    /// The constant that every instance of `module` gives its input
    /// `signal`.
    fn given(&self, module: &Module, signal: SignalId, below: &[ModuleId]) -> Option<Word> {
        let key = (module.id, signal);
        if let Some(found) = self.given.found.lock().unwrap().get(&key) {
            return found.clone();
        }
        let found = self.given_by_all(module, signal, below);
        self.given.found.lock().unwrap().insert(key, found.clone());
        found
    }

    fn given_by_all(&self, module: &Module, signal: SignalId, below: &[ModuleId]) -> Option<Word> {
        let width = u32::try_from(module[signal].width()?).ok()?;
        let parents = self.given.parents.get_or_init(|| self.parents());
        let mut same = None;
        for &parent in parents[module.id.index()].as_ref()? {
            // One that stands in itself never ends.
            if below.contains(&parent) {
                return None;
            }
            let mut parent = self.lower(parent);
            let mut given = Vec::new();
            for instance in &parent.instances {
                if instance.of == Of::Module(module.id) {
                    let mut connections = instance.connections.iter();
                    let connection = connections.find(|it| it.port == module[signal].name)?;
                    let Link::In(value) = connection.link else {
                        return None;
                    };
                    given.push(value);
                }
            }
            for constant in self.constants(&mut parent, &given, below) {
                let Op::Constant(all) = &parent[constant?].op else {
                    return None;
                };
                // Each element of an array has bits of its own.
                for low in (0..all.width()).step_by(width as usize) {
                    let one = all.slice(low.into(), width);
                    if *same.get_or_insert_with(|| one.clone()) != one {
                        return None;
                    }
                }
            }
        }
        same
    }

    /// [`Given::parents`].
    fn parents(&self) -> Vec<Option<Vec<ModuleId>>> {
        let mut parents = vec![Some(Vec::new()); self.len()];
        for (at, frame) in self.built.frames().iter().enumerate() {
            for child in self.elaboration.children(frame.body).iter() {
                let ChildKind::Instance { body, certain, .. } = child.kind else {
                    continue;
                };
                let Some(id) = (self.built.frame_of(body)).and_then(|it| self.of_frame(it)) else {
                    continue;
                };
                let of = &mut parents[id.index()];
                match self.of_frame(at).filter(|_| certain) {
                    Some(parent) => of.iter_mut().for_each(|it| it.push(parent)),
                    None => *of = None,
                }
            }
        }
        for of in parents.iter_mut().flatten() {
            of.sort_unstable();
            of.dedup();
        }
        for top in self.tops() {
            parents[top.index()] = None;
        }
        parents
    }
}

pub(crate) struct Constants {
    /// What writes each signal: where, and the value it assigns if it does no
    /// more than that.
    writers: FxHashMap<SignalId, Vec<(Bits, Option<ValueId>)>>,
    /// The constant each value followed is, `None` while it is.
    followed: FxHashMap<ValueId, Option<ValueId>>,
    depth: usize,
}

impl Constants {
    pub fn new(ports: &[Port], nodes: &[Node], instances: &[Instance]) -> Constants {
        // What a port may be given from outside, nothing here says.
        let mut writers: FxHashMap<_, Vec<_>> = (ports.iter())
            .filter(|port| port.direction != Direction::Output)
            .map(|port| (port.signal, vec![(Bits::All, None)]))
            .collect();
        let assigned = (nodes.iter())
            .filter(|node| node.kind != NodeKind::Simulation)
            .map(|node| match node.kind {
                NodeKind::Assign(value) => (&node.uses, Some(value)),
                _ => (&node.uses, None),
            });
        let connected = (instances.iter())
            .flat_map(|it| &it.connections)
            .map(|it| (&it.uses, None));
        for (uses, value) in assigned.chain(connected) {
            for part in &uses.writes {
                let of = writers.entry(part.signal).or_default();
                of.push((part.bits.clone(), value));
            }
        }
        Constants {
            writers,
            followed: FxHashMap::default(),
            depth: 0,
        }
    }

    /// The constant `value` is, if it is one whatever the signals that hold
    /// none are. `outside` tells the constant an input is given.
    pub fn of(
        &mut self,
        values: &mut Values,
        value: ValueId,
        outside: &Outside,
    ) -> Option<ValueId> {
        if let Some(&known) = self.followed.get(&value) {
            return known;
        }
        // A signal that drives itself is none.
        self.followed.insert(value, None);
        if self.depth == DEPTH {
            return None;
        }
        self.depth += 1;
        let mut below = values.below(value);
        below.sort_unstable();
        let mut made: FxHashMap<ValueId, ValueId> = FxHashMap::default();
        for id in below {
            let Value {
                mut op,
                width,
                source,
            } = values.0[id.index()].clone();
            let is = match op {
                Op::Read { signal, low } => {
                    let bits = low..low + width;
                    self.held(values, signal, bits, source, outside)
                        .unwrap_or(id)
                }
                _ => {
                    op.operands(|operand| *operand = made[operand]);
                    values.folded(op, width, source)
                }
            };
            made.insert(id, is);
        }
        self.depth -= 1;
        let constant = Some(made[&value]).filter(|&it| values.is_constant(it));
        self.followed.insert(value, constant);
        constant
    }

    /// The constant that `bits` of `signal` hold, each driven once.
    fn held(
        &mut self,
        values: &mut Values,
        signal: SignalId,
        bits: Range<u64>,
        source: Source,
        outside: &Outside,
    ) -> Option<ValueId> {
        let writers = self.writers.get(&signal)?;
        if let [(Bits::All, None)] = writers[..] {
            let given = values.constant(outside(signal)?, source);
            return Some(values.extract(given, bits.start, bits.end - bits.start, source));
        }
        let mut found = Vec::new();
        for (written, value) in writers {
            let from = match written {
                Bits::All => 0..u64::MAX,
                Bits::Range(range) => range.clone(),
                Bits::Some => return None,
            };
            if let Some(both) = overlap(&from, &bits) {
                found.push((both.start, both.end, from.start, (*value)?));
            }
        }
        found.sort_unstable();
        let mut parts = Vec::new();
        let mut low = bits.start;
        for (start, end, from, value) in found {
            if start != low {
                return None;
            }
            let value = self.of(values, value, outside)?;
            parts.push(values.extract(value, start - from, end - start, source));
            low = end;
        }
        parts.reverse();
        (low == bits.end).then(|| values.concat(parts, source))
    }
}
