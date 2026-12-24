//! Data and resets that a register takes from one on another clock.
//!
//! A design holds far more registers than cross. One pass forward over whole
//! signals marks each with the clocks whose registers reach it through logic
//! alone, and only a register that another clock's mark reaches is then
//! followed back, bit by bit, along the signals so marked.

use std::collections::BTreeMap;
use std::ops::Range;
use std::sync::Arc;

use astli_syntax::SyntaxKind::ALWAYS_COMB_KW;
use rayon::prelude::*;
use rustc_hash::{FxHashMap, FxHashSet};

use crate::clocks::{Following, Walk, count, port_of, range};
use crate::follow::How;
use crate::{
    Clocks, Direction, InstanceId, Link, Module, ModuleId, Node, NodeKind, Of, Origin, Reach,
    Register, SignalId, ValueId, What,
};

/// What a design does not say of its clocks.
#[derive(Debug, Clone, Default)]
pub struct Known {
    /// The clock that a signal carries, by a number of the caller's: signals
    /// of one number are one clock, and following a clock back ends at them.
    pub clocks: FxHashMap<(InstanceId, SignalId), usize>,
    /// The modules in which a crossing is safe, and whose outputs any clock
    /// may read.
    pub modules: FxHashSet<ModuleId>,
    /// Signals that any clock may read.
    pub signals: FxHashSet<(ModuleId, SignalId)>,
}

impl Known {
    /// The number of the clock that begins at `origin`, if it has one.
    pub fn clock(&self, origin: &Origin) -> Option<usize> {
        match origin {
            Origin::Signal {
                instance, signal, ..
            } => self.clocks.get(&(*instance, *signal)).copied(),
            Origin::Register { .. } => None,
        }
    }
}

/// A register or a latch: its instance, and its place in [`Module::nodes`].
pub type RegisterId = (InstanceId, usize);

/// A register that gives those of another clock data, or an asynchronous
/// reset, unsafely.
#[derive(Debug, Clone)]
pub struct Crossing {
    pub from: RegisterId,
    /// The first of the registers that take it. One that takes data, or a
    /// reset, from several is only a crossing of the first.
    pub to: RegisterId,
    /// How many take it.
    pub registers: usize,
    /// What the clock of `from`, and that of `to`, begins at.
    pub clocks: [Arc<[Reach]>; 2],
    /// What makes it unsafe at `to`.
    pub hazard: Hazard,
}

/// Why a register is no first flop of a synchronizer, which takes one bit of
/// another clock and gives it to flops of its own clock alone.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Hazard {
    /// Data of another clock enables it.
    Enables,
    /// It takes more than one bit, or one bit more than once, and they may
    /// arrive in different cycles.
    Several,
    /// Something other than one next flop reads it, or nothing does.
    Alone,
    /// It is reset asynchronously, and so released at no edge of its clock.
    Resets,
}

impl Clocks {
    /// The registers whose data one of another clock takes without two flops
    /// in a row, each once for each such clock, and once more for each whose
    /// registers it resets asynchronously, but for a synchronizer's of that
    /// reset.
    ///
    /// Clocks that begin at different signals are taken as asynchronous, but
    /// for what [`Clocks::known`] says. Data that comes from an input of a
    /// top, or through what is not lowered, is of no known clock.
    pub fn crossings(&self) -> Vec<Crossing> {
        let instances: Vec<InstanceId> = self.instances().collect();
        let registers = (instances.par_iter())
            .flat_map_iter(|&at| (self.registers(at).into_iter()).map(move |it| (at, it)));
        let registers: Vec<(InstanceId, Register)> = registers.collect();
        let search = Search::new(self, &registers);
        if search.all.len() < 2 {
            return Vec::new();
        }
        let reached = search.forward(search.clock.iter().map(|(&it, &clock)| (it, clock)));
        let taken: Vec<(RegisterId, Taken)> = (registers.par_iter())
            .filter(|(at, _)| !search.trusted[at.index()])
            .filter_map(|(at, it)| Some(((*at, it.node), search.taken((*at, it.node), &reached)?)))
            .collect();
        let first = (taken.iter())
            .filter_map(|(to, it)| Some((*to, it.bit.ok()?)))
            .collect();
        let synchronized = search.synchronized(&first);

        let data = taken.into_iter().filter_map(|(to, taken)| {
            let hazard = match taken.bit {
                Ok(_) if synchronized.contains(&to) => return None,
                Ok(_) => Hazard::Alone,
                Err(hazard) => hazard,
            };
            Some((taken.from, to, hazard))
        });
        let resets = search.resets(&registers).into_iter();
        let resets = resets.map(|(from, to)| (from, to, Hazard::Resets));

        let mut found: BTreeMap<(RegisterId, u32, bool), Crossing> = BTreeMap::new();
        for (from, to, hazard) in data.chain(resets) {
            let clocks = [from, to].map(|it| search.clock[&it]);
            let key = (from, clocks[1], hazard == Hazard::Resets);
            let crossing = found.entry(key).or_insert_with(|| Crossing {
                from,
                to,
                registers: 0,
                clocks: clocks.map(|clock| search.all[clock as usize].clone()),
                hazard,
            });
            crossing.registers += 1;
        }
        found.into_values().collect()
    }
}

