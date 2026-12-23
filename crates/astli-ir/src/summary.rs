//! What a module does with clocks and resets, as its instances see it.
//!
//! A module's signals are cut into segments, runs of bits that are written
//! and read alike, and each segment has its drivers. What an input brings is
//! not known here, so all that depends on one says which.

use std::collections::BTreeMap;
use std::hash::Hash;
use std::ops::Range;
use std::sync::Arc;

use astli_sema::SymbolRef;
use rustc_hash::FxHashMap;

use crate::flow::{Flow, How, constant, flows};
use crate::{
    Bits, Direction, Link, Module, ModuleId, NodeKind, Of, Part, SignalId, Source, Uses, ValueId,
};

/// How many origins a clock or a reset has at most. Logic over more is one
/// itself: that is no clock tree, and a list of what it is made of would
/// grow with each level of the hierarchy.
const ORIGINS: usize = 64;

/// A run of bits of a port.
#[derive(Debug, Clone)]
pub(crate) struct PortBits {
    /// The port's place in [`Module::ports`], which is its signal's too.
    pub port: usize,
    pub bits: Range<u64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub(crate) enum Item {
    Node(usize),
    /// An instance of what is not known.
    Instance(usize),
    /// An `extern` module, of which only the ports are known.
    Extern,
}

/// Something of the module or of an instance below it.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub(crate) struct Place<T> {
    /// The [`Slot`] of each instance on the way, the outermost first.
    pub below: Vec<u32>,
    pub of: T,
}

impl<T: Clone> Place<T> {
    fn here(of: T) -> Place<T> {
        Place {
            below: Vec::new(),
            of,
        }
    }

    fn lift(&self, slot: usize) -> Place<T> {
        let mut below = Vec::with_capacity(self.below.len() + 1);
        below.push(slot as u32);
        below.extend(&self.below);
        Place {
            below,
            of: self.of.clone(),
        }
    }
}

/// What a clock or a reset begins at.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub(crate) enum Origin {
    /// What an input brings, by its place in [`Summary::inputs`].
    Input(usize),
    /// Bits of a signal: the first, and the one after the last.
    Signal(Place<(SignalId, u64, u64)>),
    /// A register or a latch, by its place in [`Summary::states`].
    State(Place<usize>),
}

impl Origin {
    fn lift(&self, slot: usize) -> Origin {
        match self {
            Origin::Input(_) => unreachable!("an input is followed to what it is given"),
            Origin::Signal(place) => Origin::Signal(place.lift(slot)),
            Origin::State(place) => Origin::State(place.lift(slot)),
        }
    }
}

pub(crate) type Trace = Vec<(Origin, How)>;

/// What a trace follows, which decides what a register on the way does.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum Mode {
    /// A register's output changes at its clock.
    Clock,
    /// A register's output is a reset of its own, which its reset asserts.
    Reset,
}

/// A register or a latch.
#[derive(Debug, Clone)]
pub(crate) struct State {
    pub node: usize,
    pub source: Source,
    pub latch: bool,
    /// What it drives.
    pub signal: SignalId,
    pub bits: Range<u64>,
    /// Its place in [`Summary::domains`].
    pub domain: usize,
    /// Its place in [`Summary::fans`].
    pub fan: usize,
}

/// A clock and a reset, each by its place in [`Summary::traces`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) struct Domain {
    pub clock: usize,
    pub reset: Option<usize>,
}

/// What reaches something without passing a register or a latch.
#[derive(Debug, Clone, Default, PartialEq, Eq, Hash)]
pub(crate) struct Fan {
    /// The domains of the registers it begins at, in order: one register of
    /// each, and whether logic stands behind any.
    pub domains: Vec<(usize, Place<usize>, bool)>,
    pub inputs: Set,
    /// Those of `inputs` that come through logic.
    pub logic: Set,
    /// Something not lowered it depends on.
    pub opaque: Option<Place<Item>>,
}

impl Fan {
    fn domain(&mut self, domain: usize, place: &Place<usize>, logic: bool) {
        match (self.domains).binary_search_by_key(&domain, |it| it.0) {
            Ok(at) => self.domains[at].2 |= logic,
            Err(at) => self.domains.insert(at, (domain, place.clone(), logic)),
        }
    }

    fn input(&mut self, input: usize, logic: bool) {
        self.inputs.insert(input);
        if logic {
            self.logic.insert(input);
        }
    }

    /// Adds `other`, which comes through logic if `logic`.
    fn add(&mut self, other: &Fan, logic: bool) {
        for (domain, place, through) in &other.domains {
            self.domain(*domain, place, logic || *through);
        }
        self.inputs.union(&other.inputs);
        (self.logic).union(if logic { &other.inputs } else { &other.logic });
        if self.opaque.is_none() {
            self.opaque.clone_from(&other.opaque);
        }
    }

    fn all_through_logic(&mut self) {
        self.domains.iter_mut().for_each(|it| it.2 = true);
        self.logic.clone_from(&self.inputs);
    }
}

/// A set of small numbers, without a word past the last it holds.
#[derive(Debug, Clone, Default, PartialEq, Eq, Hash)]
pub(crate) struct Set(Vec<u64>);

impl Set {
    pub fn insert(&mut self, at: usize) {
        if self.0.len() <= at / 64 {
            self.0.resize(at / 64 + 1, 0);
        }
        self.0[at / 64] |= 1 << (at % 64);
    }

    pub fn union(&mut self, other: &Set) {
        if self.0.len() < other.0.len() {
            self.0.resize(other.0.len(), 0);
        }
        for (word, other) in self.0.iter_mut().zip(&other.0) {
            *word |= other;
        }
    }

