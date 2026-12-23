//! The clocks and resets of a design, followed through its hierarchy.

use std::collections::BTreeSet;
use std::fmt::Write;
use std::ops::Range;
use std::sync::Arc;

use astli_sema::SymbolRef;
use rayon::prelude::*;
use rustc_hash::{FxHashMap, FxHashSet};

use crate::flow::How;
use crate::summary::{self, Item, Mode, Place, PortBits, Set, Summary, Trace};
use crate::{Edge, Module, ModuleId, Modules, SignalId, Source};

/// An instance the tops build, by its place in a [`Domains`]: each top, and
/// each element of an array.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct InstanceId(u32);

/// A register or a latch of one instance.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Flop {
    pub instance: InstanceId,
    /// Its place among those of the module, in the order of their nodes.
    state: u32,
}

/// Where a clock or a reset begins.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Origin {
    /// Bits of a signal: an input of a top, a signal no hardware drives, or
    /// one that something not lowered does, as a PLL's output is.
    Signal {
        instance: InstanceId,
        signal: SignalId,
        bits: Range<u64>,
    },
    /// The output of a register or a latch, which a reset may begin at. A
    /// clock begins at that register's clock instead.
    Flop(Flop),
}

impl Origin {
    /// What origins are put in order by.
    fn key(&self) -> (InstanceId, u32, Option<(u64, u64)>) {
        match self {
            Origin::Signal {
                instance,
                signal,
                bits,
            } => (*instance, signal.0, Some((bits.start, bits.end))),
            Origin::Flop(flop) => (flop.instance, flop.state, None),
        }
    }
}

/// One origin of a clock or a reset, and all that stands between, on any of
/// the ways from it.
///
/// Of a clock, `Pos` is what the register loads at, and of a latch's enable
/// what opens it. Of a reset it is what asserts it.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Reach {
    pub origin: Origin,
    how: How,
}

impl Reach {
    /// The edge of the origin that acts; `None` where either may, as of a
    /// divided clock's.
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

    /// Whether something not lowered stands between, so that it may not
    /// begin here at all.
    pub fn opaque(&self) -> bool {
        self.how.has(How::OPAQUE)
    }

    /// Whether it only selects which other origin is used, as the select of
    /// a clock mux does.
    pub fn selects(&self) -> bool {
        !self.how.has(How::CARRIED)
    }
}

/// What a clock or a reset begins at, in order. It has none where it is a
/// constant or unconnected.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Tied(Vec<Reach>);

impl Tied {
    pub fn iter(&self) -> std::slice::Iter<'_, Reach> {
        self.0.iter()
    }

    /// Whether it begins where `other` does, but for what only selects:
    /// two such clocks are gated or divided from one source, or from the
    /// same several.
    pub fn same_origins(&self, other: &Tied) -> bool {
        fn origins(of: &Tied) -> impl Iterator<Item = &Origin> {
            of.0.iter().filter(|it| !it.selects()).map(|it| &it.origin)
        }
        origins(self).eq(origins(other))
    }
}

impl<'a> IntoIterator for &'a Tied {
    type Item = &'a Reach;
    type IntoIter = std::slice::Iter<'a, Reach>;

    fn into_iter(self) -> Self::IntoIter {
        self.iter()
    }
}

/// What reaches the data of a register without passing another one: its
/// data, its enable and the value it is reset to.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FanIn {
    /// A register of each clock and reset it comes from.
    pub flops: Vec<Launch>,
    /// The bits of the tops' inputs it comes from, and whether through
    /// logic.
    pub inputs: Vec<(Origin, bool)>,
    /// Something not lowered it comes from, which may hold state on any
    /// clock.
    pub unknown: Option<Unknown>,
}

/// A register that data comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Launch {
    pub flop: Flop,
    /// Whether logic stands between it, or another on its clock and reset,
    /// and where the data goes.
    pub logic: bool,
}

/// What is not lowered.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Unknown {
    /// A node, by its place in [`Module::nodes`].
    Node(InstanceId, usize),
    /// An instance of a module that is not known, by its place in
    /// [`Module::instances`].
    Instance(InstanceId, usize),
    /// An instance of an `extern` module.
    Extern(InstanceId),
}