/// What a register takes from another clock.
struct Taken {
    /// The first register it comes from.
    from: RegisterId,
    /// The one bit of it that does, if it may be a synchronizer's first flop.
    bit: Result<u64, Hazard>,
}

/// Where a clock begins, as clocks are told apart.
#[derive(PartialEq, Eq, PartialOrd, Ord, Hash)]
enum Root {
    Known(usize),
    Signal(InstanceId, SignalId, u64, u64),
}

impl Root {
    fn of(origin: &Origin, known: &Known) -> Option<Root> {
        let Origin::Signal {
            instance,
            signal,
            bits,
        } = origin
        else {
            return None;
        };
        Some(match known.clock(origin) {
            Some(clock) => Root::Known(clock),
            None => Root::Signal(*instance, *signal, bits.start, bits.end),
        })
    }
}

struct Search<'c> {
    clocks: &'c Clocks,
    flows: Vec<Flow>,
    /// The number of each register's clock, for each that has one.
    clock: FxHashMap<RegisterId, u32>,
    /// What each clock begins at.
    all: Vec<Arc<[Reach]>>,
    /// Whether each instance is of a module whose crossings are safe, or
    /// stands in one.
    trusted: Vec<bool>,
}

impl<'c> Search<'c> {
    fn new(clocks: &'c Clocks, registers: &[(InstanceId, Register)]) -> Search<'c> {
        let mut numbers: FxHashMap<Vec<Root>, u32> = FxHashMap::default();
        let mut clock = FxHashMap::default();
        let mut all = Vec::new();
        for (at, register) in registers {
            // A latch that `always_comb` infers is a mistake of its own, and
            // what enables it is no clock.
            let what = clocks.module(*at).nodes[register.node].what;
            if what == What::Process(ALWAYS_COMB_KW) {
                continue;
            }
            let mut roots: Vec<Root> = (register.clock.iter())
                .filter(|it| !it.selects())
                .filter_map(|it| Root::of(&it.origin, &clocks.known))
                .collect();
            if roots.is_empty() {
                continue;
            }
            roots.sort_unstable();
            roots.dedup();
            let number = *numbers.entry(roots).or_insert_with(|| {
                all.push(register.clock.clone());
                all.len() as u32 - 1
            });
            clock.insert((*at, register.node), number);
        }
        let mut trusted: Vec<bool> = Vec::new();
        // Each after what holds it.
        for at in clocks.instances() {
            let within = clocks.parent(at).is_some_and(|it| trusted[it.index()]);
            trusted.push(within || clocks.known.modules.contains(&clocks.module(at).id));
        }
        let flows = (clocks.modules().par_iter())
            .map(|module| Flow::new(module, clocks))
            .collect();
        Search {
            clocks,
            flows,
            clock,
            all,
            trusted,
        }
    }

    /// Marks each signal that one of `from` reaches through logic alone with
    /// the number given for it.
    fn forward(&self, from: impl Iterator<Item = (RegisterId, u32)>) -> Marks {
        let clocks = self.clocks;
        let mut marks = Marks::new(clocks, self.all.len());
        let mut open = Vec::new();
        for ((at, node), number) in from {
            for part in &clocks.module(at).nodes[node].uses.writes {
                if marks.mark(at, part.signal, number) {
                    open.push((at, part.signal));
                }
            }
        }
        while let Some(from @ (at, signal)) = open.pop() {
            let module = clocks.module(at);
            if clocks.known.signals.contains(&(module.id, signal)) {
                continue;
            }
            let mut give = |to: (InstanceId, SignalId)| {
                if marks.pass(from, to) {
                    open.push(to);
                }
            };
            let flow = &self.flows[module.id.index()];
            for &to in &flow.within[signal.index()] {
                give((at, to));
            }
            for &(place, port) in &flow.down[signal.index()] {
                for child in clocks.elements(at, place) {
                    give((child, port));
                }
            }
            if let Some((parent, place)) = clocks.held_by(at)
                && !clocks.known.modules.contains(&module.id)
            {
                let above = &self.flows[clocks.module(parent).id.index()];
                for &to in above.up[place].get(&signal).into_iter().flatten() {
                    give((parent, to));
                }
            }
        }
        marks
    }

    /// The bits of registers that `bits` of `value` come from along the
    /// signals that `marks` marks for another clock than `own`.
    fn back(
        &self,
        at: InstanceId,
        value: ValueId,
        bits: Range<u64>,
        within: (&Marks, Option<u32>),
    ) -> BTreeMap<(RegisterId, u64, u64), How> {
        let mut walk = Walk::new(self.clocks, Following::Data);
        walk.within = Some(within);
        walk.value(at, value, bits, How::COPY);
        walk.run();
        walk.read
    }

    /// What the register `to` takes from another clock, if it does.
    fn taken(&self, to: RegisterId, reached: &Marks) -> Option<Taken> {
        let own = *self.clock.get(&to)?;
        let (at, module) = (to.0, self.clocks.module(to.0));
        let node = &module.nodes[to.1];
        let crosses = |signal| reached.other(at, signal, Some(own));
        if !(node.uses.reads.iter()).any(|part| crosses(part.signal)) {
            return None;
        }
        let from = |value: ValueId, bits: Range<u64>| {
            let mut from = self.back(at, value, bits, (reached, Some(own)));
            from.retain(|(it, ..), _| self.clock.get(it).is_some_and(|&it| it != own));
            from
        };
        let given = Given::of(node)?;
        let mut data = from(given.data, 0..module[given.data].width);
        let mut enables = (given.beside.iter()).map(|&it| from(it, 0..module[it].width));
        if let Some(mut enable) = enables.find(|it| !it.is_empty()) {
            let ((from, ..), _) = enable.pop_first().expect("it is not empty");
            let bit = Err(Hazard::Enables);
            return Some(Taken { from, bit });
        }
        let single = data.len() == 1;
        let ((source, low, high), _) = data.pop_first()?;
        let mut bit = Err(Hazard::Several);
        if single && high - low == 1 {
            let mut taking = (0..module[given.data].width)
                .filter(|&bit| !from(given.data, bit..bit + 1).is_empty());
            if let (Some(only), None) = (taking.next(), taking.next()) {
                bit = Ok(only);
            }
        }
        Some(Taken { from: source, bit })
    }

    /// Which of the registers `first`, of each one bit, gives that bit to one
    /// register of its own clock alone, unchanged but for a gate, as a
    /// synchronous reset is. Two that read it may settle differently.
    fn synchronized(&self, first: &FxHashMap<RegisterId, u64>) -> FxHashSet<RegisterId> {
        let marks = self.forward(first.keys().map(|&it| (it, 0)));
        let instances: Vec<InstanceId> = self.clocks.instances().collect();
        let reads = (instances.par_iter()).flat_map_iter(|&at| self.reads(at, &marks));
        let mut next: FxHashMap<RegisterId, Vec<bool>> = FxHashMap::default();
        for ((from, low, high), by) in reads.collect::<Vec<_>>() {
            if (first.get(&from)).is_some_and(|bit| (low..high).contains(bit)) {
                next.entry(from)
                    .or_default()
                    .push(by == Some(self.clock[&from]));
            }
        }
        (next.into_iter())
            .filter_map(|(it, by)| (by == [true]).then_some(it))
            .collect()
    }

    /// Each of `registers` that one of another clock resets, after the first
    /// that does.
    fn resets(&self, registers: &[(InstanceId, Register)]) -> Vec<(RegisterId, RegisterId)> {
        // Most share one reset, each read anew.
        let mut by: FxHashMap<*const Reach, Vec<RegisterId>> = FxHashMap::default();
        let mut found = Vec::new();
        for (at, it) in registers {
            let NodeKind::Reg {
                reset: Some(reset), ..
            } = self.clocks.module(*at).nodes[it.node].kind
            else {
                continue;
            };
            let (to, Some(origins)) = ((*at, it.node), &it.reset) else {
                continue;
            };
            let judged = !origins.is_empty() && !self.trusted[at.index()];
            let Some(own) = self.clock.get(&to).filter(|_| judged) else {
                continue;
            };
            let from = by.entry(origins.as_ptr()).or_insert_with(|| {
                let mut walk = Walk::new(self.clocks, Following::Data);
                walk.value(*at, reset.signal, 0..1, How::COPY);
                walk.run();
                walk.read.into_keys().map(|(it, ..)| it).collect()
            });
            let crosses = |it: &&RegisterId| self.clock.get(it).is_some_and(|it| it != own);
            if let Some(&from) = from.iter().find(crosses) {
                found.push((from, to));
            }
        }
        let resets: FxHashMap<RegisterId, &Register> = match found.is_empty() {
            true => return found,
            false => (registers.iter().map(|(at, it)| ((*at, it.node), it))).collect(),
        };
        let first: FxHashMap<RegisterId, Option<u64>> = (found.par_iter())
            .filter_map(|&(_, to)| Some((to, self.released(to, &resets)?)))
            .collect();
        let settled = self.synchronized(
            &(first.iter())
                .filter_map(|(&it, &bit)| Some((it, bit?)))
                .collect(),
        );
        found.retain(|(_, to)| match first.get(to) {
            Some(Some(_)) => !settled.contains(to),
            Some(None) => false,
            None => true,
        });
        found
    }

    /// The one bit of the register `it` that may change once its reset is
    /// released, `Some(None)` if none does, or `None` if more do. One that
    /// copies a register of the same clock and reset does not at the first
    /// edge, which is too soon for the other to have changed.
    fn released(
        &self,
        it: RegisterId,
        registers: &FxHashMap<RegisterId, &Register>,
    ) -> Option<Option<u64>> {
        let module = self.clocks.module(it.0);
        let data = Given::of(&module.nodes[it.1])?.data;
        let mut loose = (0..module[data].width).filter(|&bit| {
            let mut walk = Walk::new(self.clocks, Following::Copy);
            walk.value(it.0, data, bit..bit + 1, How::COPY);
            walk.run();
            let of = walk.read.first_key_value().map(|((of, ..), _)| of);
            of.is_none_or(|of| {
                self.clock.get(of) != self.clock.get(&it)
                    || registers[of].reset != registers[&it].reset
            })
        });
        match (loose.next(), loose.next()) {
            (bit, None) => Some(bit),
            _ => None,
        }
    }

    /// The bits of registers read in `at` along the signals marked, each with
    /// the clock of the register that takes them unchanged but for a gate, or
    /// `None` where something else is made of them.
    fn reads(&self, at: InstanceId, marks: &Marks) -> Vec<((RegisterId, u64, u64), Option<u32>)> {
        let clocks = self.clocks;
        let module = clocks.module(at);
        let marked = |signal| marks.other(at, signal, None);
        let mut found = Vec::new();
        for (place, node) in module.nodes.iter().enumerate() {
            if !(node.uses.reads.iter()).any(|part| marked(part.signal)) {
                continue;
            }
            let Some(given) = Given::of(node) else {
                continue;
            };
            let clock = self.clock.get(&(at, place)).copied();
            let mut read = |value: ValueId, taken: bool| {
                let bits = 0..module[value].width;
                let from = self.back(at, value, bits, (marks, None)).into_iter();
                found.extend(from.map(|(it, how)| (it, clock.filter(|_| taken && how.gated()))));
            };
            read(given.data, true);
            (given.beside.iter().chain(&given.events)).for_each(|&it| read(it, false));
        }
        // What reads them unseen.
        let opaque = (module.nodes.iter())
            .filter(|node| matches!(node.kind, NodeKind::Opaque(_)))
            .map(|node| &node.uses);
        let connections = (module.instances.iter().enumerate()).flat_map(|(place, instance)| {
            let known = clocks.elements(at, place).len() > 0;
            (instance.connections.iter())
                .filter(move |it| !known || matches!(it.link, Link::Opaque(_)))
                .map(|it| &it.uses)
        });
        let mut walk = Walk::new(clocks, Following::Data);
        walk.within = Some((marks, None));
        for part in opaque.chain(connections).flat_map(|uses| &uses.reads) {
            walk.signal(at, part.signal, range(module, part), How::COPY);
        }
        if clocks.parent(at).is_none() {
            for port in &module.ports {
                if port.direction != Direction::Input {
                    let bits = 0..module[port.signal].width().unwrap_or(u64::MAX);
                    walk.signal(at, port.signal, bits, How::COPY);
                }
            }
        }
        walk.run();
        found.extend(walk.read.into_keys().map(|it| (it, None)));
        found
    }
}

/// What a register or a latch is given.
struct Given {
    data: ValueId,
    /// What else its next value follows at its clock.
    beside: Vec<ValueId>,
    /// Its clock and its reset, or a latch's enable.
    events: Vec<ValueId>,
}

impl Given {
    fn of(node: &Node) -> Option<Given> {
        match node.kind {
            NodeKind::Reg {
                clock,
                enable,
                data,
                reset,
                ..
            } => Some(Given {
                data,
                beside: (enable.into_iter().chain(reset.map(|it| it.value))).collect(),
                events: ([clock].into_iter().chain(reset.map(|it| it.signal))).collect(),
            }),
            NodeKind::Latch { enable, data } => Some(Given {
                data,
                beside: Vec::new(),
                events: vec![enable],
            }),
            _ => None,
        }
    }
}

/// The signals that each signal of a module reaches through logic alone.
struct Flow {
    within: Vec<Vec<SignalId>>,
    /// The ports of its instances, by the place of each.
    down: Vec<Vec<(usize, SignalId)>>,
    /// Of each instance, what each of its ports drives.
    up: Vec<FxHashMap<SignalId, Vec<SignalId>>>,
}

impl Flow {
    fn new(module: &Module, clocks: &Clocks) -> Flow {
        let mut flow = Flow {
            within: vec![Vec::new(); module.signals.len()],
            down: vec![Vec::new(); module.signals.len()],
            up: vec![FxHashMap::default(); module.instances.len()],
        };
        for node in &module.nodes {
            if let NodeKind::Assign(_) = node.kind {
                for read in &node.uses.reads {
                    let written = node.uses.writes.iter().map(|it| it.signal);
                    flow.within[read.signal.index()].extend(written);
                }
            }
        }
        for (place, instance) in module.instances.iter().enumerate() {
            let Of::Module(id) = instance.of else {
                continue;
            };
            if count(instance).is_none() {
                continue;
            }
            let inner = &clocks.modules()[id.index()];
            let lowered =
                (instance.connections.iter()).filter(|it| !matches!(it.link, Link::Opaque(_)));
            for connection in lowered {
                let port = port_of(inner, connection);
                for read in &connection.uses.reads {
                    flow.down[read.signal.index()].push((place, port));
                }
                let written = connection.uses.writes.iter().map(|it| it.signal);
                flow.up[place].entry(port).or_default().extend(written);
            }
        }
        flow
    }
}

/// The numbers each signal of each instance is marked with.
pub(crate) struct Marks {
    /// Where the signals of each instance begin.
    first: Vec<usize>,
    /// How many words hold the marks of a signal, a bit for each number.
    words: usize,
    held: Vec<u64>,
}

impl Marks {
    fn new(clocks: &Clocks, numbers: usize) -> Marks {
        let words = numbers.div_ceil(64);
        let mut first = Vec::new();
        let mut all = 0;
        for at in clocks.instances() {
            first.push(all);
            all += clocks.module(at).signals.len();
        }
        Marks {
            first,
            words,
            held: vec![0; all * words],
        }
    }