    pub fn has(&self, at: usize) -> bool {
        (self.0.get(at / 64)).is_some_and(|word| word >> (at % 64) & 1 == 1)
    }

    pub fn iter(&self) -> impl Iterator<Item = usize> {
        (self.0.iter().enumerate()).flat_map(|(at, &word)| {
            (0..64)
                .filter(move |bit| word >> bit & 1 == 1)
                .map(move |bit| at * 64 + bit)
        })
    }
}

/// Bits of an output, and what they follow.
#[derive(Debug, Clone)]
pub(crate) struct Output {
    pub at: PortBits,
    /// The input bits it is a copy of, each of its own place, by the input
    /// they are of and the first of them.
    copy: Option<(usize, u64)>,
    pub clock: usize,
    pub reset: usize,
    pub fan: usize,
}

/// An instance whose module is known: one element, if it is an array.
#[derive(Debug, Clone)]
pub(crate) struct Slot {
    pub name: Box<str>,
    pub module: ModuleId,
    /// For each of the child's inputs what it is given: as a clock and as a
    /// reset, where the child uses it as one, and as data.
    pub given: Vec<Given>,
}

#[derive(Debug, Clone)]
pub(crate) struct Given {
    pub clock: Option<usize>,
    pub reset: Option<usize>,
    pub fan: usize,
}

#[derive(Debug, Clone)]
pub(crate) struct Summary {
    /// Each signal a port, a register or an origin names.
    pub signals: FxHashMap<SignalId, (Box<str>, Option<u64>, SymbolRef)>,
    ports: FxHashMap<Box<str>, usize>,
    pub inputs: Vec<PortBits>,
    pub outputs: Vec<Output>,
    /// Those of `inputs` that reach a clock, or a latch's enable, and those
    /// that reach a reset, of the module or below it.
    pub clocks: Set,
    pub resets: Set,
    pub states: Vec<State>,
    /// The domains of `states`, then those of what outputs begin at below.
    pub domains: Vec<Domain>,
    /// How many of `domains` are of `states`.
    pub own: usize,
    pub traces: Vec<Trace>,
    pub fans: Vec<Fan>,
    pub slots: Vec<Slot>,
}

/// Things numbered as they are first met.
struct Interned<T> {
    all: Vec<T>,
    places: FxHashMap<T, usize>,
}

impl<T: Clone + Eq + Hash> Interned<T> {
    fn new() -> Interned<T> {
        Interned {
            all: Vec::new(),
            places: FxHashMap::default(),
        }
    }

    fn add(&mut self, it: T) -> usize {
        if let Some(&place) = self.places.get(&it) {
            return place;
        }
        self.all.push(it.clone());
        self.places.insert(it, self.all.len() - 1);
        self.all.len() - 1
    }
}

/// What drives some bits of a signal.
#[derive(Clone)]
enum Drive {
    /// What a value follows, its bits counted as the signal's.
    Flows(Vec<Flow>),
    State(usize),
    Opaque(usize),
    /// An output of an instance.
    Output {
        slot: usize,
        output: usize,
    },
}

/// A run of segments, and how something follows them.
type Behind = (Range<usize>, How);

/// What drives a segment.
#[derive(Clone, Copy)]
enum Driver {
    Behind(usize),
    Input(usize),
    State(usize),
    Opaque(usize),
    Output { slot: usize, output: usize },
}

/// What is not lowered: a node, or an instance of what is not known.
struct Opaque {
    item: Item,
    reads: Vec<Part>,
}

/// What a register or a latch takes, by segment.
struct Taken {
    latch: bool,
    /// Its clock, or its enable.
    clock: Vec<Behind>,
    reset: Option<Vec<Behind>>,
    data: Vec<Behind>,
}

struct Child<'c> {
    summary: &'c Summary,
    /// What each of its inputs follows.
    given: Vec<Vec<Behind>>,
}

struct Graph<'c> {
    /// Each segment's signal and bits, in order.
    segments: Vec<(SignalId, Range<u64>)>,
    /// Each segment's drivers.
    drivers: Vec<Vec<Driver>>,
    behind: Vec<Behind>,
    states: Vec<Taken>,
    /// What each state gives when it is reset, as its output follows it.
    asserted: Vec<How>,
    opaque: Vec<(Item, Vec<Range<usize>>)>,
    children: Vec<Child<'c>>,
}

fn end(module: &Module, signal: SignalId) -> u64 {
    module[signal].width().unwrap_or(u64::MAX)
}

fn range(module: &Module, part: &Part) -> Range<u64> {
    match &part.bits {
        Bits::Range(bits) => bits.clone(),
        Bits::All | Bits::Some => 0..end(module, part.signal),
    }
}

/// Where the bits `bits` of what `parts` make side by side, the first most
/// significant, are: the signal's, and the first of them counted from
/// `bits.start`.
fn spread(module: &Module, parts: &[Part], bits: &Range<u64>) -> Vec<(u64, SignalId, Range<u64>)> {
    let mut low = 0;
    let mut found = Vec::new();
    for part in parts.iter().rev() {
        let of = range(module, part);
        let high = low + (of.end - of.start);
        let (from, to) = (low.max(bits.start), high.min(bits.end));
        if from < to {
            let at = of.start + (from - low);
            found.push((from - bits.start, part.signal, at..at + (to - from)));
        }
        low = high;
    }
    found
}

/// All that `reads`, followed as what is not lowered may be, by the bits
/// `to`.
fn unknown(module: &Module, reads: &[Part], to: Range<u64>) -> Vec<Flow> {
    (reads.iter())
        .map(|part| Flow {
            to: to.clone(),
            signal: part.signal,
            from: range(module, part),
            aligned: false,
            how: How::UNKNOWN,
        })
        .collect()
}