struct Placed {
    module: ModuleId,
    parent: Option<InstanceId>,
    /// Its place in the parent's [`Summary::slots`].
    slot: usize,
    /// The instance in its first slot; those of the others follow.
    first: u32,
    /// Each of its module's own domains: its clock and its reset, by their
    /// places in [`Domains::tied`].
    domains: Vec<(u32, Option<u32>)>,
    /// What reaches each of its inputs.
    arrives: Vec<Arc<Arrival>>,
}

/// A [`FanIn`] as it is held, of which there are many: the top's inputs by
/// their places in [`Summary::inputs`].
#[derive(Default, PartialEq, Eq, Hash)]
struct Arrival {
    flops: Vec<Launch>,
    inputs: Set,
    /// Those of `inputs` that come through logic.
    logic: Set,
    unknown: Option<Unknown>,
}

/// The clock, the reset and the fan-in of each register the tops build.
///
/// Each module is summed up once, in parallel and after those it
/// instantiates: what its registers and outputs depend on, in terms of its
/// inputs. What the inputs bring is then followed down from the tops, an
/// instance at a time.
///
/// Whatever is not lowered is taken to depend on all it reads, and to be a
/// clock and a reset of its own besides, so two clocks are never said to be
/// one because something was not understood.
pub struct Domains {
    /// Each module's summary, but for one that no top builds.
    summaries: Vec<Summary>,
    /// Each after its parent, the instances in one's slots together.
    placed: Vec<Placed>,
    tied: Vec<Tied>,
}

impl Domains {
    pub fn new(modules: &Modules) -> Domains {
        Domains::of(modules, |id| modules.lower(id))
    }

    /// The domains of a design whose modules are what `lower` makes of
    /// each of `modules`, as one that changes them, or makes them by hand,
    /// does.
    pub fn of(modules: &Modules, lower: impl Fn(ModuleId) -> Module + Sync) -> Domains {
        let ids: Vec<ModuleId> = modules.ids().collect();
        let below: Vec<Vec<ModuleId>> = ids.par_iter().map(|&id| modules.below(id)).collect();
        let mut summaries: Vec<Option<Summary>> = ids.iter().map(|_| None).collect();
        for level in levels(&below) {
            // Those of a module that holds itself are not all made, which
            // ends the tree.
            let made: Vec<(ModuleId, Summary)> = (level.into_par_iter())
                .map(|id| {
                    let module = lower(id);
                    (
                        id,
                        Summary::new(&module, |id| summaries[id.index()].as_ref()),
                    )
                })
                .collect();
            for (id, summary) in made {
                summaries[id.index()] = Some(summary);
            }
        }
        let summaries: Vec<Summary> = (summaries.into_iter())
            .map(|summary| summary.expect("each module is on a level"))
            .collect();
        let placed = place(&modules.tops(), &summaries);
        let mut domains = Domains {
            summaries,
            placed,
            tied: Vec::new(),
        };
        domains.clocks();
        domains.arrivals();
        domains
    }

    /// Each instance, a top or one after what instantiates it.
    pub fn instances(&self) -> impl Iterator<Item = InstanceId> + use<> {
        (0..self.placed.len() as u32).map(InstanceId)
    }

    pub fn module(&self, instance: InstanceId) -> ModuleId {
        self.at(instance).module
    }

    /// What holds `instance`; `None` for a top.
    pub fn parent(&self, instance: InstanceId) -> Option<InstanceId> {
        self.at(instance).parent
    }

    /// The names of the instances down to `instance`, without the top's
    /// and joined by dots: empty for a top.
    pub fn path(&self, instance: InstanceId) -> String {
        let mut names = Vec::new();
        let mut at = instance;
        while let Some(parent) = self.parent(at) {
            names.push(&*self.summary(parent).slots[self.at(at).slot].name);
            at = parent;
        }
        names.reverse();
        names.join(".")
    }

    /// The registers and latches of `instance`, not those below it.
    pub fn flops(&self, instance: InstanceId) -> impl Iterator<Item = Flop> + use<> {
        let count = self.summary(instance).states.len() as u32;
        (0..count).map(move |state| Flop { instance, state })
    }

    /// The place of `flop` in [`Module::nodes`].
    pub fn node(&self, flop: Flop) -> usize {
        self.state(flop).node
    }

