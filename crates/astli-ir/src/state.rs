//! How many bits a module holds, in registers and in latches.

use rustc_hash::FxHashSet;

use crate::{Direction, Module, Node, NodeKind, Op, SignalId, ValueId};

/// The bits that a module holds itself, without its instances.
///
/// What no hardware reads is not among them, as synthesis removes it: the
/// copy of a memory that an assertion compares with, or a temporary that an
/// `always_comb` leaves as a latch. A signal counts as read as a whole.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct State {
    /// Flip-flops, those of arrays too.
    pub flops: u64,
    /// The flip-flops of registers that are written by rows, at an index that
    /// is no constant: a memory, or the storage of a FIFO.
    pub arrays: u64,
    pub latches: u64,
}

impl Module {
    /// How many bits it holds. What an [`Opaque`](NodeKind::Opaque) node
    /// holds is not known, so not in it.
    pub fn state(&self) -> State {
        let writers = self.writers();
        let (_, nodes) = self.read(&writers);
        let mut state = State::default();
        for node in (0..nodes.len()).filter(|&at| nodes[at]) {
            match self.nodes[node].kind {
                NodeKind::Reg { data, .. } => {
                    let bits = self[data].width;
                    state.flops += bits;
                    if self.by_rows(&self.nodes[node], data, &writers) {
                        state.arrays += bits;
                    }
                }
                NodeKind::Latch { data, .. } => state.latches += self[data].width,
                _ => {}
            }
        }
        state
    }

    /// The nodes that write each signal, but for simulation alone.
    pub(crate) fn writers(&self) -> Vec<Vec<usize>> {
        let mut writers = vec![Vec::new(); self.signals.len()];
        for (at, node) in self.nodes.iter().enumerate() {
            if node.kind != NodeKind::Simulation {
                for part in &node.uses.writes {
                    writers[part.signal.index()].push(at);
                }
            }
        }
        writers
    }

    /// Which signals reach an output, an instance, or something that may do
    /// anything with them, and which nodes write those.
    pub(crate) fn read(&self, writers: &[Vec<usize>]) -> (Vec<bool>, Vec<bool>) {
        let leaves = |node: &&Node| {
            matches!(node.kind, NodeKind::Opaque(_))
                || node.kind != NodeKind::Simulation && node.uses.writes_beyond
        };
        let nodes = self.nodes.iter().filter(leaves).map(|node| &node.uses);
        let connections = self.instances.iter().flat_map(|it| &it.connections);
        let ports = self.ports.iter();
        let mut open: Vec<SignalId> = (nodes.chain(connections.map(|it| &it.uses)))
            .flat_map(|uses| uses.reads.iter().map(|part| part.signal))
            .chain(
                ports
                    .filter(|it| it.direction != Direction::Input)
                    .map(|it| it.signal),
            )
            .collect();
        let mut seen = vec![false; self.signals.len()];
        let mut reached = vec![false; self.nodes.len()];
        while let Some(signal) = open.pop() {
            if std::mem::replace(&mut seen[signal.index()], true) {
                continue;
            }
            for &node in &writers[signal.index()] {
                if !std::mem::replace(&mut reached[node], true) {
                    open.extend(self.nodes[node].uses.reads.iter().map(|part| part.signal));
                }
            }
        }
        (seen, reached)
    }

    /// Whether `data` is an array with a row of it replaced, here or in the
    /// logic that gives the register its next value, as
    /// `mem_d = mem_q; mem_d[at] = row;` does. An array of which a part is
    /// reset is several registers, so its signal says how large it is.
    fn by_rows(&self, register: &Node, data: ValueId, writers: &[Vec<usize>]) -> bool {
        let signals = register.uses.writes.iter().map(|it| it.signal);
        let held = signals.filter_map(|it| self[it].width()).max();
        let (mut open, mut seen) = (vec![data], FxHashSet::default());
        while let Some(value) = open.pop() {
            if !seen.insert(value) {
                continue;
            }
            match &self[value].op {
                // With rows of a bit it is a vector, and with one row it is
                // read from an array instead.
                Op::Put { row, .. } if *row > 1 && Some(*row) < held => return true,
                Op::Put { of, .. } | Op::Extract { of, .. } => open.push(*of),
                Op::Mux { arms, other, .. } => {
                    open.extend(arms.iter().map(|arm| arm.then));
                    open.push(*other);
                }
                Op::Concat(parts) => open.extend(parts),
                Op::Read { signal, .. } => {
                    let drivers = writers[signal.index()].iter();
                    open.extend(drivers.filter_map(|&at| match self.nodes[at].kind {
                        NodeKind::Assign(value) => Some(value),
                        _ => None,
                    }));
                }
                _ => {}
            }
        }
        false
    }
}