/// The name of each element of an instance, from its left bound.
fn elements(name: &str, dims: &[(i64, i64)]) -> Vec<Box<str>> {
    let mut names = vec![name.to_string()];
    for &(left, right) in dims {
        let step = if left <= right { 1 } else { -1 };
        let count = left.abs_diff(right) as i64;
        names = (names.iter())
            .flat_map(|name| (0..=count).map(move |at| format!("{name}[{}]", left + step * at)))
            .collect();
    }
    names.into_iter().map(Into::into).collect()
}

/// The bits `of` of a port drive the bits `to` of a signal, each the one in
/// its own place if `aligned`, or any of them.
struct Joined {
    port: usize,
    of: Range<u64>,
    signal: SignalId,
    to: Range<u64>,
    aligned: bool,
}

/// What a module's graph is made from, its signals not cut yet.
struct Parts<'c> {
    module: &'c Module,
    drives: Vec<(SignalId, Range<u64>, Drive)>,
    opaque: Vec<Opaque>,
    slots: Vec<Slot>,
    /// Each slot's module, and what each bit of its inputs follows, by port.
    children: Vec<(&'c Summary, Vec<Vec<Flow>>)>,
}

impl<'c> Parts<'c> {
    fn opaque(&mut self, item: Item, uses: &[&Uses]) {
        let place = self.opaque.len();
        let mut reads = Vec::new();
        for uses in uses {
            reads.extend(uses.reads.iter().cloned());
            for part in &uses.writes {
                let bits = range(self.module, part);
                (self.drives).push((part.signal, bits, Drive::Opaque(place)));
            }
        }
        self.opaque.push(Opaque { item, reads });
    }

    /// The instance at `place`, whose module `child` sums up, as a slot for
    /// each of its elements, or as something opaque.
    fn instance(&mut self, place: usize, child: Option<&'c Summary>) {
        let module = self.module;
        let instance = &module.instances[place];
        let (Of::Module(id), Some(child), Some(dims)) = (&instance.of, child, &instance.dims)
        else {
            let uses: Vec<&Uses> = instance.connections.iter().map(|it| &it.uses).collect();
            return self.opaque(Item::Instance(place), &uses);
        };
        let names = elements(&instance.name, dims);
        let count = names.len() as u64;
        for (element, name) in names.into_iter().enumerate() {
            let slot = self.slots.len();
            self.slots.push(Slot {
                name,
                module: *id,
                given: Vec::new(),
            });
            let mut given = vec![Vec::new(); child.ports.len()];
            let mut outputs = Vec::new();
            for connection in &instance.connections {
                let port = child.ports[&connection.port];
                let width = child.signals[&SignalId::new(port)].1.unwrap_or(u64::MAX);
                // The last element has the lowest bits.
                let low = |width: u64| width * (count - 1 - element as u64);
                match &connection.link {
                    Link::In(value) => {
                        let bits = low(width)..low(width) + width;
                        given[port] = flows(module, *value, bits, 0);
                    }
                    Link::Out(parts) => {
                        let bits = low(width)..low(width) + width;
                        for (at, signal, bits) in spread(module, parts, &bits) {
                            let to = at..at + (bits.end - bits.start);
                            if connection.direction != Some(Direction::Output) {
                                given[port].push(Flow {
                                    to: to.clone(),
                                    signal,
                                    from: bits.clone(),
                                    aligned: true,
                                    how: How::COPY,
                                });
                            }
                            outputs.push(Joined {
                                port,
                                of: to,
                                signal,
                                to: bits,
                                aligned: true,
                            });
                        }
                    }
                    Link::Opaque => {
                        given[port] = unknown(module, &connection.uses.reads, 0..width);
                        for part in &connection.uses.writes {
                            outputs.push(Joined {
                                port,
                                of: 0..width,
                                signal: part.signal,
                                to: range(module, part),
                                aligned: false,
                            });
                        }
                    }
                }
            }
            for joined in outputs {
                self.output(slot, child, &given, joined);
            }
            self.children.push((child, given));
        }
    }

    /// Drives what `joined` says of the instance in `slot`, whose inputs
    /// follow `given`.
    fn output(&mut self, slot: usize, child: &Summary, given: &[Vec<Flow>], joined: Joined) {
        let Joined {
            port,
            of,
            signal,
            to,
            aligned,
        } = joined;
        for (place, output) in child.outputs.iter().enumerate() {
            let (low, high) = (
                output.at.bits.start.max(of.start),
                output.at.bits.end.min(of.end),
            );
            if output.at.port != port || low >= high {
                continue;
            }
            let driven = match aligned {
                true => to.start + (low - of.start)..to.start + (high - of.start),
                false => to.clone(),
            };
            let drive = match output.copy {
                // What passes through is followed bit by bit.
                Some((input, first)) if aligned => {
                    let from = first + (low - output.at.bits.start);
                    let bits = from..from + (high - low);
                    let through = given[child.inputs[input].port].iter().filter_map(|flow| {
                        let to = flow.to.start.max(bits.start)..flow.to.end.min(bits.end);
                        let at = |bit| driven.start + (bit - bits.start);
                        Some(Flow {
                            from: flow.behind(&bits)?,
                            to: at(to.start)..at(to.end),
                            ..flow.clone()
                        })
                    });
                    Drive::Flows(through.collect())
                }
                _ => Drive::Output {
                    slot,
                    output: place,
                },
            };
            self.drives.push((signal, driven, drive));
        }
    }
}

/// Where each signal is cut: the first bit of each segment, and its end.
struct Cuts {
    of: Vec<Vec<u64>>,
    /// Each signal's first segment.
    first: Vec<usize>,
}

