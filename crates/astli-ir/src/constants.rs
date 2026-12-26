//! What a value is where some of the signals it reads hold a constant: the
//! graph keeps such a signal as the source has it, but an asynchronous reset
//! is only one to a constant.

use std::ops::Range;

use rustc_hash::FxHashMap;

use crate::build::Values;
use crate::follow::overlap;
use crate::{Bits, Direction, Instance, Node, NodeKind, Op, Port, SignalId, Value, ValueId};

/// How many signals that drive one another are followed.
const DEPTH: usize = 64;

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
        let assigned = nodes.iter().map(|node| match node.kind {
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
    /// none are.
    pub fn of(&mut self, values: &mut Values, value: ValueId) -> Option<ValueId> {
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
                    self.held(values, signal, low..low + width).unwrap_or(id)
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
    fn held(&mut self, values: &mut Values, signal: SignalId, bits: Range<u64>) -> Option<ValueId> {
        let mut found = Vec::new();
        for (written, value) in self.writers.get(&signal)? {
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
        let source = values.0[found.first()?.3.index()].source;
        let mut parts = Vec::new();
        let mut low = bits.start;
        for (start, end, from, value) in found {
            if start != low {
                return None;
            }
            let value = self.of(values, value)?;
            parts.push(values.extract(value, start - from, end - start, source));
            low = end;
        }
        parts.reverse();
        (low == bits.end).then(|| values.concat(parts, source))
    }
}
