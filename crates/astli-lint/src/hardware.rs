//! What the hardware rules read: where the resets and clocks of what the
//! tops build are used and made, found on the word IR.
//!
//! A reset is known by what a register takes as its asynchronous reset, and
//! what an opaque node does with one is not known, so nothing is said of it.

use astli_ir::{
    Binary, Clocks, InstanceId, Link, Made, Module, Modules, Nets, Node, NodeKind, Op, SignalId,
    Source, ValueId,
};
use astli_sema::{Built, Elaboration};
use astli_text::Span;
use rustc_hash::FxHashSet;

/// What the hardware rules read of one file, each finding once however many
/// modules it is built in.
#[derive(Debug, Clone, Default)]
pub(crate) struct Hardware {
    pub resets: Vec<ResetUse>,
    pub clocks: Vec<MadeClock>,
}

/// A use of a reset, or a register that has none.
#[derive(Debug, Clone)]
pub(crate) struct ResetUse {
    pub at: Span,
    /// The first instance it is found in.
    pub path: String,
    pub kind: ResetKind,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub(crate) enum ResetKind {
    /// The signal is an operand of logic.
    Read { reset: Box<str> },
    /// Logic that reads no reset gives one.
    Driven,
    /// The signal enables a register it does not reset.
    Enables { reset: Box<str>, register: Box<str> },
    /// The signal resets a register at its clock's edge.
    Synchronous { reset: Box<str> },
    /// The signal resets a register asynchronously, as every reset does one.
    Asynchronous { reset: Box<str> },
    /// Nothing resets the register asynchronously, nor is a signal known to
    /// at its clock's edge, and it is no memory. It is named where a reset
    /// enables it, as what its process leaves out.
    Missing { register: Option<Box<str>> },
}

/// A clock that is not another one carried on.
#[derive(Debug, Clone)]
pub(crate) struct MadeClock {
    pub at: Span,
    pub path: String,
    pub kind: ClockKind,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub(crate) enum ClockKind {
    /// By an operator, as a gate.
    Logic,
    /// By a choice between signals.
    Mux,
    /// It is what the register or latch holds.
    Register { register: Box<str> },
}

/// What the hardware rules read of each file, by its index, in what `built`
/// builds.
pub(crate) fn read(elaboration: &Elaboration, built: &Built) -> Vec<Hardware> {
    let clocks = Clocks::new(&Modules::new(elaboration, built));
    let path = |at: InstanceId| {
        let top = std::iter::successors(Some(at), |&at| clocks.parent(at)).last();
        let top = clocks.module(top.expect("it is its own")).definition;
        let top = &elaboration.design().symbol(top).name.text;
        match clocks.path(at) {
            below if below.is_empty() => top.to_string(),
            below => format!("{top}.{below}"),
        }
    };
    let mut found = vec![Hardware::default(); elaboration.design().files().count()];
    let mut first = vec![None; clocks.modules().len()];
    for at in clocks.instances() {
        first[clocks.module(at).id.index()].get_or_insert(at);
    }
    let mut seen = FxHashSet::default();
    let modules = clocks.modules().iter().zip(first);
    for ((module, first), nets) in modules.zip(clocks.reset_nets()) {
        let Some(first) = first else {
            continue;
        };
        for (source, at, kind) in Resets::new(module, first, &nets).uses() {
            if seen.insert((source.file, source.span, kind.clone())) {
                let (at, path) = (source.span, path(at));
                found[source.file.index()]
                    .resets
                    .push(ResetUse { at, path, kind });
            }
        }
    }
    let mut seen = FxHashSet::default();
    for (module, nets) in clocks.modules().iter().zip(clocks.clock_nets()) {
        for (made, at) in nets.made {
            let (source, kind) = clock(module, made);
            if seen.insert((source.file, source.span, kind.clone())) {
                let (at, path) = (source.span, path(at));
                found[source.file.index()]
                    .clocks
                    .push(MadeClock { at, path, kind });
            }
        }
    }
    found
}

fn clock(module: &Module, made: Made) -> (Source, ClockKind) {
    match made {
        Made::Logic(value) => {
            let kind = match selects(module, value) {
                true => ClockKind::Mux,
                false => ClockKind::Logic,
            };
            (module[value].source, kind)
        }
        Made::Register(node) => {
            let node = &module.nodes[node];
            let register = held(module, node);
            (node.source, ClockKind::Register { register })
        }
    }
}

/// The name of what a register or a latch drives.
fn held(module: &Module, node: &Node) -> Box<str> {
    module[node.uses.writes[0].signal].name.clone()
}

/// Whether `value` is one of several signals, none of them a constant, which
/// would make it a gate.
fn selects(module: &Module, value: ValueId) -> bool {
    match module[value].op {
        Op::Mux { then, other, .. } => !constant(module, then) && !constant(module, other),
        Op::Pick { of, .. } => !constant(module, of),
        _ => false,
    }
}

fn constant(module: &Module, value: ValueId) -> bool {
    match &module[value].op {
        Op::Constant(_) | Op::Undef => true,
        Op::Not(of) | Op::Extract { of, .. } => constant(module, *of),
        Op::Concat(parts) => parts.iter().all(|&part| constant(module, part)),
        _ => false,
    }
}

fn operands(op: &Op) -> Vec<ValueId> {
    match op {
        Op::Constant(_) | Op::Undef | Op::Read { .. } => vec![],
        Op::Not(of) | Op::Parity(of) | Op::Extract { of, .. } => vec![*of],
        Op::Binary { lhs, rhs, .. } => vec![*lhs, *rhs],
        Op::Mux {
            select,
            then,
            other,
        } => vec![*select, *then, *other],
        Op::Concat(parts) => parts.clone(),
        Op::Pick { of, at } => vec![*of, *at],
        Op::Put { of, at, with } => vec![*of, *at, *with],
    }
}

/// Where a reset is used, in the first instance it is, and how.
type Use = (Source, InstanceId, ResetKind);

/// The resets of a module, and what its values make of them.
struct Resets<'m> {
    module: &'m Module,
    /// The first instance of it.
    first: InstanceId,
    nets: &'m Nets,
    /// The read of a reset that each value has among its bits, unchanged or
    /// inverted.
    carried: Vec<Option<ValueId>>,
    /// The signals that something in the module reads, or its ports are.
    read: FxHashSet<SignalId>,
}

impl<'m> Resets<'m> {
    fn new(module: &'m Module, first: InstanceId, nets: &'m Nets) -> Resets<'m> {
        let connections = module.instances.iter().flat_map(|it| &it.connections);
        let read = (module.nodes.iter().map(|it| &it.uses))
            .chain(connections.map(|it| &it.uses))
            .flat_map(|uses| &uses.reads)
            .map(|part| part.signal)
            .chain(module.ports.iter().map(|port| port.signal))
            .collect();
        let mut resets = Resets {
            module,
            first,
            nets,
            carried: Vec::with_capacity(module.values.len()),
            read,
        };
        // Each value stands after those it is made of.
        for value in (0..module.values.len()).map(ValueId::new) {
            let carried = resets.carry(value);
            resets.carried.push(carried);
        }
        resets
    }