impl Cuts {
    /// Cuts each signal of `module` at `open`, and wherever a cut of what it
    /// is a copy of, or of a copy of it, falls. `along` says which bits are:
    /// `len` of a signal from one, and of another.
    fn new(module: &Module, mut open: Vec<(SignalId, u64)>, along: &[Along]) -> Cuts {
        let count = module.signals.len();
        let mut beside: Vec<Vec<Along>> = vec![Vec::new(); count];
        for &(a, b, len) in along {
            beside[a.0.index()].push((a, b, len));
            beside[b.0.index()].push((b, a, len));
        }
        // Those that hold a bit stand together, but for longer ones before.
        let longest: Vec<u64> = (beside.iter_mut())
            .map(|all| {
                all.sort_unstable();
                all.dedup();
                all.iter().map(|it| it.2).max().unwrap_or(0)
            })
            .collect();
        let mut cut = vec![rustc_hash::FxHashSet::default(); count];
        while let Some((signal, bit)) = open.pop() {
            let at = signal.index();
            if bit == 0 || bit >= end(module, signal) || !cut[at].insert(bit) {
                continue;
            }
            let all = &beside[at];
            let before = all.partition_point(|it| it.0.1 < bit);
            for &((_, from), (to, low), len) in all[..before].iter().rev() {
                if from + longest[at] <= bit {
                    break;
                }
                if bit < from + len {
                    open.push((to, low + (bit - from)));
                }
            }
        }
        let mut first = Vec::with_capacity(count);
        let mut total = 0;
        let of = (cut.into_iter().enumerate())
            .map(|(signal, cut)| {
                let mut cut: Vec<u64> = cut.into_iter().collect();
                cut.push(0);
                cut.push(end(module, SignalId::new(signal)));
                cut.sort_unstable();
                first.push(total);
                total += cut.len() - 1;
                cut
            })
            .collect();
        Cuts { of, first }
    }

    /// The segments that hold any of `bits`.
    fn segments(&self, signal: SignalId, bits: &Range<u64>) -> Range<usize> {
        let (cuts, first) = (&self.of[signal.index()], self.first[signal.index()]);
        if bits.is_empty() {
            return first..first;
        }
        let low = cuts.partition_point(|&cut| cut <= bits.start) - 1;
        let high = (cuts.partition_point(|&cut| cut < bits.end)).min(cuts.len() - 1);
        first + low..first + high
    }

    fn all(&self) -> Vec<(SignalId, Range<u64>)> {
        (self.of.iter().enumerate())
            .flat_map(|(signal, cuts)| {
                (cuts.windows(2)).map(move |cut| (SignalId::new(signal), cut[0]..cut[1]))
            })
            .collect()
    }
}

/// Bits of one signal beside as many of another.
type Along = ((SignalId, u64), (SignalId, u64), u64);

impl Summary {
    /// Sums up `module`, whose instances are of the modules `child` gives:
    /// none where one is not known.
    pub fn new<'c>(module: &'c Module, child: impl Fn(ModuleId) -> Option<&'c Summary>) -> Summary {
        let mut parts = Parts {
            module,
            drives: Vec::new(),
            opaque: Vec::new(),
            slots: Vec::new(),
            children: Vec::new(),
        };
        let mut states = Vec::new();
        let mut taken = Vec::new();
        let mut asserted = Vec::new();
        for (place, node) in module.nodes.iter().enumerate() {
            let follow = |value: ValueId, at: u64| flows(module, value, 0..module[value].width, at);
            // Logic in front of it, as a choice whether it is loaded is.
            let select = |value: ValueId| {
                let mut found = follow(value, 0);
                (found.iter_mut()).for_each(|flow| flow.how = How::SELECT.then(flow.how));
                found
            };
            let (clock, reset, data, held) = match node.kind {
                NodeKind::Simulation => continue,
                NodeKind::Opaque(_) => {
                    parts.opaque(Item::Node(place), &[&node.uses]);
                    continue;
                }
                NodeKind::Assign(value) => {
                    let part = &node.uses.writes[0];
                    let bits = range(module, part);
                    let flows = follow(value, bits.start);
                    parts.drives.push((part.signal, bits, Drive::Flows(flows)));
                    continue;
                }
                NodeKind::Reg {
                    clock,
                    edge,
                    enable,
                    data,
                    reset,
                } => {
                    let at = |value, edge| {
                        let mut found = follow(value, 0);
                        (found.iter_mut()).for_each(|flow| flow.how = How::at(edge).then(flow.how));
                        found
                    };
                    let mut from = follow(data, 0);
                    from.extend(enable.into_iter().flat_map(select));
                    from.extend(reset.into_iter().flat_map(|it| follow(it.value, 0)));
                    let held = reset.map(|it| match constant(module, it.value) {
                        Some(true) => How::COPY,
                        Some(false) => How::NOT,
                        None => How::EITHER,
                    });
                    let reset = reset.map(|it| at(it.signal, it.edge));
                    (at(clock, edge), reset, from, held)
                }
                NodeKind::Latch { enable, data } => {
                    (follow(enable, 0), None, follow(data, 0), None)
                }
            };
            let part = &node.uses.writes[0];
            let bits = range(module, part);
            let drive = Drive::State(states.len());
            parts.drives.push((part.signal, bits.clone(), drive));
            states.push(State {
                node: place,
                source: node.source,
                latch: matches!(node.kind, NodeKind::Latch { .. }),
                signal: part.signal,
                bits,
                domain: 0,
                fan: 0,
            });
            taken.push((clock, reset, data));
            asserted.push(held.unwrap_or(How::EITHER));
        }
        if module.prototype {
            // Of its body nothing is known but the ports.
            let all = |with: Direction| {
                (module.ports.iter())
                    .filter(|port| port.direction != with)
                    .map(|port| Part {
                        signal: port.signal,
                        bits: Bits::All,
                        certain: true,
                    })
                    .collect()
            };
            let uses = Uses {
                reads: all(Direction::Output),
                writes: all(Direction::Input),
                beyond: false,
            };
            parts.opaque(Item::Extern, &[&uses]);
        }
        for (place, instance) in module.instances.iter().enumerate() {
            let child = match instance.of {
                Of::Module(id) => child(id),
                Of::Unknown(_) => None,
            };
            parts.instance(place, child);
        }