    pub fn source(&self, flop: Flop) -> Source {
        self.state(flop).source
    }

    pub fn is_latch(&self, flop: Flop) -> bool {
        self.state(flop).latch
    }

    /// The clock of a register, or the enable of a latch.
    pub fn clock(&self, flop: Flop) -> &Tied {
        &self.tied[self.domain(flop).0 as usize]
    }

    /// The asynchronous reset of a register, if it has one.
    pub fn reset(&self, flop: Flop) -> Option<&Tied> {
        (self.domain(flop).1).map(|reset| &self.tied[reset as usize])
    }

    /// Where the data of `flop` comes from.
    pub fn fan_in(&self, flop: Flop) -> FanIn {
        let found = self.resolve(flop.instance, self.state(flop).fan);
        let mut top = flop.instance;
        while let Some(parent) = self.parent(top) {
            top = parent;
        }
        let inputs = &self.summary(top).inputs;
        FanIn {
            flops: found.flops,
            inputs: (found.inputs.iter())
                .map(|input| (input_of(top, &inputs[input]), found.logic.has(input)))
                .collect(),
            unknown: found.unknown,
        }
    }

    /// The input bits of a module that reach a clock, or a latch's enable,
    /// of it or of an instance below it.
    pub fn clock_inputs(&self, id: ModuleId) -> impl Iterator<Item = (SignalId, Range<u64>)> {
        let summary = &self.summaries[id.index()];
        (summary.clocks.iter()).map(|input| bits(&summary.inputs[input]))
    }

    /// The input bits of a module that reach an asynchronous reset of it or
    /// of an instance below it.
    pub fn reset_inputs(&self, id: ModuleId) -> impl Iterator<Item = (SignalId, Range<u64>)> {
        let summary = &self.summaries[id.index()];
        (summary.resets.iter()).map(|input| bits(&summary.inputs[input]))
    }

    /// The declaration of the signal `origin` is of, or of the one that the
    /// register it is drives.
    pub fn declared(&self, origin: &Origin) -> SymbolRef {
        let (instance, signal) = match origin {
            Origin::Signal {
                instance, signal, ..
            } => (*instance, *signal),
            Origin::Flop(flop) => (flop.instance, self.state(*flop).signal),
        };
        self.summary(instance).signals[&signal].2
    }

    /// `origin` by name, from below the top: `u_pll.clk_o`, `clks_i[2]`.
    pub fn name(&self, origin: &Origin) -> String {
        match origin {
            Origin::Signal {
                instance,
                signal,
                bits,
            } => self.named(*instance, *signal, bits),
            Origin::Flop(flop) => {
                let state = self.state(*flop);
                self.named(flop.instance, state.signal, &state.bits)
            }
        }
    }

    fn named(&self, instance: InstanceId, signal: SignalId, bits: &Range<u64>) -> String {
        let path = self.path(instance);
        let dot = if path.is_empty() { "" } else { "." };
        format!(
            "{path}{dot}{}",
            spelled(self.summary(instance), signal, bits)
        )
    }

    fn at(&self, instance: InstanceId) -> &Placed {
        &self.placed[instance.0 as usize]
    }

    fn summary(&self, instance: InstanceId) -> &Summary {
        &self.summaries[self.at(instance).module.index()]
    }

    fn state(&self, flop: Flop) -> &summary::State {
        &self.summary(flop.instance).states[flop.state as usize]
    }

    fn domain(&self, flop: Flop) -> (u32, Option<u32>) {
        self.at(flop.instance).domains[self.state(flop).domain]
    }

    /// Where `place` of the module of `instance` is.
    fn below<T>(&self, instance: InstanceId, place: &Place<T>) -> InstanceId {
        below(&self.placed, instance, place)
    }