    fn of(&self, at: InstanceId, signal: SignalId) -> Range<usize> {
        let from = (self.first[at.index()] + signal.index()) * self.words;
        from..from + self.words
    }

    /// Marks a signal, and returns whether that is new.
    fn mark(&mut self, at: InstanceId, signal: SignalId, number: u32) -> bool {
        let words = self.of(at, signal);
        let word = &mut self.held[words][number as usize / 64];
        let had = *word;
        *word |= 1 << (number % 64);
        *word != had
    }

    /// Marks one signal as another is, and returns whether that is new.
    fn pass(&mut self, from: (InstanceId, SignalId), to: (InstanceId, SignalId)) -> bool {
        let mut new = false;
        for (from, to) in self.of(from.0, from.1).zip(self.of(to.0, to.1)) {
            let both = self.held[to] | self.held[from];
            new |= both != self.held[to];
            self.held[to] = both;
        }
        new
    }

    /// Whether a signal is marked with a number other than `own`.
    pub fn other(&self, at: InstanceId, signal: SignalId, own: Option<u32>) -> bool {
        (self.held[self.of(at, signal)].iter().enumerate()).any(|(place, &word)| {
            let own = own.filter(|own| *own as usize / 64 == place);
            word & !own.map_or(0, |own| 1 << (own % 64)) != 0
        })
    }
}
