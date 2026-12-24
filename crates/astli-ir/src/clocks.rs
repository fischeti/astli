//! Where the clock and the reset of each register begin.

use std::collections::BTreeMap;
use std::ops::Range;
use std::sync::Arc;

use rayon::prelude::*;
use rustc_hash::{FxHashMap, FxHashSet};

use crate::crossings::{Known, Marks, RegisterId};
use crate::follow::{Fixed, How, behind, copied, fixed, overlap};
use crate::{
    Bits, Connection, Direction, Edge, Instance, Link, Module, ModuleId, Modules, Node, NodeKind,
    Of, Op, Part, SignalId, ValueId,
};

/// An instance the tops build, by its place in a [`Clocks`]: each top, and
/// each element of an array.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct InstanceId(u32);

impl InstanceId {
    pub(crate) fn index(self) -> usize {
        self.0 as usize
    }
}

/// A register or a latch of an instance.
#[derive(Debug, Clone)]
pub struct Register {
    /// Its place in [`Module::nodes`].
    pub node: usize,
    /// What its clock begins at, or a latch's enable, in order: nothing
    /// where that is a constant or is not connected.
    pub clock: Arc<[Reach]>,
    /// What its asynchronous reset begins at, if it has one.
    pub reset: Option<Arc<[Reach]>>,
}

/// Where a clock or a reset begins.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Origin {
    /// Bits of a signal: an input of a top, a signal no hardware drives, or
    /// one that something not lowered does, as a PLL's output is.
    Signal {
        instance: InstanceId,
        signal: SignalId,
        bits: Range<u64>,
    },
    /// The output of a register or a latch, by its node. A reset may begin
    /// at one; a clock begins where that register's clock does instead.
    Register { instance: InstanceId, node: usize },
}

/// One origin of a clock or a reset, and what stands between on any of the
/// ways from it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Reach {
    pub origin: Origin,
    how: How,
}

impl Reach {
    /// The edge of the origin that a register loads at, that opens a latch or
    /// that asserts a reset; `None` where either may, as of a divided clock's.
    pub fn edge(&self) -> Option<Edge> {
        self.how.edge()
    }

    /// Whether a gate or other logic stands between.
    pub fn logic(&self) -> bool {
        self.how.has(How::LOGIC)
    }

    /// Whether a choice between signals stands between.
    pub fn mux(&self) -> bool {
        self.how.has(How::MUX)
    }

    /// Whether a register or a latch stands between, as in a divider, the
    /// enable of a clock gate or a reset synchronizer.
    pub fn state(&self) -> bool {
        self.how.has(How::STATE)
    }

    /// Whether something not lowered drives the origin, so that it may follow
    /// any other.
    pub fn opaque(&self) -> bool {
        self.how.has(How::OPAQUE)
    }

    /// Whether it only selects which other origin is used, as the select of a
    /// clock mux does.
    pub fn selects(&self) -> bool {
        !self.how.has(How::CARRIED)
    }
}

struct Placed {
    module: ModuleId,
    parent: Option<InstanceId>,
    /// The instance of the parent it is, by its place in
    /// [`Module::instances`], and which element of it.
    of: (usize, u64),
    /// The first element of each of its instances: `None` for one of
    /// an unknown module, an unknown number, or a module it stands in.
    children: Vec<Option<InstanceId>>,
}

/// What may drive a signal: a node, or a connection of an instance, each by
/// its place.
#[derive(Clone, Copy, PartialEq)]
enum Driver {
    Node(usize),
    Instance(usize, usize),
}

/// The tree the tops build, in which each register's clock and reset are
/// followed back to where they begin.
///
/// What something not lowered drives is an origin, whatever that reads, so
/// two clocks are never taken for one because something between them was not
/// understood.
pub struct Clocks {
    modules: Vec<Module>,
    /// What may drive each signal of each module.
    drivers: Vec<Vec<Vec<Driver>>>,
    /// Each after its parent.
    placed: Vec<Placed>,
    /// What the design does not say, for the caller to add.
    pub known: Known,
}