    /// Finds the clock and the reset of each register.
    fn clocks(&mut self) {
        let mut tied = Interned::default();
        // What each instance's inputs bring as a clock and as a reset. One
        // no register uses brings nothing.
        let nothing = tied.add(Vec::new());
        let mut brought: Vec<[Vec<u32>; 2]> = Vec::with_capacity(self.placed.len());
        for id in 0..self.placed.len() {
            let instance = InstanceId(id as u32);
            let placed = &self.placed[id];
            let summary = &self.summaries[placed.module.index()];
            let mine = match placed.parent {
                None => {
                    let inputs = (summary.inputs.iter()).map(|input| {
                        let reach = Reach {
                            origin: input_of(instance, input),
                            how: How::COPY,
                        };
                        tied.add(vec![reach])
                    });
                    let inputs: Vec<u32> = inputs.collect();
                    [inputs.clone(), inputs]
                }
                Some(parent) => {
                    let above = self.summary(parent);
                    let given = &above.slots[placed.slot].given;
                    let mut found = FxHashMap::default();
                    let mut bring = |trace: Option<usize>, mode: Mode| match trace {
                        None => nothing,
                        Some(trace) => *found.entry((trace, mode)).or_insert_with(|| {
                            let brought = &brought[parent.0 as usize][mode as usize];
                            let trace = &above.traces[trace];
                            let trace = follow(&self.placed, parent, trace, brought, &tied);
                            tied.add(trace)
                        }),
                    };
                    let clocks = given.iter().map(|it| bring(it.clock, Mode::Clock));
                    let clocks: Vec<u32> = clocks.collect();
                    let resets = given.iter().map(|it| bring(it.reset, Mode::Reset));
                    [clocks, resets.collect()]
                }
            };
            let mut resolve = |trace: usize, mode: Mode| {
                let trace = &summary.traces[trace];
                let trace = follow(&self.placed, instance, trace, &mine[mode as usize], &tied);
                tied.add(trace)
            };
            let domains = (summary.domains[..summary.own].iter())
                .map(|domain| {
                    let clock = resolve(domain.clock, Mode::Clock);
                    (clock, domain.reset.map(|reset| resolve(reset, Mode::Reset)))
                })
                .collect();
            self.placed[id].domains = domains;
            brought.push(mine);
        }
        self.tied = tied.all;
    }

    /// Finds what reaches the inputs of each instance.
    fn arrivals(&mut self) {
        let mut all: FxHashSet<Arc<Arrival>> = FxHashSet::default();
        let mut share = |arrival: Arrival| match all.get(&arrival) {
            Some(held) => held.clone(),
            None => {
                let arrival = Arc::new(arrival);
                all.insert(arrival.clone());
                arrival
            }
        };
        for id in 0..self.placed.len() {
            let placed = &self.placed[id];
            let arrives = match placed.parent {
                None => (0..self.summaries[placed.module.index()].inputs.len())
                    .map(|input| {
                        let mut arrival = Arrival::default();
                        arrival.inputs.insert(input);
                        share(arrival)
                    })
                    .collect(),
                Some(parent) => {
                    let given = &self.summary(parent).slots[placed.slot].given;
                    let mut found: FxHashMap<usize, Arc<Arrival>> = FxHashMap::default();
                    (given.iter())
                        .map(|given| {
                            let fan = (found.entry(given.fan))
                                .or_insert_with(|| share(self.resolve(parent, given.fan)));
                            fan.clone()
                        })
                        .collect()
                }
            };
            self.placed[id].arrives = arrives;
        }
    }

    /// What the fan `fan` of the module of `instance` begins at there.
    fn resolve(&self, instance: InstanceId, fan: usize) -> Arrival {
        let fan = &self.summary(instance).fans[fan];
        let mut found = Arrival {
            flops: (fan.domains.iter())
                .map(|(_, place, logic)| Launch {
                    flop: Flop {
                        instance: self.below(instance, place),
                        state: place.of as u32,
                    },
                    logic: *logic,
                })
                .collect(),
            unknown: fan.opaque.as_ref().map(|place| {
                let instance = self.below(instance, place);
                match place.of {
                    Item::Node(node) => Unknown::Node(instance, node),
                    Item::Instance(at) => Unknown::Instance(instance, at),
                    Item::Extern => Unknown::Extern(instance),
                }
            }),
            ..Arrival::default()
        };
        for input in fan.inputs.iter() {
            let (from, logic) = (&self.at(instance).arrives[input], fan.logic.has(input));
            found.flops.extend(from.flops.iter().map(|it| Launch {
                logic: it.logic || logic,
                ..*it
            }));
            found.inputs.union(&from.inputs);
            let through = if logic { &from.inputs } else { &from.logic };
            found.logic.union(through);
            found.unknown = found.unknown.or(from.unknown);
        }
        // Domains that differ inside a module may be one here.
        (found.flops).sort_by_key(|it| (self.domain(it.flop), it.flop));
        found.flops.dedup_by(|next, kept| {
            let same = self.domain(next.flop) == self.domain(kept.flop);
            kept.logic |= same && next.logic;
            same
        });
        found
    }