        let cuts = parts.cuts(&taken);
        let segments = cuts.all();
        let mut graph = Graph {
            drivers: vec![Vec::new(); segments.len()],
            segments,
            behind: Vec::new(),
            states: Vec::new(),
            asserted,
            opaque: (parts.opaque.iter())
                .map(|opaque| {
                    let reads = opaque.reads.iter();
                    let reads = reads.map(|it| cuts.segments(it.signal, &range(module, it)));
                    (opaque.item, reads.collect())
                })
                .collect(),
            children: Vec::new(),
        };
        let behind = |flows: &[Flow]| -> Vec<Behind> {
            let mut all: Vec<Behind> = (flows.iter())
                .map(|flow| (cuts.segments(flow.signal, &flow.from), flow.how))
                .collect();
            all.sort_unstable_by_key(|(at, how)| (at.start, at.end, *how));
            all.dedup();
            all
        };
        for (state, (clock, reset, data)) in states.iter().zip(&taken) {
            graph.states.push(Taken {
                latch: state.latch,
                clock: behind(clock),
                reset: reset.as_deref().map(behind),
                data: behind(data),
            });
        }
        for (summary, given) in &parts.children {
            let given = summary.inputs.iter().map(|input| {
                let mut all: Vec<Behind> = (given[input.port].iter())
                    .filter_map(|flow| {
                        let bits = flow.behind(&input.bits)?;
                        Some((cuts.segments(flow.signal, &bits), flow.how))
                    })
                    .collect();
                all.sort_unstable_by_key(|(at, how)| (at.start, at.end, *how));
                all.dedup();
                all
            });
            graph.children.push(Child {
                given: given.collect(),
                summary,
            });
        }

        let mut inputs = Vec::new();
        let mut ports = FxHashMap::default();
        for (port, of) in module.ports.iter().enumerate() {
            ports.insert(module[of.signal].name.clone(), port);
            if of.direction == Direction::Output {
                continue;
            }
            for at in cuts.segments(of.signal, &(0..end(module, of.signal))) {
                graph.drivers[at].push(Driver::Input(inputs.len()));
                let bits = graph.segments[at].1.clone();
                inputs.push(PortBits { port, bits });
            }
        }
        // An instance of what is not known may only seem to drive a signal,
        // so where something else does, that counts.
        let (known, assumed): (Vec<_>, Vec<_>) =
            (parts.drives.iter()).partition(|(_, _, drive)| match drive {
                Drive::Opaque(at) => !matches!(parts.opaque[*at].item, Item::Instance(_)),
                _ => true,
            });
        for (signal, bits, drive) in known {
            graph.drive(&cuts, *signal, bits, drive);
        }
        let undriven: Vec<bool> = graph.drivers.iter().map(Vec::is_empty).collect();
        for (signal, bits, drive) in assumed {
            let Drive::Opaque(at) = *drive else {
                unreachable!("only those are assumed")
            };
            for segment in cuts.segments(*signal, bits) {
                if undriven[segment] {
                    graph.drivers[segment].push(Driver::Opaque(at));
                }
            }
        }

        let mut lifted = Lifted::new(graph);
        for (place, state) in states.iter_mut().enumerate() {
            let own = Origin::State(Place::here(place));
            let graph = &lifted.graph;
            let clock = graph.trace(&graph.states[place].clock, Mode::Clock, own.clone());
            let reset = (graph.states[place].reset.as_ref())
                .map(|reset| graph.trace(reset, Mode::Reset, own));
            state.domain = lifted.domain(clock, reset);
        }
        let own = lifted.domains.all.len();
        lifted.states = states;
        let reached = lifted
            .graph
            .fans(&mut lifted.domains, &mut lifted.traces, &lifted.states);
        let mut fans = Interned::new();
        let mut fan = |behind: &[Behind]| {
            let mut fan = Fan::default();
            for (at, how) in behind {
                for at in at.clone() {
                    fan.add(&reached[at], how.is_logic());
                }
            }
            fans.add(fan)
        };
        for (state, taken) in lifted.states.iter_mut().zip(&lifted.graph.states) {
            state.fan = fan(&taken.data);
        }
        let mut slots = parts.slots;
        for (place, (slot, child)) in slots.iter_mut().zip(&lifted.graph.children).enumerate() {
            for (input, given) in child.given.iter().enumerate() {
                let mut trace = |used: &Set, mode| {
                    used.has(input).then(|| {
                        let port = &child.summary.inputs[input];
                        let at = (SignalId::new(port.port), port.bits.start, port.bits.end);
                        let at = Origin::Signal(Place::here(at).lift(place));
                        lifted.traces.add(lifted.graph.trace(given, mode, at))
                    })
                };
                slot.given.push(Given {
                    clock: trace(&child.summary.clocks, Mode::Clock),
                    reset: trace(&child.summary.resets, Mode::Reset),
                    fan: fan(given),
                });
            }
        }
        // What an input is used as, before the outputs, which use nothing.
        let mut used = [Set::default(), Set::default()];
        let mut mark = |of: usize, trace: usize| {
            for (origin, _) in &lifted.traces.all[trace] {
                if let Origin::Input(input) = origin {
                    used[of].insert(*input);
                }
            }
        };
        for domain in &lifted.domains.all[..own] {
            mark(0, domain.clock);
            domain.reset.into_iter().for_each(|reset| mark(1, reset));
        }
        for given in slots.iter().flat_map(|slot| &slot.given) {
            given.clock.into_iter().for_each(|clock| mark(0, clock));
            given.reset.into_iter().for_each(|reset| mark(1, reset));
        }
        let [clocks, resets] = used;