impl Clocks {
    pub fn new(modules: &Modules) -> Clocks {
        let tops = modules.tops();
        let modules = modules.each(|module| module);
        let mut clocks = Clocks {
            drivers: modules.iter().map(drivers).collect(),
            placed: Vec::new(),
            known: Known::default(),
            modules,
        };
        for top in tops {
            clocks.place(top, None, (0, 0));
        }
        let mut next = 0;
        while next < clocks.placed.len() {
            clocks.children(InstanceId(next as u32));
            next += 1;
        }
        clocks
    }

    fn place(&mut self, module: ModuleId, parent: Option<InstanceId>, of: (usize, u64)) {
        self.placed.push(Placed {
            module,
            parent,
            of,
            children: Vec::new(),
        });
    }

    fn children(&mut self, at: InstanceId) {
        let mut children = Vec::new();
        for place in 0..self.module(at).instances.len() {
            let instance = &self.module(at).instances[place];
            let known = match (&instance.of, count(instance)) {
                (&Of::Module(id), Some(count)) if !self.within(at, id) => Some((id, count)),
                _ => None,
            };
            children.push(known.map(|_| InstanceId(self.placed.len() as u32)));
            if let Some((id, count)) = known {
                (0..count).for_each(|element| self.place(id, Some(at), (place, element)));
            }
        }
        self.placed[at.index()].children = children;
    }

    /// Whether `at` is of `module` or stands in an instance of it: the tree
    /// of a module that holds itself never ends.
    fn within(&self, at: InstanceId, module: ModuleId) -> bool {
        let mut up = Some(at);
        while let Some(at) = up {
            if self.placed[at.index()].module == module {
                return true;
            }
            up = self.parent(at);
        }
        false
    }

    /// Every module, each in its place.
    pub fn modules(&self) -> &[Module] {
        &self.modules
    }

    /// Each instance, a top or one after what holds it.
    pub fn instances(&self) -> impl Iterator<Item = InstanceId> + use<> {
        (0..self.placed.len() as u32).map(InstanceId)
    }

    pub fn module(&self, instance: InstanceId) -> &Module {
        &self.modules[self.placed[instance.index()].module.index()]
    }

    /// What holds `instance`; `None` for a top.
    pub fn parent(&self, instance: InstanceId) -> Option<InstanceId> {
        self.placed[instance.index()].parent
    }

    /// What holds `instance`, and its place among the instances there.
    pub(crate) fn held_by(&self, instance: InstanceId) -> Option<(InstanceId, usize)> {
        let Placed { parent, of, .. } = &self.placed[instance.index()];
        parent.map(|parent| (parent, of.0))
    }

    /// Each element of the instance at `place` in `at`; none if it is not
    /// built.
    pub(crate) fn elements(
        &self,
        at: InstanceId,
        place: usize,
    ) -> impl ExactSizeIterator<Item = InstanceId> + use<> {
        let elements = self.placed[at.index()].children[place].map(|first| {
            let count = count(&self.module(at).instances[place]).expect("it is placed");
            first.0..first.0 + count as u32
        });
        elements.unwrap_or(0..0).map(InstanceId)
    }

    /// The names from below the top down to `instance`: empty for a top.
    pub fn path(&self, instance: InstanceId) -> String {
        let Placed { parent, of, .. } = &self.placed[instance.index()];
        let Some(parent) = *parent else {
            return String::new();
        };
        let mut path = self.path(parent);
        if !path.is_empty() {
            path.push('.');
        }
        let instance = &self.module(parent).instances[of.0];
        let mut index = String::new();
        let mut element = of.1;
        for &(left, right) in instance.dims.iter().flatten().rev() {
            let size = left.abs_diff(right) + 1;
            let from = (element % size) as i64;
            let at = if left <= right {
                left + from
            } else {
                left - from
            };
            index.insert_str(0, &format!("[{at}]"));
            element /= size;
        }
        path + &instance.name + &index
    }