    /// The domains as text: what each module's inputs are used as, and for
    /// each register its clock, its reset and what its data comes from.
    /// `place` says where a source is.
    ///
    /// Before a name stands the edge of it that acts, and after it what is
    /// on the way.
    pub fn dump(&self, modules: &Modules, place: &dyn Fn(&Source) -> String) -> String {
        let mut out = String::new();
        let design = modules.elaboration.design();
        let definition = |id: ModuleId| &design.symbol(modules.definition(id)).name.text;
        for id in modules.ids() {
            writeln!(out, "module {} at {}", definition(id), modules.path(id)).unwrap();
            let summary = &self.summaries[id.index()];
            let mut used = |what: &str, inputs: Vec<(SignalId, Range<u64>)>| {
                if !inputs.is_empty() {
                    let inputs: Vec<String> = (inputs.iter())
                        .map(|(signal, bits)| spelled(summary, *signal, bits))
                        .collect();
                    writeln!(out, "  {what} {}", inputs.join(", ")).unwrap();
                }
            };
            used("clocks", self.clock_inputs(id).collect());
            used("resets", self.reset_inputs(id).collect());
        }
        for flop in self.instances().flat_map(|instance| self.flops(instance)) {
            let kind = if self.is_latch(flop) { "latch" } else { "reg" };
            let (name, at) = (self.name(&Origin::Flop(flop)), place(&self.source(flop)));
            writeln!(out, "{kind} {name} at {at}").unwrap();
            writeln!(out, "  clock {}", self.tied_text(self.clock(flop))).unwrap();
            if let Some(reset) = self.reset(flop) {
                writeln!(out, "  reset {}", self.tied_text(reset)).unwrap();
            }
            let fan_in = self.fan_in(flop);
            let through = |logic| if logic { ", logic" } else { "" };
            for Launch { flop, logic } in fan_in.flops {
                let name = self.name(&Origin::Flop(flop));
                let clock = self.tied_text(self.clock(flop));
                writeln!(out, "  from {name}{} on {clock}", through(logic)).unwrap();
            }
            for (origin, logic) in &fan_in.inputs {
                writeln!(out, "  from {}{}", self.name(origin), through(*logic)).unwrap();
            }
            if let Some(unknown) = fan_in.unknown {
                let (what, instance) = match unknown {
                    Unknown::Node(instance, node) => (format!("node {node}"), instance),
                    Unknown::Instance(instance, at) => (format!("instance {at}"), instance),
                    Unknown::Extern(instance) => ("extern module".to_string(), instance),
                };
                let path = self.path(instance);
                let of = if path.is_empty() { "the top" } else { &path };
                writeln!(out, "  from what is not known: {what} of {of}").unwrap();
            }
        }
        out
    }

    fn tied_text(&self, tied: &Tied) -> String {
        if tied.0.is_empty() {
            return "nothing".to_string();
        }
        let all: Vec<String> = (tied.iter())
            .map(|reach| {
                let edge = match reach.edge() {
                    Some(Edge::Pos) => "posedge",
                    Some(Edge::Neg) => "negedge",
                    None => "edge",
                };
                let mut through = Vec::new();
                for (is, name) in [
                    (reach.logic(), "logic"),
                    (reach.mux(), "mux"),
                    (reach.state(), "state"),
                    (reach.opaque(), "opaque"),
                    (reach.selects(), "selects"),
                ] {
                    if is {
                        through.push(name);
                    }
                }
                let through = match through.is_empty() {
                    true => String::new(),
                    false => format!(" ({})", through.join(", ")),
                };
                format!("{edge} {}{through}", self.name(&reach.origin))
            })
            .collect();
        all.join(", ")
    }
}

fn bits(of: &PortBits) -> (SignalId, Range<u64>) {
    (SignalId::new(of.port), of.bits.clone())
}

fn input_of(instance: InstanceId, input: &PortBits) -> Origin {
    let (signal, bits) = bits(input);
    Origin::Signal {
        instance,
        signal,
        bits,
    }
}