        let mut outputs = Vec::new();
        for (port, of) in module.ports.iter().enumerate() {
            if of.direction == Direction::Input {
                continue;
            }
            for at in cuts.segments(of.signal, &(0..end(module, of.signal))) {
                let graph = &lifted.graph;
                let bits = graph.segments[at].1.clone();
                let own = Origin::Signal(Place::here((of.signal, bits.start, bits.end)));
                let all = [(at..at + 1, How::COPY)];
                let clock = graph.trace(&all, Mode::Clock, own.clone());
                let reset = graph.trace(&all, Mode::Reset, own);
                outputs.push(Output {
                    copy: graph.copied(at),
                    at: PortBits { port, bits },
                    clock: lifted.traces.add(clock),
                    reset: lifted.traces.add(reset),
                    fan: fan(&all),
                });
            }
        }

        let mut signals = FxHashMap::default();
        let mut name = |signal: SignalId| {
            let of = &module[signal];
            signals
                .entry(signal)
                .or_insert_with(|| (of.name.clone(), of.width(), of.declared));
        };
        module.ports.iter().for_each(|port| name(port.signal));
        lifted.states.iter().for_each(|state| name(state.signal));
        for (origin, _) in lifted.traces.all.iter().flatten() {
            if let Origin::Signal(place) = origin
                && place.below.is_empty()
            {
                name(place.of.0);
            }
        }
        Summary {
            signals,
            ports,
            inputs,
            outputs,
            clocks,
            resets,
            states: lifted.states,
            domains: lifted.domains.all,
            own,
            traces: lifted.traces.all,
            fans: fans.all,
            slots,
        }
    }
}

/// What a register's clock or a latch's enable, its reset and its data
/// follow.
type Takes = (Vec<Flow>, Option<Vec<Flow>>, Vec<Flow>);

impl Parts<'_> {
    fn cuts(&self, states: &[Takes]) -> Cuts {
        let mut at = Vec::new();
        let mut along = Vec::new();
        let mut cut = |signal: SignalId, bits: &Range<u64>| {
            at.push((signal, bits.start));
            at.push((signal, bits.end));
        };
        for (signal, bits, drive) in &self.drives {
            cut(*signal, bits);
            let Drive::Flows(flows) = drive else {
                continue;
            };
            for flow in flows {
                cut(*signal, &flow.to);
                cut(flow.signal, &flow.from);
                if flow.aligned {
                    let len = flow.to.end - flow.to.start;
                    along.push((
                        (*signal, flow.to.start),
                        (flow.signal, flow.from.start),
                        len,
                    ));
                }
            }
        }
        for (clock, reset, data) in states {
            for flow in clock.iter().chain(reset.iter().flatten()).chain(data) {
                cut(flow.signal, &flow.from);
            }
        }
        for part in self.opaque.iter().flat_map(|it| &it.reads) {
            cut(part.signal, &range(self.module, part));
        }
        for (summary, given) in &self.children {
            for input in &summary.inputs {
                for flow in &given[input.port] {
                    if let Some(bits) = flow.behind(&input.bits) {
                        cut(flow.signal, &bits);
                    }
                }
            }
        }
        Cuts::new(self.module, at, &along)
    }
}

