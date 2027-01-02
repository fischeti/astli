//! One of two modules that are compared, and what drives each of its signals.

use std::borrow::Cow;
use std::collections::BTreeSet;
use std::ops::Range;

use rustc_hash::{FxHashMap, FxHashSet};

use super::joint::Joint;
use super::{Version, bits_of};
use crate::{Direction, Edge, Link, Module, NodeKind, Op, Part, SignalId, Source, Value, ValueId};

/// How many signals that drive one another are looked through.
const DEPTH: usize = 256;

/// What drives some bits of a signal.
struct Driver {
    bits: Range<u64>,
    by: By,
}

#[derive(Clone, Copy)]
enum By {
    Node(usize),
    /// A connection of an instance, from this bit of it on.
    Port {
        instance: usize,
        connection: usize,
        low: u64,
    },
    /// More than one thing drives some of the signal, as it may a net.
    Several,
}

/// The same, as it is compared: nothing by default.
#[derive(Default)]
pub struct Driven {
    /// What holds it, empty if nothing drives it.
    pub what: &'static str,
    /// What it holds, or next will.
    pub value: Option<ValueId>,
    pub clock: Option<(Edge, ValueId)>,
    pub reset: Option<(Edge, ValueId, ValueId)>,
    pub source: Option<Source>,
}

/// One of the two modules.
pub struct Side<'v> {
    pub version: &'v Version<'v>,
    pub module: Cow<'v, Module>,
    /// Before the names of what only it has.
    tag: &'static str,
    /// In the order of the bits, which are apart.
    drivers: Vec<Vec<Driver>>,
    /// All that drive one that [`By::Several`] do.
    several: FxHashMap<SignalId, Vec<By>>,
    pub live: Vec<bool>,
    pub of_name: FxHashMap<Box<str>, SignalId>,
    /// What each instance both have is called in both.
    pub instances: Vec<Option<String>>,
    /// What each signal both have is called in both, and from which bit of that
    /// it is.
    pub shared: Vec<Option<(Box<str>, u64)>>,
    /// Each value in [`Joint`].
    pub made: Vec<Option<ValueId>>,
    /// Whether the signals both have are looked through too, to registers and
    /// inputs, and then the values in [`Joint`] where they are not.
    through: bool,
    others: Vec<Option<ValueId>>,
    open: FxHashSet<SignalId>,
}