    /// The registers and latches of `instance`, not those below it, with
    /// their clocks and resets followed to where they begin.
    pub fn registers(&self, instance: InstanceId) -> Vec<Register> {
        let module = self.module(instance);
        // Most share one clock and one reset, each read anew.
        let mut found: FxHashMap<_, Arc<[Reach]>> = FxHashMap::default();
        let mut follow = |value: ValueId, how: How, what: Following| -> Arc<[Reach]> {
            let read = match module[value].op {
                Op::Read { signal, low } => Ok((signal, low)),
                _ => Err(value),
            };
            (found.entry((read, how, what)))
                .or_insert_with(|| self.follow(instance, value, how, what).into())
                .clone()
        };
        let mut registers = Vec::new();
        for (node, of) in module.nodes.iter().enumerate() {
            let (clock, reset) = match of.kind {
                NodeKind::Reg {
                    clock, edge, reset, ..
                } => {
                    let reset =
                        reset.map(|it| follow(it.signal, How::at(it.edge), Following::Reset));
                    (follow(clock, How::at(edge), Following::Clock), reset)
                }
                NodeKind::Latch { enable, .. } => {
                    (follow(enable, How::COPY, Following::Clock), None)
                }
                _ => continue,
            };
            registers.push(Register { node, clock, reset });
        }
        registers
    }

    /// What carries the clock of a register, in each module.
    pub fn clock_nets(&self) -> Vec<Nets> {
        self.by_module(self.nets(|node| match node.kind {
            NodeKind::Reg { clock, .. } => Some(clock),
            _ => None,
        }))
    }

    /// What carries the asynchronous reset of a register, in each module: on
    /// its way to one, or into an instance that is given it.
    pub fn reset_nets(&self) -> Vec<Nets> {
        let mut found = self.nets(|node| match node.kind {
            NodeKind::Reg { reset, .. } => reset.map(|it| it.signal),
            _ => None,
        });
        // Each after what holds it, so one that only passes it on is given
        // it first.
        for at in self.instances() {
            let Placed { parent, of, .. } = self.placed[at.index()];
            let Some(parent) = parent else {
                continue;
            };
            let (module, inner) = (self.module(parent), self.module(at));
            let instance = &module.instances[of.0];
            let count = count(instance).expect("it is placed");
            for connection in &instance.connections {
                if let Link::In(value) = connection.link
                    && module[value].width == count
                    && let Some((signal, bit)) = copied(module, value, count - 1 - of.1)
                    && found.carried.contains(&(parent, signal, bit))
                {
                    found.carried.insert((at, port_of(inner, connection), 0));
                }
            }
        }
        self.by_module(found)
    }

    /// What carries what `of` gives of each node of each instance.
    fn nets(&self, of: impl Fn(&Node) -> Option<ValueId> + Sync) -> Found {
        let each = (0..self.placed.len() as u32).into_par_iter();
        let found = each.fold(Found::default, |mut found, at| {
            let at = InstanceId(at);
            let module = self.module(at);
            let mut seen = FxHashSet::default();
            for value in module.nodes.iter().filter_map(&of) {
                if let Op::Read { signal, low } = module[value].op
                    && !seen.insert((signal, low))
                {
                    continue;
                }
                let walk = self.walk(at, value, How::COPY, Following::Net);
                let steps = walk.how.into_keys();
                (found.carried).extend(steps.map(|(at, signal, bit, _)| (at, signal, bit)));
                found.made.extend(walk.made);
            }
            found
        });
        found.reduce(Found::default, |mut one, other| {
            one.carried.extend(other.carried);
            one.made.extend(other.made);
            one
        })
    }

    fn by_module(&self, found: Found) -> Vec<Nets> {
        let mut nets = vec![Nets::default(); self.modules.len()];
        let first = |held: &mut InstanceId, at: InstanceId| *held = at.min(*held);
        for (at, signal, bit) in found.carried {
            let carried = &mut nets[self.module(at).id.index()].carried;
            first(carried.entry((signal, bit)).or_insert(at), at);
        }
        for (at, made) in found.made {
            let all = &mut nets[self.module(at).id.index()].made;
            first(all.entry(made).or_insert(at), at);
        }
        nets
    }