impl Graph<'_> {
    fn drive(&mut self, cuts: &Cuts, signal: SignalId, bits: &Range<u64>, drive: &Drive) {
        let at = cuts.segments(signal, bits);
        let driver = match drive {
            Drive::Flows(flows) => {
                // A constant drives a segment too, and nothing is behind it.
                let nothing = self.behind.len();
                self.behind.push((0..0, How::COPY));
                for at in at.clone() {
                    self.drivers[at].push(Driver::Behind(nothing));
                }
                for flow in flows {
                    let whole = cuts.segments(flow.signal, &flow.from);
                    for at in cuts.segments(signal, &flow.to) {
                        let behind = match flow.aligned {
                            true => {
                                let bits = flow.behind(&self.segments[at].1);
                                let bits = bits.expect("a segment of what it drives");
                                cuts.segments(flow.signal, &bits)
                            }
                            false => whole.clone(),
                        };
                        self.drivers[at].push(Driver::Behind(self.behind.len()));
                        self.behind.push((behind, flow.how));
                    }
                }
                return;
            }
            Drive::State(state) => Driver::State(*state),
            Drive::Opaque(opaque) => Driver::Opaque(*opaque),
            &Drive::Output { slot, output } => Driver::Output { slot, output },
        };
        for at in at {
            self.drivers[at].push(driver);
        }
    }

    /// The input bits the segment `at` is a copy of.
    fn copied(&self, at: usize) -> Option<(usize, u64)> {
        let mut at = at;
        // As many as there are, so that a loop ends.
        for _ in 0..self.segments.len() {
            let mut only = None;
            for driver in &self.drivers[at] {
                match *driver {
                    Driver::Behind(behind) if self.behind[behind].0.is_empty() => {}
                    driver if only.is_none() => only = Some(driver),
                    _ => return None,
                }
            }
            at = match only? {
                Driver::Input(input) => return Some((input, self.segments[at].1.start)),
                Driver::Behind(behind) => {
                    let (from, how) = &self.behind[behind];
                    let width = |at: usize| self.segments[at].1.end - self.segments[at].1.start;
                    if *how != How::COPY || from.len() != 1 || width(from.start) != width(at) {
                        return None;
                    }
                    from.start
                }
                _ => return None,
            };
        }
        None
    }

    /// What `from` begins at, or `own` where that is too much to say.
    fn trace(&self, from: &[Behind], mode: Mode, own: Origin) -> Trace {
        let mut walk = Following {
            graph: self,
            mode,
            how: FxHashMap::default(),
            open: Vec::new(),
            found: BTreeMap::new(),
        };
        walk.follow(from, How::COPY);
        walk.finish(own)
    }

    /// What a trace of the module in `slot` begins at here.
    fn lift(&self, slot: usize, trace: &Trace, mode: Mode, own: Origin) -> Trace {
        let mut walk = Following {
            graph: self,
            mode,
            how: FxHashMap::default(),
            open: Vec::new(),
            found: BTreeMap::new(),
        };
        walk.enter(slot, trace, How::COPY);
        walk.finish(own)
    }

    /// What each segment is reached by.
    fn fans(
        &self,
        domains: &mut Interned<Domain>,
        traces: &mut Interned<Trace>,
        states: &[State],
    ) -> Vec<Arc<Fan>> {
        let mut lifted = FxHashMap::default();
        let mut fans: Vec<Option<Arc<Fan>>> = vec![None; self.segments.len()];
        for group in self.groups() {
            let inside = |at: usize| group.binary_search(&at).is_ok();
            // One that only passes on another's is reached by the same.
            if let [at] = group[..]
                && let Some(behind) = self.alone(at)
                && let Some(fan) = &fans[behind]
            {
                fans[at] = Some(fan.clone());
                continue;
            }
            let mut fan = Fan::default();
            let mut turned = false;
            for &at in &group {
                for &driver in &self.drivers[at] {
                    self.sources(driver, |behind, logic| {
                        for at in behind {
                            match &fans[at] {
                                Some(other) => fan.add(other, logic),
                                None => {
                                    debug_assert!(inside(at), "what is behind it comes first");
                                    turned |= logic;
                                }
                            }
                        }
                    });
                    match driver {
                        Driver::Behind(_) => {}
                        Driver::Input(input) => fan.input(input, false),
                        Driver::State(state) => {
                            fan.domain(states[state].domain, &Place::here(state), false);
                        }
                        Driver::Opaque(opaque) => {
                            fan.opaque
                                .get_or_insert_with(|| Place::here(self.opaque[opaque].0));
                        }
                        Driver::Output { slot, output } => {
                            let child = self.children[slot].summary;
                            let of = &child.fans[child.outputs[output].fan];
                            for (domain, place, logic) in &of.domains {
                                let here = *lifted.entry((slot, *domain)).or_insert_with(|| {
                                    let of = child.domains[*domain];
                                    let own = || Origin::State(place.lift(slot));
                                    let mut lift = |trace: usize, mode| {
                                        let trace = &child.traces[trace];
                                        traces.add(self.lift(slot, trace, mode, own()))
                                    };
                                    let clock = lift(of.clock, Mode::Clock);
                                    let reset = of.reset.map(|reset| lift(reset, Mode::Reset));
                                    domains.add(Domain { clock, reset })
                                });
                                fan.domain(here, &place.lift(slot), *logic);
                            }
                            if let (None, Some(opaque)) = (&fan.opaque, &of.opaque) {
                                fan.opaque = Some(opaque.lift(slot));
                            }
                        }
                    }
                }
            }
            if turned {
                fan.all_through_logic();
            }
            let fan = Arc::new(fan);
            for at in group {
                fans[at] = Some(fan.clone());
            }
        }
        (fans.into_iter())
            .map(|fan| fan.expect("each segment is in a group"))
            .collect()
    }

    /// The one segment that `at` has behind it, where it has nothing else
    /// and no logic stands between.
    fn alone(&self, at: usize) -> Option<usize> {
        let mut only = None;
        for driver in &self.drivers[at] {
            let Driver::Behind(behind) = driver else {
                return None;
            };
            let (from, how) = &self.behind[*behind];
            match (from.len(), only) {
                (0, _) => {}
                (1, None) if !how.is_logic() => only = Some(from.start),
                _ => return None,
            }
        }
        only
    }

    /// Gives `f` the segments behind `driver`, and whether through logic.
    fn sources(&self, driver: Driver, mut f: impl FnMut(Range<usize>, bool)) {
        match driver {
            Driver::Behind(behind) => {
                let (from, how) = &self.behind[behind];
                f(from.clone(), how.is_logic());
            }
            Driver::Opaque(opaque) => {
                (self.opaque[opaque].1.iter()).for_each(|from| f(from.clone(), true));
            }
            Driver::Output { slot, output } => {
                let child = &self.children[slot];
                let of = &child.summary.fans[child.summary.outputs[output].fan];
                for input in of.inputs.iter() {
                    let logic = of.logic.has(input);
                    for (from, how) in &child.given[input] {
                        f(from.clone(), logic || how.is_logic());
                    }
                }
            }
            Driver::Input(_) | Driver::State(_) => {}
        }
    }

    /// The segments, those that are behind each other together and each
    /// group after what is behind it, by Tarjan's algorithm.
    fn groups(&self) -> Vec<Vec<usize>> {
        const NEW: usize = usize::MAX;
        let count = self.segments.len();
        let mut order = vec![NEW; count];
        let mut low = vec![0; count];
        let mut held = vec![false; count];
        let (mut stack, mut groups, mut next) = (Vec::new(), Vec::new(), 0);
        // Each segment entered, with the runs behind it still to look at.
        let mut open: Vec<(usize, Vec<Range<usize>>)> = Vec::new();
        for start in 0..count {
            let mut enter = (order[start] == NEW).then_some(start);
            loop {
                if let Some(at) = enter.take() {
                    (order[at], low[at], held[at]) = (next, next, true);
                    next += 1;
                    stack.push(at);
                    let mut behind = Vec::new();
                    for &driver in &self.drivers[at] {
                        self.sources(driver, |from, _| behind.push(from));
                    }
                    open.push((at, behind));
                }
                let Some((at, behind)) = open.last_mut() else {
                    break;
                };
                let at = *at;
                if let Some(run) = behind.last_mut() {
                    match run.next() {
                        None => {
                            behind.pop();
                        }
                        Some(to) if order[to] == NEW => enter = Some(to),
                        Some(to) if held[to] => low[at] = low[at].min(order[to]),
                        Some(_) => {}
                    }
                    continue;
                }
                open.pop();
                if let Some((above, _)) = open.last() {
                    low[*above] = low[*above].min(low[at]);
                }
                if low[at] == order[at] {
                    let from = stack.iter().rposition(|&it| it == at).expect("entered");
                    let mut group = stack.split_off(from);
                    group.iter().for_each(|&it| held[it] = false);
                    group.sort_unstable();
                    groups.push(group);
                }
            }
        }
        groups
    }
}