    fn carry(&self, value: ValueId) -> Option<ValueId> {
        let module = self.module;
        match module[value].op {
            Op::Read { signal, low } => (low..low + module[value].width)
                .all(|bit| self.nets.carries(signal, bit).is_some())
                .then_some(value),
            Op::Not(_) | Op::Extract { .. } | Op::Concat(_) => self.among(value),
            // `rst_ni == 0` tests it.
            Op::Binary {
                op: Binary::Eq | Binary::Ne,
                lhs,
                rhs,
            } => match (constant(module, lhs), constant(module, rhs)) {
                (false, true) if self.alone(lhs) => self.carried[lhs.index()],
                (true, false) if self.alone(rhs) => self.carried[rhs.index()],
                _ => None,
            },
            _ => None,
        }
    }

    /// Whether `node` is no hardware: it writes what nothing reads, by an
    /// `assign`, or a constant at a clock's edge, as a loop leaves its
    /// counter.
    fn idle(&self, node: &Node) -> bool {
        let given = match node.kind {
            NodeKind::Assign(_) => true,
            NodeKind::Reg { data, .. } => constant(self.module, data),
            _ => false,
        };
        given && !(node.uses.writes.iter()).any(|part| self.read.contains(&part.signal))
    }

    /// The first reset among the operands of `value`.
    fn among(&self, value: ValueId) -> Option<ValueId> {
        let operands = operands(&self.module[value].op);
        operands.into_iter().find_map(|of| self.carried[of.index()])
    }