impl<'v> Side<'v> {
    pub fn new(version: &'v Version<'v>, module: Cow<'v, Module>, tag: &'static str) -> Side<'v> {
        let mut drivers: Vec<Vec<Driver>> = module.signals.iter().map(|_| Vec::new()).collect();
        let mut add = |part: &Part, by: By| {
            let width = module[part.signal].width().unwrap_or(0);
            // Where it is not known which bits they are, they may be any.
            let bits = bits_of(part, width).unwrap_or(0..width);
            let count = bits.end - bits.start;
            drivers[part.signal.index()].push(Driver { bits, by });
            count
        };
        for (at, node) in module.nodes.iter().enumerate() {
            if node.kind != NodeKind::Simulation {
                for part in &node.uses.writes {
                    add(part, By::Node(at));
                }
            }
        }
        for (instance, it) in module.instances.iter().enumerate() {
            for (connection, it) in it.connections.iter().enumerate() {
                let port = |low| By::Port {
                    instance,
                    connection,
                    low,
                };
                match &it.link {
                    Link::Out(parts) => {
                        let mut low = 0;
                        for part in parts.iter().rev() {
                            low += add(part, port(low));
                        }
                    }
                    Link::Opaque(_) => {
                        for part in &it.uses.writes {
                            add(part, port(0));
                        }
                    }
                    Link::In(_) => {}
                }
            }
        }
        let mut several = FxHashMap::default();
        for (signal, of) in drivers.iter_mut().enumerate() {
            of.retain(|it| !it.bits.is_empty());
            of.sort_by_key(|it| it.bits.start);
            if of.windows(2).any(|it| it[0].bits.end > it[1].bits.start) {
                let signal = SignalId::new(signal);
                several.insert(signal, of.iter().map(|it| it.by).collect());
                let bits = 0..module[signal].width().unwrap_or(0);
                *of = vec![Driver {
                    bits,
                    by: By::Several,
                }];
            }
        }
        let (live, _) = module.read(&module.writers());
        Side {
            tag,
            drivers,
            several,
            live,
            of_name: (module.signals.iter().enumerate())
                .map(|(at, it)| (it.name.clone(), SignalId::new(at)))
                .collect(),
            instances: vec![None; module.instances.len()],
            shared: vec![None; module.signals.len()],
            made: vec![None; module.values.len()],
            through: false,
            others: vec![None; module.values.len()],
            open: FxHashSet::default(),
            version,
            module,
        }
    }

    pub fn width(&self, signal: SignalId) -> u64 {
        self.module[signal].width().unwrap_or(0)
    }

    /// A read of `signal` itself, of which `known` says whether anything may be
    /// taken of what it holds.
    fn itself(
        &self,
        joint: &mut Joint,
        signal: SignalId,
        bits: Range<u64>,
        known: bool,
        source: Source,
    ) -> ValueId {
        let (name, from) = match &self.shared[signal.index()] {
            Some((name, from)) => (name.to_string(), *from),
            None => (format!("{} {}", self.tag, self.module[signal].name), 0),
        };
        let name = if known { name } else { format!("{name} loop") };
        let leaf = joint.leaf(name, known);
        (joint.values).read(leaf, from + bits.start..from + bits.end, source)
    }

    /// What an instance gives at `connection`.
    fn given(&self, instance: usize, connection: usize) -> String {
        let it = &self.module.instances[instance];
        let port = &it.connections[connection].port;
        match &self.instances[instance] {
            Some(name) => format!("{name}.{port}"),
            None => format!("{} {}.{port}", self.tag, it.name),
        }
    }

    pub fn look_through(&mut self, through: bool) {
        if self.through != through {
            self.through = through;
            std::mem::swap(&mut self.made, &mut self.others);
        }
    }

    pub fn is_port(&self, signal: SignalId) -> bool {
        signal.index() < self.module.ports.len()
    }

    /// What drives `bits`, all alike: the thing, and from which bit it has on.
    fn driver(&self, signal: SignalId, bits: &Range<u64>) -> Option<(By, u64)> {
        let drivers = &self.drivers[signal.index()];
        let at = drivers.partition_point(|it| it.bits.end <= bits.start);
        let driver = drivers.get(at).filter(|it| it.bits.start <= bits.start)?;
        Some((driver.by, bits.start - driver.bits.start))
    }

    /// Where what drives `bits` changes.
    pub fn cuts(&self, signal: SignalId, bits: &Range<u64>, cuts: &mut BTreeSet<u64>) {
        let drivers = &self.drivers[signal.index()];
        let from = drivers.partition_point(|it| it.bits.end <= bits.start);
        for driver in &drivers[from..] {
            if driver.bits.start >= bits.end {
                break;
            }
            for cut in [driver.bits.start, driver.bits.end] {
                if bits.contains(&cut) {
                    cuts.insert(cut);
                }
            }
        }
    }

    /// The value of the module `id`, in `joint`.
    pub fn value(&mut self, joint: &mut Joint, id: ValueId) -> ValueId {
        if let Some(made) = self.made[id.index()] {
            return made;
        }
        let mut below = Vec::new();
        let (mut open, mut seen) = (vec![id], FxHashSet::default());
        while let Some(id) = open.pop() {
            if self.made[id.index()].is_none() && seen.insert(id) {
                below.push(id);
                let mut op = self.module[id].op.clone();
                op.operands(|it| open.push(*it));
            }
        }
        below.sort_unstable();
        for id in below {
            let Value {
                mut op,
                width,
                source,
            } = self.module[id].clone();
            let made = match op {
                Op::Read { signal, low } => self.read(joint, signal, low..low + width, source),
                _ => {
                    op.operands(|it| *it = self.made[it.index()].expect("made before"));
                    match op {
                        Op::Mux {
                            arms,
                            other,
                            unique,
                        } => joint.values.choose(arms, other, unique, source),
                        op => joint.values.folded(op, width, source),
                    }
                }
            };
            self.made[id.index()] = Some(joint.settle(made));
        }
        self.made[id.index()].expect("it was made")
    }

    fn read(
        &mut self,
        joint: &mut Joint,
        signal: SignalId,
        bits: Range<u64>,
        source: Source,
    ) -> ValueId {
        if self.shared[signal.index()].is_some() && !self.through {
            return self.itself(joint, signal, bits, true, source);
        }
        let port = self.module.ports.get(signal.index());
        if port.is_some_and(|it| it.direction != Direction::Output) {
            return self.itself(joint, signal, bits, true, source);
        }
        if self.open.len() >= DEPTH || !self.open.insert(signal) {
            return self.itself(joint, signal, bits, false, source);
        }
        let mut cuts = BTreeSet::from([bits.start]);
        self.cuts(signal, &bits, &mut cuts);
        let cuts: Vec<u64> = cuts.into_iter().chain([bits.end]).collect();
        let mut parts: Vec<ValueId> = (cuts.windows(2))
            .map(|cut| self.driven_by(joint, signal, cut[0]..cut[1], source))
            .collect();
        parts.reverse();
        self.open.remove(&signal);
        joint.values.concat(parts, source)
    }

    /// What one thing gives `bits` of `signal`, which a register holds.
    fn driven_by(
        &mut self,
        joint: &mut Joint,
        signal: SignalId,
        bits: Range<u64>,
        source: Source,
    ) -> ValueId {
        let width = bits.end - bits.start;
        let Some((by, low)) = self.driver(signal, &bits) else {
            return joint.values.undef(width, source);
        };
        match by {
            // The same if as many things give it the same values.
            By::Several => {
                let mut values: Vec<String> = (self.several[&signal].clone().into_iter())
                    .map(|by| match by {
                        By::Node(at) => match self.module.nodes[at].kind {
                            NodeKind::Assign(value) => self.value(joint, value).index().to_string(),
                            _ => (self.version.text)(&self.module.nodes[at].source),
                        },
                        By::Port {
                            instance,
                            connection,
                            ..
                        } => self.given(instance, connection),
                        By::Several => unreachable!("one of several is one"),
                    })
                    .collect();
                values.sort_unstable();
                let name = format!("{} of {}", self.part_name(signal), values.join(", "));
                let leaf = joint.leaf(name, false);
                joint.values.read(leaf, bits, source)
            }
            By::Node(at) => match self.module.nodes[at].kind {
                NodeKind::Assign(value) => {
                    let value = self.value(joint, value);
                    joint.values.extract(value, low, width, source)
                }
                NodeKind::Reg { .. } | NodeKind::Latch { .. } => {
                    self.itself(joint, signal, bits, true, source)
                }
                NodeKind::Opaque(_) | NodeKind::Simulation => {
                    let node = &self.module.nodes[at];
                    let text = (self.version.text)(&node.source);
                    let leaf = joint.leaf(format!("{text} {}", self.part_name(signal)), false);
                    joint.values.read(leaf, bits, source)
                }
            },
            By::Port {
                instance,
                connection,
                low: from,
            } => {
                let link = &self.module.instances[instance].connections[connection];
                let known = !matches!(link.link, Link::Opaque(_));
                let low = from + low;
                let leaf = joint.leaf(self.given(instance, connection), known);
                joint.values.read(leaf, low..low + width, source)
            }
        }
    }

    fn part_name(&self, signal: SignalId) -> &str {
        self.shared[signal.index()]
            .as_ref()
            .map_or(&self.module[signal].name, |it| &it.0)
    }

    /// What drives `bits` of `signal`, all of them alike.
    pub fn driven(&mut self, joint: &mut Joint, signal: SignalId, bits: Range<u64>) -> Driven {
        let (at, low) = match self.driver(signal, &bits) {
            Some((By::Node(at), low)) => (at, low),
            None => return Driven::default(),
            Some((by, _)) => {
                let by = if let By::Several = by {
                    self.several[&signal][0]
                } else {
                    by
                };
                let at = match by {
                    By::Port { instance, .. } => self.module.instances[instance].source,
                    By::Node(at) => self.module.nodes[at].source,
                    By::Several => unreachable!("one of several is one"),
                };
                let value = self.driven_by(joint, signal, bits, at);
                return Driven {
                    what: "logic",
                    value: Some(joint.settle(value)),
                    source: Some(at),
                    ..Driven::default()
                };
            }
        };
        // The one that it is known by the name of is compared for it.
        if let Some(register) = self.copied(at)
            && let Some((name, _)) = &self.shared[register.index()]
            && name.as_ref() == self.part_name(signal)
        {
            return self.driven(joint, register, low..low + bits.end - bits.start);
        }
        let node = &self.module.nodes[at];
        let (source, kind) = (node.source, node.kind);
        let width = bits.end - bits.start;
        let mut next = |side: &mut Self, enable: Option<ValueId>, data: ValueId| {
            let data = side.value(joint, data);
            let data = joint.values.extract(data, low, width, source);
            let value = match enable {
                Some(enable) => {
                    let enable = side.value(joint, enable);
                    let held = side.read(joint, signal, bits.clone(), source);
                    let (data, held) = (joint.settle(data), joint.settle(held));
                    joint.values.mux(enable, data, held, source)
                }
                None => data,
            };
            joint.settle(value)
        };
        let (what, value, clock, reset) = match kind {
            NodeKind::Reg {
                clock,
                edge,
                enable,
                data,
                reset,
            } => {
                let value = next(self, enable, data);
                let clock = Some((edge, self.value(joint, clock)));
                let reset = reset.map(|it| {
                    let to = self.value(joint, it.value);
                    let to = joint.values.extract(to, low, width, source);
                    (it.edge, self.value(joint, it.signal), joint.settle(to))
                });
                ("register", value, clock, reset)
            }
            NodeKind::Latch { enable, data } => {
                ("latch", next(self, Some(enable), data), None, None)
            }
            _ => {
                let value = self.driven_by(joint, signal, bits, source);
                ("logic", joint.settle(value), None, None)
            }
        };
        Driven {
            what,
            value: Some(value),
            clock,
            reset,
            source: Some(source),
        }
    }
}