/// A module's traces and domains as they are found.
struct Lifted<'c> {
    graph: Graph<'c>,
    traces: Interned<Trace>,
    domains: Interned<Domain>,
    states: Vec<State>,
}

impl<'c> Lifted<'c> {
    fn new(graph: Graph<'c>) -> Lifted<'c> {
        Lifted {
            graph,
            traces: Interned::new(),
            domains: Interned::new(),
            states: Vec::new(),
        }
    }

    fn domain(&mut self, clock: Trace, reset: Option<Trace>) -> usize {
        let clock = self.traces.add(clock);
        let reset = reset.map(|reset| self.traces.add(reset));
        self.domains.add(Domain { clock, reset })
    }
}

/// A clock or a reset being followed to what it begins at.
struct Following<'g> {
    graph: &'g Graph<'g>,
    mode: Mode,
    /// How it follows each segment met. What is behind one is followed
    /// again when this grows.
    how: FxHashMap<usize, How>,
    open: Vec<usize>,
    found: BTreeMap<Origin, How>,
}

impl Following<'_> {
    fn follow(&mut self, from: &[Behind], how: How) {
        for (run, through) in from {
            self.run(run.clone(), how.then(*through));
        }
    }

    fn run(&mut self, run: Range<usize>, how: How) {
        for at in run {
            let grown = match self.how.get(&at) {
                Some(&held) if held.and(how) == held => continue,
                Some(&held) => held.and(how),
                None => how,
            };
            self.how.insert(at, grown);
            self.open.push(at);
        }
    }

    fn found(&mut self, origin: Origin, how: How) {
        let held = self.found.entry(origin).or_insert(how);
        *held = held.and(how);
    }

    fn enter(&mut self, slot: usize, trace: &Trace, how: How) {
        let graph = self.graph;
        for (origin, through) in trace {
            let how = how.then(*through);
            match origin {
                Origin::Input(input) => self.follow(&graph.children[slot].given[*input], how),
                origin => self.found(origin.lift(slot), how),
            }
        }
    }

    fn finish(mut self, own: Origin) -> Trace {
        let graph = self.graph;
        while let Some(at) = self.open.pop() {
            if self.found.len() > ORIGINS {
                return vec![(own, How::UNKNOWN)];
            }
            let how = self.how[&at];
            let (signal, bits) = &graph.segments[at];
            let here = || Origin::Signal(Place::here((*signal, bits.start, bits.end)));
            // Nothing drives it that is hardware: a testbench may.
            if graph.drivers[at].is_empty() {
                self.found(here(), how);
            }
            for &driver in &graph.drivers[at] {
                match driver {
                    Driver::Behind(behind) => {
                        self.follow(std::slice::from_ref(&graph.behind[behind]), how);
                    }
                    Driver::Input(input) => self.found(Origin::Input(input), how),
                    Driver::State(state) => {
                        let taken = &graph.states[state];
                        if self.mode == Mode::Clock {
                            let how = how.then(How::CLOCKED);
                            self.follow(&taken.clock, how);
                            continue;
                        }
                        self.found(Origin::State(Place::here(state)), how);
                        // An open latch passes on what it is given.
                        if taken.latch {
                            self.follow(&taken.data, how.then(How::COPY.and(How::STATE)));
                        }
                        if let Some(reset) = &taken.reset {
                            let how = how.then(graph.asserted[state].and(How::STATE));
                            self.follow(reset, how);
                        }
                    }
                    // It may be a clock of its own, as a PLL's is, or follow
                    // anything it reads.
                    Driver::Opaque(opaque) => {
                        self.found(here(), how.then(How::COPY.and(How::OPAQUE)));
                        for run in &graph.opaque[opaque].1 {
                            self.run(run.clone(), how.then(How::UNKNOWN));
                        }
                    }
                    Driver::Output { slot, output } => {
                        let child = graph.children[slot].summary;
                        let of = &child.outputs[output];
                        let trace = match self.mode {
                            Mode::Clock => of.clock,
                            Mode::Reset => of.reset,
                        };
                        self.enter(slot, &child.traces[trace], how);
                    }
                }
            }
        }
        match self.found.len() > ORIGINS {
            true => vec![(own, How::UNKNOWN)],
            false => self.found.into_iter().collect(),
        }
    }
}