    /// Whether at most one bit of `value` is no constant.
    fn alone(&self, value: ValueId) -> bool {
        match &self.module[value].op {
            Op::Concat(parts) => {
                let mut open = parts.iter().filter(|&&part| !constant(self.module, part));
                open.next().is_none_or(|&part| self.alone(part)) && open.next().is_none()
            }
            _ => self.module[value].width == 1,
        }
    }

    /// The name of the reset that `read` reads, and where it is one.
    fn reset(&self, read: ValueId) -> (Box<str>, InstanceId) {
        let Op::Read { signal, low } = self.module[read].op else {
            unreachable!("only a read is a reset");
        };
        let at = self.nets.carries(signal, low).expect("it is a reset");
        (self.module[signal].name.clone(), at)
    }

    /// Each use of a reset but as the reset of a latch, each made by logic,
    /// and each register without one.
    fn uses(&self) -> Vec<Use> {
        let mut judged = self.unread();
        let mut found = self.registers(&mut judged);
        self.logic(&judged, &mut found);
        found
    }

    /// Each register that a reset resets or enables, or that has none. What
    /// makes it do so is judged, and is no other use of it.
    fn registers(&self, judged: &mut [bool]) -> Vec<Use> {
        let module = self.module;
        let mut found = Vec::new();
        for node in module.nodes.iter().filter(|node| !self.idle(node)) {
            if let NodeKind::Reg {
                reset: Some(reset), ..
            } = node.kind
                && let Some(read) = self.carried[reset.signal.index()]
            {
                let (reset, at) = self.reset(read);
                found.push((node.source, at, ResetKind::Asynchronous { reset }));
            }
            let (enable, data, register) = match node.kind {
                NodeKind::Reg { enable, data, .. } => (enable, data, true),
                NodeKind::Latch { enable, data } => (Some(enable), data, false),
                _ => continue,
            };
            let given = self.resetting(data, judged).or_else(|| {
                let enable = enable.filter(|_| constant(module, data))?;
                self.carried[enable.index()]
            });
            if let Some(read) = given {
                if let Some(enable) = enable {
                    self.enabling(enable, judged);
                }
                if register {
                    let (reset, at) = self.reset(read);
                    found.push((node.source, at, ResetKind::Synchronous { reset }));
                }
            } else if register {
                let by = enable.and_then(|enable| match module[enable].op {
                    Op::Binary {
                        op: Binary::And, ..
                    } => self.among(enable),
                    _ => self.carried[enable.index()],
                });
                if matches!(node.kind, NodeKind::Reg { reset: None, .. })
                    && !self.memory(node, data)
                {
                    let register = by.map(|_| held(module, node));
                    found.push((node.source, self.first, ResetKind::Missing { register }));
                }
                if let (Some(enable), Some(read)) = (enable, by) {
                    judged[enable.index()] = true;
                    let register = held(module, node);
                    let (reset, at) = self.reset(read);
                    found.push((node.source, at, ResetKind::Enables { reset, register }));
                }
            }
        }
        found
    }

    /// Whether `node` is a memory, which has no reset to take: it is given
    /// `data`, what it holds but where an index picks.
    fn memory(&self, node: &Node, data: ValueId) -> bool {
        let module = self.module;
        let held = node.uses.writes[0].signal;
        let mut seen = FxHashSet::default();
        let mut open = vec![data];
        while let Some(value) = open.pop() {
            if !seen.insert(value) {
                continue;
            }
            match module[value].op {
                Op::Put { of, .. } => match module[of].op {
                    Op::Read { signal, .. } if signal == held => return true,
                    _ => open.push(of),
                },
                Op::Mux { then, other, .. } => open.extend([then, other]),
                Op::Extract { of, .. } => open.push(of),
                Op::Concat(ref parts) => open.extend(parts),
                _ => {}
            }
        }
        false
    }