impl Side<'_> {
    /// The register or latch that the node `at` copies all of, if it does no
    /// more.
    fn copied(&self, at: usize) -> Option<SignalId> {
        let node = &self.module.nodes[at];
        let NodeKind::Assign(value) = node.kind else {
            return None;
        };
        let Value { op, width, .. } = &self.module[value];
        let &Op::Read { signal, low: 0 } = op else {
            return None;
        };
        let whole = self.width(signal) == *width && !self.is_port(signal);
        self.register(signal).filter(|_| whole)?;
        Some(signal)
    }

    /// The registers that give bits of `signal`, and which bits: it itself, or
    /// one that only this version has and that it copies.
    pub fn behind(&self, signal: SignalId) -> Vec<(SignalId, Range<u64>)> {
        let of = |it: &Driver| {
            let By::Node(at) = it.by else { return None };
            let held = match self.copied(at) {
                Some(register) if self.shared[register.index()].is_none() => register,
                Some(_) => return None,
                None => matches!(
                    self.module.nodes[at].kind,
                    NodeKind::Reg { .. } | NodeKind::Latch { .. }
                )
                .then_some(signal)?,
            };
            Some((held, it.bits.clone()))
        };
        self.drivers[signal.index()].iter().filter_map(of).collect()
    }

    /// What `signal` is if a register or a latch gives it its value, and where
    /// that is.
    pub fn register(&self, signal: SignalId) -> Option<(&'static str, Source)> {
        (self.drivers[signal.index()].iter()).find_map(|it| {
            let By::Node(at) = it.by else { return None };
            let node = &self.module.nodes[at];
            match node.kind {
                NodeKind::Reg { .. } => Some(("register", node.source)),
                NodeKind::Latch { .. } => Some(("latch", node.source)),
                _ => None,
            }
        })
    }

    /// The registers and latches that only it has.
    pub fn only(&self) -> Vec<SignalId> {
        (0..self.module.signals.len())
            .filter(|&at| self.live[at] && self.shared[at].is_none())
            .map(SignalId::new)
            .filter(|&it| self.register(it).is_some())
            .collect()
    }
}