    fn drivers(&self, at: InstanceId, signal: SignalId) -> &[Driver] {
        &self.drivers[self.module(at).id.index()][signal.index()]
    }

    /// Whether `signal` is a port that something outside `at` may drive.
    fn given(&self, at: InstanceId, signal: SignalId) -> bool {
        // A module's ports are its first signals.
        let port = self.module(at).ports.get(signal.index());
        port.is_some_and(|port| port.direction != Direction::Output)
    }

    /// Whether the port `signal` of `at` is driven from inside: an `inout`,
    /// as a signal of an interface without a modport is, may only be read.
    fn drives(&self, at: InstanceId, signal: SignalId) -> bool {
        !self.given(at, signal)
            || self.drivers(at, signal).iter().any(|driver| match *driver {
                Driver::Node(node) => (self.module(at).nodes[node].uses.writes.iter())
                    .any(|part| part.signal == signal && part.certain),
                Driver::Instance(place, port) => {
                    let connection = &self.module(at).instances[place].connections[port];
                    self.placed[at.index()].children[place].is_some_and(|child| {
                        self.drives(child, port_of(self.module(child), connection))
                    })
                }
            })
    }

    fn follow(&self, at: InstanceId, value: ValueId, how: How, what: Following) -> Vec<Reach> {
        (self.walk(at, value, how, what).found.into_iter())
            .map(|((instance, end), how)| Reach {
                origin: match end {
                    End::Signal(signal, low, high) => Origin::Signal {
                        instance,
                        signal,
                        bits: low..high,
                    },
                    End::Register(node) => Origin::Register { instance, node },
                },
                how,
            })
            .collect()
    }

    fn walk(&self, at: InstanceId, value: ValueId, how: How, what: Following) -> Walk<'_> {
        let mut walk = Walk::new(self, what);
        walk.value(at, value, 0..self.module(at)[value].width, how);
        walk.run();
        walk
    }
}

/// What carries a clock, or a reset, in a module: unchanged or inverted, in
/// at least one of its instances.
#[derive(Debug, Clone, Default)]
pub struct Nets {
    carried: FxHashMap<(SignalId, u64), InstanceId>,
    /// Where one is made rather than carried on, each with the first instance
    /// in which it is.
    pub made: BTreeMap<Made, InstanceId>,
}

impl Nets {
    /// The first instance in which `bit` of `signal` carries one.
    pub fn carries(&self, signal: SignalId, bit: u64) -> Option<InstanceId> {
        self.carried.get(&(signal, bit)).copied()
    }
}

/// What makes a clock or a reset.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Made {
    /// An operation that does more than copy or invert.
    Logic(ValueId),
    /// A register or a latch, by its node.
    Register(usize),
}

/// [`Nets`] as they are found, by instance.
#[derive(Default)]
struct Found {
    carried: FxHashSet<(InstanceId, SignalId, u64)>,
    made: FxHashSet<(InstanceId, Made)>,
}

/// The signal that `connection` joins, in the module of its instance.
pub(crate) fn port_of(inner: &Module, connection: &Connection) -> SignalId {
    let mut ports = inner.ports.iter().map(|port| port.signal);
    let port = ports.find(|&port| inner[port].name == connection.port);
    port.expect("the port is the module's")
}

/// What may drive each signal of `module`.
fn drivers(module: &Module) -> Vec<Vec<Driver>> {
    let mut found = vec![Vec::new(); module.signals.len()];
    let mut add = |parts: &[Part], driver| {
        for part in parts {
            let all: &mut Vec<Driver> = &mut found[part.signal.index()];
            if all.last() != Some(&driver) {
                all.push(driver);
            }
        }
    };
    for (place, node) in module.nodes.iter().enumerate() {
        if !matches!(node.kind, NodeKind::Simulation) {
            add(&node.uses.writes, Driver::Node(place));
        }
    }
    for (place, instance) in module.instances.iter().enumerate() {
        for (port, connection) in instance.connections.iter().enumerate() {
            add(&connection.uses.writes, Driver::Instance(place, port));
        }
    }
    found
}