    /// Each operation not `judged` that reads a reset or makes one.
    fn logic(&self, judged: &[bool], found: &mut Vec<Use>) {
        let module = self.module;
        for value in (0..module.values.len()).map(ValueId::new) {
            let copies = matches!(
                module[value].op,
                Op::Not(_) | Op::Extract { .. } | Op::Concat(_)
            );
            if copies || judged[value.index()] || self.carried[value.index()].is_some() {
                continue;
            }
            let made = self.nets.made.get(&Made::Logic(value));
            // A reset may be chosen, as for a scan test, while nothing
            // depends on it.
            if made.is_some() && selects(module, value) {
                continue;
            }
            if let Some(read) = self.among(value) {
                let (reset, at) = self.reset(read);
                found.push((module[read].source, at, ResetKind::Read { reset }));
            } else if let Some(&at) = made {
                found.push((module[value].source, at, ResetKind::Driven));
            }
        }
    }

    /// Which values only what is idle is computed from, as
    /// `assign unused = ^{cfg_i, rst_ni};` marks its operands used.
    fn unread(&self) -> Vec<bool> {
        let module = self.module;
        let mut open = Vec::new();
        for node in module.nodes.iter().filter(|node| !self.idle(node)) {
            match node.kind {
                NodeKind::Assign(value) => open.push(value),
                NodeKind::Reg {
                    clock,
                    enable,
                    data,
                    reset,
                    ..
                } => {
                    open.extend([clock, data]);
                    open.extend(enable);
                    open.extend(reset.iter().flat_map(|it| [it.signal, it.value]));
                }
                NodeKind::Latch { enable, data } => open.extend([enable, data]),
                NodeKind::Opaque(_) | NodeKind::Simulation => {}
            }
        }
        let connections = module.instances.iter().flat_map(|it| &it.connections);
        open.extend(connections.filter_map(|it| match it.link {
            Link::In(value) => Some(value),
            _ => None,
        }));
        let mut unread = vec![true; module.values.len()];
        while let Some(value) = open.pop() {
            if std::mem::replace(&mut unread[value.index()], false) {
                open.extend(operands(&module[value].op));
            }
        }
        unread
    }

    /// The reset that gives `data` a constant, and marks the choices it does
    /// so by as judged.
    fn resetting(&self, data: ValueId, judged: &mut [bool]) -> Option<ValueId> {
        let mut found = None;
        let mut seen = FxHashSet::default();
        let mut open = vec![data];
        while let Some(value) = open.pop() {
            if !seen.insert(value) {
                continue;
            }
            match self.module[value].op {
                Op::Mux {
                    select,
                    then,
                    other,
                } => {
                    let gives = [then, other].iter().any(|&arm| constant(self.module, arm));
                    if let Some(read) = self.carried[select.index()].filter(|_| gives) {
                        judged[value.index()] = true;
                        found = Some(read);
                    }
                    open.extend([then, other]);
                }
                Op::Extract { of, .. } => open.push(of),
                Op::Concat(ref parts) => open.extend(parts),
                _ => {}
            }
        }
        found
    }

    /// Marks as judged what `enable` makes of the reset that also gives the
    /// data, as a register that is being reset is loaded.
    fn enabling(&self, enable: ValueId, judged: &mut [bool]) {
        let mut open = vec![enable];
        while let Some(value) = open.pop() {
            let chooses = matches!(
                self.module[value].op,
                Op::Mux { .. }
                    | Op::Binary {
                        op: Binary::And | Binary::Or,
                        ..
                    }
            );
            if chooses && !std::mem::replace(&mut judged[value.index()], true) {
                open.extend(operands(&self.module[value].op));
            }
        }
    }
}