/// Bits of a signal of a module, as a dump writes them.
fn spelled(summary: &Summary, signal: SignalId, bits: &Range<u64>) -> String {
    let (name, width, _) = &summary.signals[&signal];
    match bits.end - bits.start {
        _ if bits.start == 0 && bits.end == width.unwrap_or(u64::MAX) => name.to_string(),
        1 => format!("{name}[{}]", bits.start),
        _ => format!("{name}[{}:{}]", bits.end - 1, bits.start),
    }
}

fn below<T>(placed: &[Placed], instance: InstanceId, place: &Place<T>) -> InstanceId {
    (place.below.iter()).fold(instance, |at, slot| {
        InstanceId(placed[at.0 as usize].first + slot)
    })
}

/// What `trace` of the module of `instance` begins at there, where its
/// inputs bring `brought`.
fn follow(
    placed: &[Placed],
    instance: InstanceId,
    trace: &Trace,
    brought: &[u32],
    tied: &Interned,
) -> Vec<Reach> {
    let mut all = Vec::new();
    for (origin, how) in trace {
        let origin = match origin {
            summary::Origin::Input(input) => {
                let from = &tied.all[brought[*input] as usize];
                all.extend(from.iter().map(|reach| Reach {
                    origin: reach.origin.clone(),
                    how: how.then(reach.how),
                }));
                continue;
            }
            summary::Origin::Signal(place) => {
                let (signal, low, high) = place.of;
                Origin::Signal {
                    instance: below(placed, instance, place),
                    signal,
                    bits: low..high,
                }
            }
            summary::Origin::State(place) => Origin::Flop(Flop {
                instance: below(placed, instance, place),
                state: place.of as u32,
            }),
        };
        all.push(Reach { origin, how: *how });
    }
    all.sort_unstable_by_key(|it| it.origin.key());
    all.dedup_by(|next, kept| {
        let same = next.origin == kept.origin;
        if same {
            kept.how = kept.how.and(next.how);
        }
        same
    });
    all
}

#[derive(Default)]
struct Interned {
    all: Vec<Tied>,
    places: FxHashMap<Tied, u32>,
}

impl Interned {
    fn add(&mut self, reaches: Vec<Reach>) -> u32 {
        let tied = Tied(reaches);
        if let Some(&place) = self.places.get(&tied) {
            return place;
        }
        let place = self.all.len() as u32;
        self.all.push(tied.clone());
        self.places.insert(tied, place);
        place
    }
}

/// The instances the modules `tops` build.
fn place(tops: &[ModuleId], summaries: &[Summary]) -> Vec<Placed> {
    let new = |module, parent, slot| Placed {
        module,
        parent,
        slot,
        first: 0,
        domains: Vec::new(),
        arrives: Vec::new(),
    };
    let mut placed: Vec<Placed> = tops.iter().map(|&top| new(top, None, 0)).collect();
    let mut at = 0;
    while at < placed.len() {
        placed[at].first = placed.len() as u32;
        let slots = &summaries[placed[at].module.index()].slots;
        let parent = Some(InstanceId(at as u32));
        placed.extend((slots.iter().enumerate()).map(|(at, slot)| new(slot.module, parent, at)));
        at += 1;
    }
    placed
}

/// The modules, each on a level after those of the modules it instantiates.
/// One that holds itself is on a level before one of those.
fn levels(below: &[Vec<ModuleId>]) -> Vec<Vec<ModuleId>> {
    fn height(at: usize, below: &[Vec<ModuleId>], heights: &mut [Option<usize>]) -> usize {
        if let Some(height) = heights[at] {
            return height;
        }
        // For what is met again below it.
        heights[at] = Some(0);
        let children: BTreeSet<usize> = below[at].iter().map(|id| id.index()).collect();
        let height = (children.into_iter())
            .map(|child| height(child, below, heights) + 1)
            .max()
            .unwrap_or(0);
        heights[at] = Some(height);
        height
    }
    let mut heights = vec![None; below.len()];
    let mut levels = Vec::new();
    for at in 0..below.len() {
        let height = height(at, below, &mut heights);
        if levels.len() <= height {
            levels.resize(height + 1, Vec::new());
        }
        levels[height].push(ModuleId(at as u32));
    }
    levels
}