/// How many elements `instance` has, one if it is no array.
pub(crate) fn count(instance: &Instance) -> Option<u64> {
    let dims = instance.dims.as_ref()?.iter();
    Some(
        dims.map(|(left, right)| left.abs_diff(*right) + 1)
            .product(),
    )
}

fn width(module: &Module, signal: SignalId) -> u64 {
    module[signal].width().unwrap_or(u64::MAX)
}

pub(crate) fn range(module: &Module, part: &Part) -> Range<u64> {
    match &part.bits {
        Bits::Range(bits) => bits.clone(),
        Bits::All | Bits::Some => 0..width(module, part.signal),
    }
}

/// Each of `parts`, the first most significant, with where its bits are
/// among all of theirs side by side, and its own.
fn side_by_side<'p>(
    module: &'p Module,
    parts: &'p [Part],
) -> impl Iterator<Item = (SignalId, Range<u64>, Range<u64>)> + 'p {
    let mut low = 0;
    parts.iter().rev().map(move |part| {
        let own = range(module, part);
        let from = low;
        low += own.end - own.start;
        (part.signal, from..low, own)
    })
}

/// `bits` moved down by `from` and up by `to`.
fn moved(bits: Range<u64>, from: u64, to: u64) -> Range<u64> {
    bits.start - from + to..bits.end - from + to
}

/// What is followed, which decides what a register on the way does.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum Following {
    Clock,
    Reset,
    /// Either, as far as it is only carried on.
    Net,
    /// Data, back to the registers it comes from.
    Data,
    /// Data, back to a register it is an unchanged or inverted copy of.
    Copy,
}

/// Bits of a signal of an instance.
type Step = (InstanceId, SignalId, u64, u64);

#[derive(PartialEq, Eq, PartialOrd, Ord)]
enum End {
    Signal(SignalId, u64, u64),
    Register(usize),
}

pub(crate) struct Walk<'c> {
    clocks: &'c Clocks,
    what: Following,
    /// The marks, but for one number, without which no signal is followed.
    pub within: Option<(&'c Marks, Option<u32>)>,
    /// How what is followed follows each step met. One is taken again when
    /// this grows, so a loop ends.
    how: FxHashMap<Step, How>,
    open: Vec<Step>,
    found: BTreeMap<(InstanceId, End), How>,
    /// Where a [`Following::Net`] ends.
    made: Vec<(InstanceId, Made)>,
    /// The bits of registers a [`Following::Data`] ends at.
    pub read: BTreeMap<(RegisterId, u64, u64), How>,
}

impl<'c> Walk<'c> {
    pub fn new(clocks: &'c Clocks, what: Following) -> Walk<'c> {
        Walk {
            clocks,
            what,
            within: None,
            how: FxHashMap::default(),
            open: Vec::new(),
            found: BTreeMap::new(),
            made: Vec::new(),
            read: BTreeMap::new(),
        }
    }

    pub fn run(&mut self) {
        while let Some(step) = self.open.pop() {
            self.step(step, self.how[&step]);
        }
    }

    fn end(&mut self, at: InstanceId, end: End, how: How) {
        let held = self.found.entry((at, end)).or_insert(how);
        *held = held.and(how);
    }

    pub fn signal(&mut self, at: InstanceId, signal: SignalId, bits: Range<u64>, how: How) {
        let marked = (self.within).is_none_or(|(marks, but)| marks.other(at, signal, but));
        let copies = matches!(self.what, Following::Net | Following::Copy);
        if !marked || copies && !how.carries() {
            return;
        }
        let step = (at, signal, bits.start, bits.end);
        let held = self.how.get(&step).copied();
        let grown = held.map_or(how, |held| held.and(how));
        if held != Some(grown) {
            self.how.insert(step, grown);
            self.open.push(step);
        }
    }

    pub fn value(&mut self, at: InstanceId, value: ValueId, bits: Range<u64>, how: How) {
        for it in behind(self.clocks.module(at), value, bits) {
            if let (Following::Net, Some(logic)) = (self.what, it.logic) {
                self.made.push((at, Made::Logic(logic)));
            }
            self.signal(at, it.signal, it.bits, how.then(it.how));
        }
    }

    /// Goes on from bits of a signal to what drives them.
    fn step(&mut self, (at, signal, low, high): Step, how: How) {
        let clocks = self.clocks;
        let module = clocks.module(at);
        let bits = low..high;
        match self.what {
            Following::Clock if clocks.known.clocks.contains_key(&(at, signal)) => {
                return self.origin(at, signal, bits, how);
            }
            Following::Data if clocks.known.signals.contains(&(module.id, signal)) => return,
            _ => {}
        }
        let given = clocks.given(at, signal);
        if given {
            self.outward(at, signal, &bits, how);
        }
        let mut driven = Vec::new();
        // What may drive it, which counts only where nothing is sure to.
        let mut unsure = module.prototype;
        for &driver in clocks.drivers(at, signal) {
            let node = match driver {
                Driver::Node(node) => node,
                Driver::Instance(place, port) => {
                    match clocks.placed[at.index()].children[place] {
                        Some(first) => {
                            let to = (signal, &bits);
                            driven.extend(self.inward(at, (place, port), first, to, how));
                        }
                        None => unsure = true,
                    }
                    continue;
                }
            };
            let Node { kind, uses, .. } = &module.nodes[node];
            for part in uses.writes.iter().filter(|part| part.signal == signal) {
                let own = range(module, part);
                let Some(met) = overlap(&own, &bits) else {
                    continue;
                };
                if !part.certain {
                    unsure = true;
                    continue;
                }
                driven.push(met.clone());
                match *kind {
                    NodeKind::Assign(value) => {
                        self.value(at, value, moved(met, own.start, 0), how);
                    }
                    NodeKind::Opaque(_) => self.unknown(at, signal, met, how),
                    _ => self.register(at, node, moved(met, own.start, 0), how),
                }
            }
        }
        if given {
            return;
        }
        for gap in gaps(driven, bits) {
            match unsure {
                true => self.unknown(at, signal, gap, how),
                false => self.origin(at, signal, gap, how),
            }
        }
    }

    fn origin(&mut self, at: InstanceId, signal: SignalId, bits: Range<u64>, how: How) {
        self.end(at, End::Signal(signal, bits.start, bits.end), how);
    }

    /// Ends at bits that something not lowered drives. What that reads is
    /// most of a chip where it is the model of an analog block.
    fn unknown(&mut self, at: InstanceId, signal: SignalId, bits: Range<u64>, how: How) {
        self.origin(at, signal, bits, how.then(How::COPY.and(How::OPAQUE)));
    }

    /// Goes on from a port to what the instance `at` is given there.
    fn outward(&mut self, at: InstanceId, signal: SignalId, bits: &Range<u64>, how: How) {
        let clocks = self.clocks;
        let Placed { parent, of, .. } = clocks.placed[at.index()];
        let Some(parent) = parent else {
            return self.origin(at, signal, bits.clone(), how);
        };
        let port = &clocks.module(at)[signal];
        let module = clocks.module(parent);
        let instance = &module.instances[of.0];
        let connection = (instance.connections.iter()).find(|it| it.port == port.name);
        // One left unconnected is given nothing.
        let Some(connection) = connection else {
            return;
        };
        let among_all = || {
            let count = count(instance).expect("it is placed");
            let width = port.width().expect("what is lowered has a width");
            moved(bits.clone(), 0, (count - 1 - of.1) * width)
        };
        match &connection.link {
            Link::Opaque(_) => self.unknown(at, signal, bits.clone(), how),
            Link::In(value) => self.value(parent, *value, among_all(), how),
            Link::Out(parts) => {
                let bits = among_all();
                for (signal, among, own) in side_by_side(module, parts) {
                    if let Some(met) = overlap(&among, &bits) {
                        self.signal(parent, signal, moved(met, among.start, own.start), how);
                    }
                }
            }
        }
    }

    /// Goes on from bits of a signal to the port of an instance that drives
    /// them, in each element from `first` on; returns those it drives.
    fn inward(
        &mut self,
        at: InstanceId,
        (place, port): (usize, usize),
        first: InstanceId,
        (signal, bits): (SignalId, &Range<u64>),
        how: How,
    ) -> Vec<Range<u64>> {
        let clocks = self.clocks;
        let (module, inner) = (clocks.module(at), clocks.module(first));
        let instance = &module.instances[place];
        let connection = &instance.connections[port];
        let port = port_of(inner, connection);
        let trusted = self.what == Following::Data && clocks.known.modules.contains(&inner.id);
        if trusted || !clocks.drives(first, port) {
            return Vec::new();
        }
        let count = count(instance).expect("it is placed");
        let element = |element: u64| InstanceId(first.0 + element as u32);
        let mut driven = Vec::new();
        let Link::Out(parts) = &connection.link else {
            for part in connection
                .uses
                .writes
                .iter()
                .filter(|it| it.signal == signal)
            {
                driven.extend(overlap(&range(module, part), bits));
            }
            for met in &driven {
                self.unknown(at, signal, met.clone(), how);
            }
            return driven;
        };
        let width = width(inner, port);
        for (_, among, own) in side_by_side(module, parts).filter(|it| it.0 == signal) {
            let Some(met) = overlap(&own, bits) else {
                continue;
            };
            driven.push(met.clone());
            let met = moved(met, own.start, among.start);
            for slot in met.start / width..met.end.div_ceil(width) {
                let low = slot * width;
                let inside = overlap(&met, &(low..low + width)).expect("the slots cover it");
                self.signal(element(count - 1 - slot), port, moved(inside, low, 0), how);
            }
        }
        driven
    }

    /// Goes on from `bits` of what a register or a latch holds.
    fn register(&mut self, at: InstanceId, node: usize, bits: Range<u64>, how: How) {
        let module = self.clocks.module(at);
        match self.what {
            Following::Clock => {}
            Following::Reset => self.end(at, End::Register(node), how),
            Following::Net => self.made.push((at, Made::Register(node))),
            Following::Data | Following::Copy => {
                let read = ((at, node), bits.start, bits.end);
                let held = self.read.entry(read).or_insert(how);
                *held = held.and(how);
            }
        }
        match (self.what, module.nodes[node].kind) {
            (
                Following::Clock,
                NodeKind::Reg { clock: of, .. } | NodeKind::Latch { enable: of, .. },
            ) => self.value(at, of, 0..1, how.then(How::CLOCKED)),
            (Following::Reset, NodeKind::Latch { data, .. }) => {
                self.value(at, data, bits, how.then(How::COPY.and(How::STATE)));
            }
            (
                Following::Reset,
                NodeKind::Reg {
                    reset: Some(reset), ..
                },
            ) => {
                // Its own reset asserts what it is given then.
                let given = match fixed(module, reset.value, &bits) {
                    Fixed::All(true) => How::COPY,
                    Fixed::All(false) => How::NOT,
                    _ => How::COPY.and(How::NOT),
                };
                let how = how.then(given.and(How::STATE)).then(How::at(reset.edge));
                self.value(at, reset.signal, 0..1, how);
            }
            _ => {}
        }
    }
}

/// What of `bits` none of `driven` covers.
fn gaps(mut driven: Vec<Range<u64>>, bits: Range<u64>) -> Vec<Range<u64>> {
    driven.sort_by_key(|it| it.start);
    let mut gaps = Vec::new();
    let mut from = bits.start;
    for it in driven {
        gaps.push(from..it.start);
        from = from.max(it.end);
    }
    gaps.push(from..bits.end);
    gaps.retain(|gap| !gap.is_empty());
    gaps
}
