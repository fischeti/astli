//! The modules of a design made one [`Graph`], from what its outputs and its
//! registers need back to its inputs, so that what nothing reads is never
//! met. A large module that is there more than once is a graph of its own, a
//! [`Unit`], which all its instances share.
//!
//! Where all registers load at the rising edge of one clock, that is no value
//! of the graph. Everything is computed while it is low, where a gate made of
//! a latch is open, and a register is asked what its clock is in each
//! [`Phase`]: it loads at the rising edge if its clock rises with it, which
//! for a gated one is a value like any other. If that value depends on
//! something that changes while the clock is high, such as a register, it
//! could rise once more.
//!
//! Then, and for a falling edge, a second clock or a latch that is open at
//! another time, each clock is a value of the graph, and so is what a latch
//! gives out, made of what it held.

use std::ops::Range;

use astli_ir::{
    Binary, Bits as Part, Direction, Edge, Link, Module, ModuleId, NodeKind, Of, Op as Word,
    SignalId, Source, ValueId, Why,
};
use astli_sema::{Bit, Bits};
use rustc_hash::{FxHashMap, FxHashSet};

use crate::graph::{Graph, Id, Op, StateId};
use crate::{Port, Refused};

/// How deep the logic of a design may be: each value and signal on the way
/// back is a call within the one before it.
const STACK: usize = 1 << 30;

/// What a testbench does to a module: which of its nodes it runs, and so drive
/// nothing here, and the signals these read and write.
#[derive(Debug, Clone, Default)]
pub struct Tap {
    pub nodes: FxHashSet<usize>,
    pub reads: Vec<SignalId>,
    pub writes: Vec<SignalId>,
}

/// How a testbench reaches the signals of an instance, in the order of its
/// module's [`Tap`].
#[derive(Debug, Clone)]
pub struct Tapped {
    /// The instance, by its names from below the top down, and its module.
    pub path: String,
    pub module: ModuleId,
    /// Of each it reads, where among [`Design::ports`] it is, if anything but
    /// the testbench drives some of it.
    pub reads: Vec<Option<usize>>,
    pub writes: Vec<Written>,
}

/// Where a signal is that a testbench writes.
#[derive(Debug, Clone)]
pub struct Written {
    /// What its value is given to, if something but hardware drives some of it.
    pub given: Option<StateId>,
    /// The registers that hold bits of it, each with the first of those.
    pub registers: Vec<(u64, StateId)>,
}

#[derive(Debug)]
pub struct Design {
    /// The first has the ports. Each other is that of a large module that is
    /// there more than once, and comes after one that has it as a child.
    pub units: Vec<Unit>,
    pub ports: Vec<Port>,
    /// The input that a cycle raises and lowers, where registers load as
    /// their clocks change. Where all load at the rising edge of one input it
    /// is no state, and neither is any clock.
    pub clock: Option<StateId>,
    /// Whether they do.
    pub by_cycles: bool,
    /// Whether what resets a register of a unit is computed outside of it.
    pub resets_across: bool,
    /// Each instance that a testbench taps, the outer ones first and in the
    /// order written.
    pub tapped: Vec<Tapped>,
}

/// A module as one graph, with all that is below it but other units.
#[derive(Debug)]
pub struct Unit {
    pub graph: Graph,
    pub states: Vec<State>,
    /// What those it is in read of it.
    pub outputs: Vec<Id>,
    /// Which unit each one in it is, by its place in [`Design::units`].
    pub children: Vec<usize>,
    /// Each [`Op::Give`] there is.
    pub gives: Vec<Id>,
}

impl Unit {
    pub fn registers(&self) -> impl Iterator<Item = StateId> {
        let states = (0..).map(StateId).zip(&self.states);
        states
            .filter(|(_, it)| matches!(it.kind, Kind::Register { .. }))
            .map(|(id, _)| id)
    }

    /// What a register holds after the next edge.
    pub fn next(&self, register: StateId) -> Id {
        match self.states[register.index()].kind {
            Kind::Register { next, .. } => next,
            _ => unreachable!("only a register has a next value"),
        }
    }
}

#[derive(Debug)]
pub struct State {
    pub width: u32,
    pub kind: Kind,
}

#[derive(Debug)]
pub enum Kind {
    /// Given from outside: by a [`Op::Give`] to each instance of a unit.
    Input,
    /// What is read of a child.
    Output { child: usize, output: usize },
    Register {
        /// What it holds after the next edge, its reset aside.
        next: Id,
        /// It loads where this rises, or if there is none in each step, as
        /// what a latch holds while it is closed does.
        clock: Option<Id>,
        reset: Option<Held>,
        /// Whether it is no `x` at first but 0.
        is_two_state: bool,
    },
    /// Where logic feeds itself, what it feeds itself with. It has settled
    /// once `next` is what it holds.
    Loop { next: Id },
    /// What may change while the clock is high. Only a clock is made of it,
    /// and one that depends on it is refused.
    Changing,
}

/// An asynchronous reset: while `when` is 1 the register holds `value`.
#[derive(Debug, Clone, Copy)]
pub struct Held {
    pub when: Id,
    pub value: Id,
}

/// What the clock is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum Phase {
    Low,
    /// From a rising edge on, before anything has followed it.
    High,
}

/// An instance, by its place in [`Flat::instances`], in a phase.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
struct At {
    phase: Phase,
    instance: usize,
}

struct Instance<'m> {
    module: &'m Module,
    /// What it stands in, the place of the instance there, and the first bit
    /// it has of what a connection gives an array of them.
    parent: Option<(usize, usize, u64)>,
    /// The elements of each instance in it, the last of an array first.
    children: Vec<Vec<Below>>,
    /// The unit it is part of.
    unit: usize,
}

#[derive(Debug, Clone, Copy)]
enum Below {
    Instance(usize),
    /// A unit, and which child it is of the one it is in.
    Unit {
        unit: usize,
        child: usize,
    },
}

/// A unit that is being made.
#[derive(Default)]
struct Making {
    graph: Graph,
    states: Vec<Option<State>>,
    /// Whether each clock asked about depends on [`CHANGING`].
    unsteady: FxHashMap<Id, bool>,
    inputs: FxHashMap<(Phase, SignalId, Range<u64>), StateId>,
    children: Vec<usize>,
    /// The state that stands for each output of a child.
    taken: FxHashMap<(usize, usize), StateId>,
    /// Which output some bits of a signal are.
    asked: FxHashMap<(SignalId, Range<u64>), usize>,
    outputs: Vec<Option<Id>>,
    gives: Vec<Id>,
    /// The instance that stands for all there are, and where each is: the
    /// instance it is in, its place there, its first bit of what is given to
    /// an array, and which child it is.
    root: usize,
    uses: Vec<(usize, usize, u64, usize)>,
}

/// The state of each unit that is [`Kind::Changing`].
const CHANGING: StateId = StateId(0);

/// Which modules are units: those that are there more than once, where this
/// saves `least` values. One is then no small module, as what passes between
/// two units costs more than what stays in one.
fn units(modules: &[Module], top: ModuleId, least: u64, not: &FxHashSet<ModuleId>) -> Vec<bool> {
    fn visit(modules: &[Module], id: ModuleId, sizes: &mut [u64], order: &mut Vec<ModuleId>) {
        if sizes[id.index()] > 0 {
            return;
        }
        let module = &modules[id.index()];
        let mut size = 1 + module.values.len() as u64;
        for (of, count) in below(module) {
            visit(modules, of, sizes, order);
            size = size.saturating_add(sizes[of.index()].saturating_mul(count));
        }
        sizes[id.index()] = size;
        order.push(id);
    }
    let (mut sizes, mut order) = (vec![0; modules.len()], Vec::new());
    visit(modules, top, &mut sizes, &mut order);
    let mut copies = vec![0_u64; modules.len()];
    let mut are = vec![false; modules.len()];
    copies[top.index()] = 1;
    for id in order.into_iter().rev() {
        let at = id.index();
        let saved = sizes[at].saturating_mul(copies[at] - 1);
        let is_large = saved >= least && sizes[at] >= least / 20;
        are[at] = copies[at] > 1 && is_large && !not.contains(&id);
        let copies_of = if are[at] { 1 } else { copies[at] };
        for (of, count) in below(&modules[at]) {
            copies[of.index()] = copies[of.index()].saturating_add(copies_of * count);
        }
    }
    are
}

/// The modules in one, and how many of each there are in an array.
pub fn below(module: &Module) -> impl Iterator<Item = (ModuleId, u64)> {
    module.instances.iter().filter_map(|it| match it.of {
        Of::Module(id) if !is_left_out(it) => Some((id, it.count().unwrap_or(1))),
        _ => None,
    })
}

/// Whether an instance that a `bind` adds only looks at the design: most of
/// those are checkers, whose clocked assertions are not run either.
pub fn is_left_out(instance: &astli_ir::Instance) -> bool {
    instance.is_bound
        && (instance.connections.iter()).all(|it| it.direction == Some(Direction::Input))
}

/// What drives a signal.
#[derive(Debug, Clone, Default)]
struct Drivers {
    /// By their bits.
    each: Vec<Driver>,
    /// Whether two drive the same bit.
    clash: bool,
}

/// What drives some bits of a signal.
#[derive(Debug, Clone)]
struct Driver {
    bits: Range<u64>,
    by: By,
}

#[derive(Debug, Clone, Copy)]
enum By {
    Node(usize),
    /// A connection of an instance, from its bit `low` up.
    Port {
        instance: usize,
        connection: usize,
        low: u64,
    },
    /// A testbench, from the signal's bit `low` up.
    Bench {
        signal: SignalId,
        low: u64,
    },
}

/// What is made of a value: `None` while it is being made.
type Made = FxHashMap<(At, ValueId, Range<u64>), Option<Id>>;

struct Flat<'m> {
    modules: &'m [Module],
    /// Of each module, if there is a testbench.
    taps: &'m [Tap],
    /// The values asked for by some of their bits, though they compute.
    by_bits: &'m FxHashSet<(ModuleId, ValueId)>,
    /// Those that would have to be for what feeds itself not to.
    looped: &'m mut Vec<(ModuleId, ValueId)>,
    /// Which modules are units, and those that can't be.
    are_units: Vec<bool>,
    no_units: &'m mut Vec<ModuleId>,
    /// The values that are being made, each for the one before it.
    within: Vec<(At, ValueId)>,
    /// The input at whose rising edge all registers load, if that is so.
    clock: Option<SignalId>,
    /// Whether it is not.
    is_unfit: bool,
    /// What drives each signal of a module, once an instance of it is met.
    drivers: Vec<Option<Vec<Drivers>>>,
    instances: Vec<Instance<'m>>,
    /// Each unit, by the module it is, but for the one that is being made,
    /// which is `here`.
    units: Vec<Making>,
    unit_of: FxHashMap<ModuleId, usize>,
    here: Making,
    at: usize,
    made: Made,
    /// What a testbench gives each signal of an instance that it writes.
    given: FxHashMap<(usize, SignalId), StateId>,
    /// The register that each node of an instance is.
    registers: FxHashMap<(usize, usize), StateId>,
    /// Those whose next value is not made yet.
    open: Vec<(StateId, usize, usize)>,
    /// The outputs of units that are not made yet.
    open_outputs: Vec<(usize, usize, SignalId, Range<u64>)>,
    loops: FxHashMap<(At, ValueId, Range<u64>), StateId>,
    refused: Vec<Refused>,
}

/// The design below `top`, whose input `clock` is not one of its ports, with
/// a unit for each module that saves `least` values. What a testbench does to
/// each module is in `taps`, which is empty if there is none.
pub fn flatten(
    modules: &[Module],
    top: ModuleId,
    clock: Option<&str>,
    least: u64,
    taps: &[Tap],
) -> Result<Design, Vec<Refused>> {
    let module = &modules[top.index()];
    let named = |clock: &str| {
        let is = |it: &&astli_ir::Port| {
            let signal = &module[it.signal];
            *signal.name == *clock && signal.width() == Some(1) && it.direction == Direction::Input
        };
        let port = module.ports.iter().find(is);
        port.map(|it| it.signal).ok_or_else(|| {
            vec![Refused {
                path: String::new(),
                why: format!("it has no input `{clock}` of one bit"),
                source: None,
            }]
        })
    };
    let clock = clock.map(named).transpose()?;
    std::thread::scope(|scope| {
        let flat = || {
            // Which values are asked for by their bits is found by the loops
            // that others make, so that one flattened for it costs nothing.
            let mut by_bits = FxHashSet::default();
            let mut by_cycles = clock.is_some();
            let mut no_units = above_tapped(modules, taps);
            loop {
                let (mut looped, mut no) = (Vec::new(), Vec::new());
                let only = clock.filter(|_| by_cycles);
                let are_units = units(modules, top, least, &no_units);
                let flat = Flat::new(
                    modules,
                    taps,
                    top,
                    only,
                    &by_bits,
                    &mut looped,
                    are_units,
                    &mut no,
                );
                let Some(design) = flat.run(clock) else {
                    by_cycles = false;
                    continue;
                };
                let before = by_bits.len() + no_units.len();
                by_bits.extend(looped);
                no_units.extend(no);
                if by_bits.len() + no_units.len() == before {
                    return design;
                }
            }
        };
        let thread = std::thread::Builder::new().stack_size(STACK);
        let thread = thread.spawn_scoped(scope, flat).expect("a thread starts");
        thread
            .join()
            .unwrap_or_else(|it| std::panic::resume_unwind(it))
    })
}

fn width(module: &Module, signal: SignalId) -> u64 {
    module[signal].width().unwrap_or(0)
}

impl<'m> Flat<'m> {
    #[allow(clippy::too_many_arguments)]
    fn new(
        modules: &'m [Module],
        taps: &'m [Tap],
        top: ModuleId,
        clock: Option<SignalId>,
        by_bits: &'m FxHashSet<(ModuleId, ValueId)>,
        looped: &'m mut Vec<(ModuleId, ValueId)>,
        are_units: Vec<bool>,
        no_units: &'m mut Vec<ModuleId>,
    ) -> Flat<'m> {
        let mut flat = Flat {
            modules,
            taps,
            by_bits,
            looped,
            are_units,
            no_units,
            within: Vec::new(),
            clock,
            is_unfit: false,
            drivers: vec![None; modules.len()],
            instances: Vec::new(),
            units: vec![Making::default()],
            unit_of: FxHashMap::default(),
            here: Making::new(0),
            at: 0,
            made: Made::default(),
            given: FxHashMap::default(),
            registers: FxHashMap::default(),
            open: Vec::new(),
            open_outputs: Vec::new(),
            loops: FxHashMap::default(),
            refused: Vec::new(),
        };
        flat.build(top, None, 0);
        flat
    }

    /// Does `then` where `unit` is the one being made.
    fn enter<R>(&mut self, unit: usize, then: impl FnOnce(&mut Self) -> R) -> R {
        let before = std::mem::replace(&mut self.at, unit);
        std::mem::swap(&mut self.here, &mut self.units[before]);
        std::mem::swap(&mut self.here, &mut self.units[unit]);
        let done = then(self);
        std::mem::swap(&mut self.here, &mut self.units[unit]);
        std::mem::swap(&mut self.here, &mut self.units[before]);
        self.at = before;
        done
    }

    /// Adds an instance of `module` and those below it to `unit`.
    fn build(
        &mut self,
        module: ModuleId,
        parent: Option<(usize, usize, u64)>,
        unit: usize,
    ) -> usize {
        let at = self.instances.len();
        let module = &self.modules[module.index()];
        self.instances.push(Instance {
            module,
            parent,
            children: Vec::new(),
            unit,
        });
        if self.drivers[module.id.index()].is_none() {
            let tap = self.taps.get(module.id.index());
            self.drivers[module.id.index()] = Some(drivers(module, tap));
            self.judge(module, at);
        }
        for (place, instance) in module.instances.iter().enumerate() {
            let mut children = Vec::new();
            if let Of::Module(of) = instance.of
                && !is_left_out(instance)
            {
                let each = 0..instance.count().unwrap_or(1);
                children.extend(each.map(|element| self.below(of, (at, place, element), unit)));
            }
            self.instances[at].children.push(children);
        }
        at
    }

    /// An instance of `module` at `place`, in `unit`.
    fn below(&mut self, module: ModuleId, place: (usize, usize, u64), unit: usize) -> Below {
        if !self.are_units[module.index()] {
            return Below::Instance(self.build(module, Some(place), unit));
        }
        let of = match self.unit_of.get(&module) {
            Some(&of) => of,
            None => {
                let of = self.units.len();
                self.unit_of.insert(module, of);
                self.units.push(Making::new(self.instances.len()));
                self.build(module, Some(place), of);
                of
            }
        };
        let child = self.enter(unit, |it| {
            it.here.children.push(of);
            it.here.children.len() - 1
        });
        let (instance, at, element) = place;
        self.enter(of, |it| {
            it.here.uses.push((instance, at, element, child));
        });
        Below::Unit { unit: of, child }
    }

    fn path(&self, mut at: usize) -> String {
        let mut names = Vec::new();
        while let Some((parent, place, _)) = self.instances[at].parent {
            names.push(&*self.instances[parent].module.instances[place].name);
            at = parent;
        }
        names.reverse();
        names.join(".")
    }

    fn refuse(&mut self, instance: usize, source: Option<Source>, why: impl Into<String>) {
        let refused = Refused {
            path: self.path(instance),
            why: why.into(),
            source,
        };
        if !self.refused.contains(&refused) {
            self.refused.push(refused);
        }
    }

    /// Refuses what of `module` cannot be simulated, whatever it is
    /// connected to.
    fn judge(&mut self, module: &Module, at: usize) {
        if module.prototype {
            self.refuse(at, None, "only the ports of the module are declared");
        }
        for port in &module.ports {
            let signal = &module[port.signal];
            if signal.width().is_none_or(|it| it > u64::from(u32::MAX)) {
                self.refuse(at, None, format!("`{}` has no fixed size", signal.name));
            } else if !matches!(port.direction, Direction::Input | Direction::Output) {
                self.refuse(at, None, format!("`{}` goes both ways", signal.name));
            }
        }
        if (module.values.iter()).any(|it| it.width > u64::from(u32::MAX)) {
            self.refuse(at, None, "a value of more than 2^32 bits");
        }
        let run = self.taps.get(module.id.index()).map(|it| &it.nodes);
        for (place, node) in module.nodes.iter().enumerate() {
            if run.is_some_and(|it| it.contains(&place)) {
                continue;
            }
            // Whatever else is not lowered matters where something reads it.
            if let NodeKind::Opaque(it) = node.kind
                && node.uses.writes_beyond
            {
                self.refuse(at, Some(it.source), opaque(it.why));
            }
        }
        for instance in module.instances.iter().filter(|it| !is_left_out(it)) {
            let source = Some(instance.source);
            match &instance.of {
                Of::Unknown(name) => {
                    self.refuse(at, source, format!("nothing declares the module `{name}`"));
                    continue;
                }
                Of::Module(_) if instance.dims.is_none() => {
                    self.refuse(at, source, "how many instances there are is not known");
                }
                Of::Module(_) => {}
            }
            for connection in &instance.connections {
                if let Link::Opaque(it) = connection.link {
                    self.refuse(at, Some(it.source), opaque(it.why));
                }
            }
        }
    }

    /// The design, or none if its registers do not all load at the rising
    /// edge of the clock there is.
    fn run(mut self, pulsed: Option<SignalId>) -> Option<Result<Design, Vec<Refused>>> {
        if !self.refused.is_empty() {
            return Some(Err(self.refused));
        }
        let top = At {
            phase: Phase::Low,
            instance: 0,
        };
        let module = self.instances[0].module;
        let mut ports = Vec::new();
        for port in &module.ports {
            let width = width(module, port.signal);
            let name = module[port.signal].name.to_string();
            let input = port.direction == Direction::Input;
            if input && Some(port.signal) == pulsed {
                continue;
            }
            let value = self.signal(top, port.signal, 0..width);
            ports.push(Port {
                name,
                width: width as u32,
                input,
                value,
            });
        }
        let reads = self.tap_reads(&mut ports);
        loop {
            if self.is_unfit {
                return None;
            }
            if let Some((state, instance, node)) = self.open.pop() {
                self.enter(self.instances[instance].unit, |it| {
                    let kind = it.register(state, instance, node);
                    let width = match kind {
                        Kind::Register { next, .. } => it.here.graph.width(next),
                        _ => unreachable!("a register is one"),
                    };
                    it.here.states[state.index()] = Some(State { width, kind });
                });
            } else if let Some((unit, output, signal, bits)) = self.open_outputs.pop() {
                self.enter(unit, |it| {
                    let at = At {
                        phase: Phase::Low,
                        instance: it.here.root,
                    };
                    it.here.outputs[output] = Some(it.signal(at, signal, bits));
                });
            } else {
                break;
            }
        }
        if !self.refused.is_empty() {
            return Some(Err(self.refused));
        }
        let tapped = (reads.into_iter())
            .map(|(instance, reads)| Tapped {
                path: self.path(instance),
                module: self.instances[instance].module.id,
                reads,
                writes: self.tap_writes(instance),
            })
            .collect();
        let clock = pulsed.and_then(|it| self.here.inputs.get(&(Phase::Low, it, 0..1)).copied());
        self.units[0] = self.here;
        let units: Vec<Unit> = self.units.into_iter().map(Making::made).collect();
        Some(Ok(Design {
            resets_across: resets_across(&units),
            units,
            ports,
            clock,
            by_cycles: self.clock.is_some(),
            tapped,
        }))
    }

    /// Each instance that is tapped, and where among `ports`, to which they
    /// are added, the signals are that the testbench reads of it.
    fn tap_reads(&mut self, ports: &mut Vec<Port>) -> Vec<(usize, Vec<Option<usize>>)> {
        let mut tapped = Vec::new();
        for instance in 0..self.instances.len() {
            let module = self.instances[instance].module;
            let Some(tap) = self.taps.get(module.id.index()).filter(|it| it.is_any()) else {
                continue;
            };
            let at = At {
                phase: Phase::Low,
                instance,
            };
            let reads = tap.reads.iter().map(|&signal| {
                let drivers = self.drivers[module.id.index()].as_ref();
                let of = &drivers.expect("it has an instance")[signal.index()];
                let port = module.ports.get(signal.index());
                let is_given = port.is_some_and(|it| it.direction == Direction::Input)
                    && self.instances[instance].parent.is_some();
                let is_driven = (of.each.iter()).any(|it| !matches!(it.by, By::Bench { .. }));
                if !is_given && !is_driven {
                    return None;
                }
                let width = width(module, signal);
                let value = self.signal(at, signal, 0..width);
                ports.push(Port {
                    name: module[signal].name.to_string(),
                    width: width as u32,
                    input: false,
                    value,
                });
                Some(ports.len() - 1)
            });
            tapped.push((instance, reads.collect()));
        }
        tapped
    }

    /// What holds each signal of `instance` that the testbench writes.
    fn tap_writes(&self, instance: usize) -> Vec<Written> {
        let module = self.instances[instance].module.id.index();
        let drivers = self.drivers[module].as_ref().expect("it has an instance");
        let writes = self.taps[module].writes.iter().map(|&signal| {
            let registers = drivers[signal.index()].each.iter().filter_map(|it| {
                let By::Node(node) = it.by else { return None };
                let register = self.registers.get(&(instance, node))?;
                Some((it.bits.start, *register))
            });
            let given = self.given.get(&(instance, signal)).copied();
            let registers = registers.collect();
            Written { given, registers }
        });
        writes.collect()
    }

    fn add_state(&mut self, state: Option<State>) -> StateId {
        self.here.states.push(state);
        StateId(self.here.states.len() as u32 - 1)
    }

    /// What the register at `node` of `instance` does at an edge.
    fn register(&mut self, state: StateId, instance: usize, node: usize) -> Kind {
        let module = self.instances[instance].module;
        let node = &module.nodes[node];
        let at = |phase| At { phase, instance };
        let mut written = node.uses.writes.iter();
        let is_two_state = written.all(|it| !module[it.signal].ty.four_state());
        let (clock, edge, enable, data, reset) = match node.kind {
            NodeKind::Reg {
                clock,
                edge,
                enable,
                data,
                reset,
            } => (clock, edge, enable, data, reset),
            NodeKind::Latch { enable, data } => {
                let bits = 0..module[data].width;
                return Kind::Register {
                    next: self.open_latch(at(Phase::Low), state, enable, data, bits),
                    clock: None,
                    reset: None,
                    is_two_state,
                };
            }
            _ => unreachable!("only a register or a latch is open"),
        };
        let [before, after] = [Phase::Low, Phase::High].map(|phase| {
            let clock = self.whole(at(phase), clock);
            match edge {
                Edge::Pos => clock,
                Edge::Neg => self.here.graph.not(clock),
            }
        });
        // A constant has no edge.
        let is_clocked = self.here.graph.known(before).is_none() || before != after;
        let is_looked_at = is_clocked && self.clock.is_none();
        let mut loads = after;
        if is_looked_at {
            loads = self.here.graph.filled(Bit::One, 1);
        } else if !self.here.graph.is(before, Bit::Zero) {
            self.is_unfit |= is_clocked;
            loads = self.here.graph.filled(Bit::Zero, 1);
        }
        // It is gated by what may change while the clock is high.
        self.is_unfit |= self.is_unsteady(loads);
        if let Some(enable) = enable {
            let enable = self.whole(at(Phase::Low), enable);
            loads = self.here.graph.binary(astli_ir::Binary::And, loads, enable);
        }
        let data = self.whole(at(Phase::Low), data);
        let held = self.here.graph.state(state, self.here.graph.width(data));
        let next = self.here.graph.mux(loads, data, held);
        let reset = reset.map(|it| {
            let signal = self.whole(at(Phase::Low), it.signal);
            let held = Held {
                when: match it.edge {
                    Edge::Pos => signal,
                    Edge::Neg => self.here.graph.not(signal),
                },
                value: self.whole(at(Phase::Low), it.value),
            };
            if self.depends(held.value, |_| true) {
                // It may be one that each instance has another of.
                if self.at != 0 {
                    let unit = self.instances[self.here.root].module.id;
                    self.no_units.push(unit);
                }
                let why = "an asynchronous reset to a value that is no constant";
                self.refuse(instance, Some(node.source), why);
            }
            held
        });
        Kind::Register {
            next,
            clock: is_looked_at.then_some(before),
            reset,
            is_two_state,
        }
    }

    /// `bits` of a signal.
    fn signal(&mut self, at: At, signal: SignalId, bits: Range<u64>) -> Id {
        let Instance { module, parent, .. } = self.instances[at.instance];
        let is_unit = self.at > 0 && at.instance == self.here.root;
        // The ports are the first signals.
        let port = module.ports.get(signal.index());
        if port.is_some_and(|it| it.direction == Direction::Input) {
            return match parent {
                _ if is_unit => self.unit_input(at, signal, bits),
                Some((parent, place, element)) => {
                    self.input(at, signal, bits, (parent, place, element))
                }
                None => self.top_input(at, signal, bits),
            };
        }
        let drivers = self.drivers[module.id.index()].as_ref();
        let Drivers { each, clash } = &drivers.expect("it has an instance")[signal.index()];
        if *clash {
            let why = format!("more than one thing drives `{}`", module[signal].name);
            self.refuse(at.instance, None, why);
            return self.here.graph.undef((bits.end - bits.start) as u32);
        }
        let first = each.partition_point(|it| it.bits.end <= bits.start);
        let drivers: Vec<Driver> = (each[first..].iter())
            .take_while(|it| it.bits.start < bits.end)
            .cloned()
            .collect();
        let mut parts = Vec::new();
        let mut low = bits.start;
        for driver in drivers {
            if driver.bits.start > low {
                parts.push(self.here.graph.undef((driver.bits.start - low) as u32));
            }
            let from = low.max(driver.bits.start);
            low = bits.end.min(driver.bits.end);
            let start = driver.bits.start;
            parts.push(self.driven(at, driver.by, from - start..low - start));
        }
        if low < bits.end {
            parts.push(self.here.graph.undef((bits.end - low) as u32));
        }
        self.here.graph.concat(parts)
    }

    fn top_input(&mut self, at: At, signal: SignalId, bits: Range<u64>) -> Id {
        if Some(signal) == self.clock {
            let high = at.phase == Phase::High;
            return self.here.graph.filled(high.into(), 1);
        }
        let width = width(self.instances[0].module, signal) as u32;
        let state = self.input_at(Phase::Low, signal, 0..width.into());
        let whole = self.here.graph.state(state, width);
        self.cut(whole, bits)
    }

    /// The state that some bits of an input are.
    fn input_at(&mut self, phase: Phase, signal: SignalId, bits: Range<u64>) -> StateId {
        let width = (bits.end - bits.start) as u32;
        let key = (phase, signal, bits);
        if let Some(&state) = self.here.inputs.get(&key) {
            return state;
        }
        let kind = Kind::Input;
        let state = self.add_state(Some(State { width, kind }));
        self.here.inputs.insert(key, state);
        state
    }

    /// `bits` of an input of a unit: a state, which each that has the unit
    /// in it gives a value of its own, or a constant that all give it.
    fn unit_input(&mut self, at: At, signal: SignalId, bits: Range<u64>) -> Id {
        let width = (bits.end - bits.start) as u32;
        if let Some(&state) = (self.here.inputs).get(&(at.phase, signal, bits.clone())) {
            return self.here.graph.state(state, width);
        }
        let mut given = Vec::new();
        let mut known: Option<Option<Bits>> = None;
        let mut any_unsteady = false;
        for (instance, place, element, child) in self.here.uses.clone() {
            let unit = self.instances[instance].unit;
            let (value, constant, is_unsteady) = self.enter(unit, |it| {
                let instance = At { instance, ..at };
                let module = it.instances[at.instance].module;
                let value = it.given(module, instance, signal, bits.clone(), place, element);
                let is_unsteady = at.phase == Phase::High && it.is_unsteady(value);
                (value, it.here.graph.known(value).cloned(), is_unsteady)
            });
            any_unsteady |= is_unsteady;
            given.push((unit, child, value));
            match &known {
                None => known = Some(constant),
                Some(before) if *before != constant => known = Some(None),
                Some(_) => {}
            }
        }
        if let Some(Some(constant)) = known {
            return self.here.graph.constant(constant);
        }
        if any_unsteady {
            // That a clock depends on it is only seen where it is made.
            self.no_units.push(self.instances[at.instance].module.id);
            return self.here.graph.undef(width);
        }
        let state = self.input_at(at.phase, signal, bits);
        for (unit, child, value) in given {
            self.enter(unit, |it| {
                let give = it.here.graph.give(child as u32, state, value);
                it.here.gives.push(give);
            });
        }
        self.here.graph.state(state, width)
    }

    /// `bits` of the input `signal` of an instance: those of what its parent
    /// gives it.
    fn input(
        &mut self,
        at: At,
        signal: SignalId,
        bits: Range<u64>,
        (parent, place, element): (usize, usize, u64),
    ) -> Id {
        let module = self.instances[at.instance].module;
        let at = At {
            instance: parent,
            ..at
        };
        self.given(module, at, signal, bits, place, element)
    }

    /// `bits` of what the instance at `at` gives the input `signal` of an
    /// element of the instance at `place` in it, one of `module`.
    fn given(
        &mut self,
        module: &Module,
        at: At,
        signal: SignalId,
        bits: Range<u64>,
        place: usize,
        element: u64,
    ) -> Id {
        let name = &module[signal].name;
        let connections = &self.instances[at.instance].module.instances[place].connections;
        match connections.iter().find(|it| it.port == *name) {
            Some(connection) => {
                let Link::In(value) = connection.link else {
                    unreachable!("an input is given a value");
                };
                let low = element * width(module, signal);
                self.value(at, value, low + bits.start..low + bits.end)
            }
            None => self.here.graph.undef((bits.end - bits.start) as u32),
        }
    }

    /// `bits` of what a driver drives, counted from its first.
    fn driven(&mut self, at: At, by: By, bits: Range<u64>) -> Id {
        let module = self.instances[at.instance].module;
        let (node, value) = match by {
            By::Port {
                instance,
                connection,
                low,
            } => return self.output(at, instance, connection, low + bits.start..low + bits.end),
            By::Bench { signal, low } => {
                let width = width(module, signal) as u32;
                let state = match self.given.get(&(at.instance, signal)) {
                    Some(&state) => state,
                    None => {
                        let kind = Kind::Input;
                        let state = self.add_state(Some(State { width, kind }));
                        self.given.insert((at.instance, signal), state);
                        state
                    }
                };
                let whole = self.here.graph.state(state, width);
                return self.cut(whole, low + bits.start..low + bits.end);
            }
            By::Node(node) => match module.nodes[node].kind {
                NodeKind::Assign(value) => return self.value(at, value, bits),
                NodeKind::Latch { enable, data } => {
                    if self.clock.is_none() {
                        let state = self.register_at(at.instance, node);
                        return self.open_latch(at, state, enable, data, bits);
                    }
                    return self.latch(at, enable, data, bits);
                }
                NodeKind::Reg { data, .. } => (node, data),
                NodeKind::Opaque(it) => {
                    self.refuse(at.instance, Some(it.source), opaque(it.why));
                    return self.here.graph.undef((bits.end - bits.start) as u32);
                }
                NodeKind::Simulation => unreachable!("it drives nothing"),
            },
        };
        if at.phase == Phase::High {
            return self
                .here
                .graph
                .state(CHANGING, (bits.end - bits.start) as u32);
        }
        let state = self.register_at(at.instance, node);
        let whole = self.here.graph.state(state, module[value].width as u32);
        self.cut(whole, bits)
    }

    /// What the register or the latch at `node` of an instance holds.
    fn register_at(&mut self, instance: usize, node: usize) -> StateId {
        if let Some(&state) = self.registers.get(&(instance, node)) {
            return state;
        }
        let state = self.add_state(None);
        self.registers.insert((instance, node), state);
        self.open.push((state, instance, node));
        state
    }

    /// `bits` of a latch, where `state` is what it holds while it is closed.
    fn open_latch(
        &mut self,
        at: At,
        state: StateId,
        enable: ValueId,
        data: ValueId,
        bits: Range<u64>,
    ) -> Id {
        let width = self.instances[at.instance].module[data].width as u32;
        let held = self.here.graph.state(state, width);
        let held = self.cut(held, bits.clone());
        let open = self.whole(at, enable);
        let data = self.value(at, data, bits);
        self.here.graph.mux(open, data, held)
    }

    /// `bits` of a latch of a design that runs by cycles, which is one that is
    /// open while the clock is low, so that it holds nothing then. While the
    /// clock is high it passes on what was there before the edge, if it closes.
    fn latch(&mut self, at: At, enable: ValueId, data: ValueId, bits: Range<u64>) -> Id {
        let phase = |phase| At { phase, ..at };
        let open = self.whole(phase(Phase::Low), enable);
        self.is_unfit |= !self.here.graph.is(open, Bit::One);
        let width = (bits.end - bits.start) as u32;
        let before = self.value(phase(Phase::Low), data, bits);
        if at.phase == Phase::Low {
            return before;
        }
        let open = self.whole(at, enable);
        let changing = self.here.graph.state(CHANGING, width);
        self.here.graph.mux(open, changing, before)
    }

    /// Whether `clock` depends on what may change while the clock is high.
    fn is_unsteady(&mut self, clock: Id) -> bool {
        if let Some(&known) = self.here.unsteady.get(&clock) {
            return known;
        }
        let found = self.depends(clock, |state| state == CHANGING);
        self.here.unsteady.insert(clock, found);
        found
    }

    /// Whether `value` is made of a state that `is` one asked about.
    fn depends(&self, value: Id, is: impl Fn(StateId) -> bool) -> bool {
        let mut seen = FxHashSet::default();
        let mut open = vec![value];
        while let Some(id) = open.pop() {
            match self.here.graph[id].op {
                Op::State(state) if is(state) => return true,
                _ if seen.insert(id) => self.here.graph[id].op.operands(|it| open.push(it)),
                _ => {}
            }
        }
        false
    }

    /// `bits` of what the output of an instance drives, those of an array's
    /// elements side by side.
    fn output(&mut self, at: At, instance: usize, connection: usize, bits: Range<u64>) -> Id {
        let of = &self.instances[at.instance];
        let port = &of.module.instances[instance].connections[connection].port;
        let children = of.children[instance].clone();
        let module = match children[0] {
            Below::Instance(at) => self.instances[at].module,
            Below::Unit { unit, .. } => self.instances[self.units[unit].root].module,
        };
        let mut ports = module.ports.iter();
        let signal = ports
            .find(|it| module[it.signal].name == *port)
            .expect("a connection names a port")
            .signal;
        let width = width(module, signal);
        let mut parts = Vec::new();
        let mut low = bits.start;
        while low < bits.end {
            let (element, from) = (low / width, low % width);
            let to = width.min(from + bits.end - low);
            parts.push(match children[element as usize] {
                Below::Instance(instance) => self.signal(At { instance, ..at }, signal, from..to),
                Below::Unit { unit, child } => {
                    self.unit_output(at.phase, unit, child, signal, from..to)
                }
            });
            low += to - from;
        }
        self.here.graph.concat(parts)
    }

    /// `bits` of what a unit gives out.
    fn unit_output(
        &mut self,
        phase: Phase,
        unit: usize,
        child: usize,
        signal: SignalId,
        bits: Range<u64>,
    ) -> Id {
        let width = (bits.end - bits.start) as u32;
        if phase == Phase::High {
            let root = self.units[unit].root;
            self.no_units.push(self.instances[root].module.id);
            return self.here.graph.undef(width);
        }
        let of = &mut self.units[unit];
        let output = *of.asked.entry((signal, bits.clone())).or_insert_with(|| {
            of.outputs.push(None);
            let output = of.outputs.len() - 1;
            self.open_outputs.push((unit, output, signal, bits));
            output
        });
        let state = match self.here.taken.get(&(child, output)) {
            Some(&state) => state,
            None => {
                let kind = Kind::Output { child, output };
                let state = self.add_state(Some(State { width, kind }));
                self.here.taken.insert((child, output), state);
                state
            }
        };
        self.here.graph.state(state, width)
    }

    fn whole(&mut self, at: At, value: ValueId) -> Id {
        let width = self.instances[at.instance].module[value].width;
        self.value(at, value, 0..width)
    }

    fn cut(&mut self, of: Id, bits: Range<u64>) -> Id {
        let width = (bits.end - bits.start) as u32;
        self.here.graph.extract(of, bits.start as u32, width)
    }

    /// `bits` of a value. Of what only carries bits no others are asked for,
    /// so that a signal that feeds other bits of itself is no loop.
    fn value(&mut self, at: At, value: ValueId, bits: Range<u64>) -> Id {
        let module = self.instances[at.instance].module;
        let of = &module[value];
        let module = module.id;
        match &of.op {
            Word::Constant(known) => {
                let bits = known.slice(bits.start as i64, (bits.end - bits.start) as u32);
                return self.here.graph.constant(bits);
            }
            Word::Undef => return self.here.graph.undef((bits.end - bits.start) as u32),
            Word::Extract { of, low } => {
                return self.value(at, *of, low + bits.start..low + bits.end);
            }
            Word::Read { .. } | Word::Concat(_) => {}
            _ if self.by_bits.contains(&(module, value)) => {}
            _ if bits != (0..of.width) => {
                let whole = self.whole(at, value);
                return self.cut(whole, bits);
            }
            _ => {}
        }
        let key = (at, value, bits.clone());
        match self.made.get(&key) {
            Some(Some(made)) => return *made,
            Some(None) => {
                let width = (bits.end - bits.start) as u32;
                let state = match self.loops.get(&key) {
                    Some(&state) => state,
                    None => {
                        self.cut_loop(at, value);
                        let state = self.add_state(None);
                        self.loops.insert(key, state);
                        state
                    }
                };
                return self.here.graph.state(state, width);
            }
            None => {}
        }
        self.made.insert(key.clone(), None);
        self.within.push((at, value));
        let made = self.op(at, value, bits);
        self.within.pop();
        if let Some(state) = self.loops.get(&key) {
            self.here.states[state.index()] = Some(State {
                width: self.here.graph.width(made),
                kind: Kind::Loop { next: made },
            });
        }
        self.made.insert(key, Some(made));
        made
    }

    /// Notes, of the values through which one is found to need itself, those
    /// whose bits each need only some of an operand.
    fn cut_loop(&mut self, first: At, last: ValueId) {
        for (at, value) in self.within.iter().rev() {
            let module = self.instances[at.instance].module;
            if let Word::Not(_)
            | Word::Mux { .. }
            | Word::Binary {
                op: Binary::And | Binary::Or | Binary::Xor,
                ..
            } = module[*value].op
            {
                self.looped.push((module.id, *value));
            }
            if (*at, *value) == (first, last) {
                break;
            }
        }
    }

    /// `bits` of a value that is not made yet, all of them but of those that
    /// [`value`](Self::value) asks for by their bits.
    fn op(&mut self, at: At, value: ValueId, bits: Range<u64>) -> Id {
        let module = self.instances[at.instance].module;
        let of = &module[value];
        match &of.op {
            Word::Constant(_) | Word::Undef | Word::Extract { .. } => {
                unreachable!("made where they are met")
            }
            Word::Read { signal, low } => {
                self.signal(at, *signal, low + bits.start..low + bits.end)
            }
            Word::Concat(parts) => {
                let mut taken = Vec::new();
                let mut low = 0;
                for &part in parts.iter().rev() {
                    let end = low + module[part].width;
                    let (from, to) = (bits.start.max(low), bits.end.min(end));
                    if from < to {
                        taken.push(self.value(at, part, from - low..to - low));
                    }
                    low = end;
                }
                self.here.graph.concat(taken)
            }
            Word::Not(of) => {
                let of = self.value(at, *of, bits);
                self.here.graph.not(of)
            }
            Word::Parity(of) => {
                let of = self.whole(at, *of);
                self.here.graph.parity(of)
            }
            Word::Binary {
                op: op @ (Binary::And | Binary::Or | Binary::Xor),
                lhs,
                rhs,
            } => {
                let lhs = self.value(at, *lhs, bits.clone());
                // What a tied-off operand rules out may be a loop.
                let decided = match op {
                    Binary::And => self.here.graph.is(lhs, Bit::Zero),
                    Binary::Or => self.here.graph.is(lhs, Bit::One),
                    _ => false,
                };
                if decided {
                    return lhs;
                }
                let rhs = self.value(at, *rhs, bits);
                self.here.graph.binary(*op, lhs, rhs)
            }
            Word::Binary { op, lhs, rhs } => {
                let (lhs, rhs) = (self.whole(at, *lhs), self.whole(at, *rhs));
                self.here.graph.binary(*op, lhs, rhs)
            }
            // The first arm that holds counts, `unique` or not.
            Word::Mux { arms, other, .. } => {
                // What a tied-off condition rules out may be a loop.
                let mut taken = Vec::new();
                let mut last = *other;
                for arm in arms {
                    let select = self.whole(at, arm.select);
                    if self.here.graph.is(select, Bit::One) {
                        last = arm.then;
                        break;
                    }
                    if !self.here.graph.is(select, Bit::Zero) {
                        taken.push((select, self.value(at, arm.then, bits.clone())));
                    }
                }
                let last = self.value(at, last, bits);
                (taken.into_iter().rev()).fold(last, |other, (select, then)| {
                    self.here.graph.mux(select, then, other)
                })
            }
            Word::Pick {
                of: from,
                at: row,
                row: rows,
            } => {
                let (from, row) = (self.whole(at, *from), self.whole(at, *row));
                self.here
                    .graph
                    .pick(from, row, *rows as u32, of.width as u32)
            }
            Word::Put {
                of,
                at: row,
                row: rows,
                low,
                with,
            } => {
                let (of, row) = (self.whole(at, *of), self.whole(at, *row));
                let with = self.whole(at, *with);
                self.here
                    .graph
                    .put(of, row, *rows as u32, *low as u32, with)
            }
        }
    }
}

impl Making {
    fn new(root: usize) -> Making {
        let changing = State {
            width: 1,
            kind: Kind::Changing,
        };
        Making {
            states: vec![Some(changing)],
            root,
            ..Making::default()
        }
    }

    fn made(self) -> Unit {
        let states = self.states.into_iter();
        let outputs = self.outputs.into_iter();
        Unit {
            graph: self.graph,
            states: states.map(|it| it.expect("each is made")).collect(),
            outputs: outputs.map(|it| it.expect("each is made")).collect(),
            children: self.children,
            gives: self.gives,
        }
    }
}

/// Whether a register of a unit is reset by more than an input of the top: a
/// reset that another register drives then takes hold as all is computed.
fn resets_across(units: &[Unit]) -> bool {
    fn is_plain(units: &[Unit], unit: usize, input: StateId) -> bool {
        let gives = units.iter().enumerate().flat_map(|(parent, of)| {
            let of_it = of
                .gives
                .iter()
                .filter_map(move |&id| match of.graph[id].op {
                    Op::Give {
                        child,
                        input: to,
                        of: value,
                    } if of.children[child as usize] == unit && to == input => Some(value),
                    _ => None,
                });
            of_it.map(move |value| (parent, value))
        });
        unit == 0
            || (gives.into_iter()).all(|(parent, value)| match units[parent].graph[value].op {
                Op::State(state)
                    if matches!(units[parent].states[state.index()].kind, Kind::Input) =>
                {
                    is_plain(units, parent, state)
                }
                _ => false,
            })
    }
    units.iter().enumerate().skip(1).any(|(place, unit)| {
        let mut open: Vec<Id> = (unit.states.iter())
            .filter_map(|it| match it.kind {
                Kind::Register { reset, .. } => reset.map(|it| it.when),
                _ => None,
            })
            .collect();
        let mut seen = FxHashSet::default();
        while let Some(id) = open.pop() {
            match unit.graph[id].op {
                _ if !seen.insert(id) => {}
                Op::State(state) => {
                    if matches!(unit.states[state.index()].kind, Kind::Input)
                        && !is_plain(units, place, state)
                    {
                        return true;
                    }
                }
                ref op => op.operands(|of| open.push(of)),
            }
        }
        false
    })
}

impl Tap {
    /// Whether the testbench has anything to do with the module.
    pub fn is_any(&self) -> bool {
        !(self.nodes.is_empty() && self.reads.is_empty() && self.writes.is_empty())
    }
}

/// The modules that are tapped or have one that is below them. What is in a
/// unit can't be reached from outside.
fn above_tapped(modules: &[Module], taps: &[Tap]) -> FxHashSet<ModuleId> {
    let tapped = modules.iter().zip(taps).filter(|(_, tap)| tap.is_any());
    let mut above: FxHashSet<ModuleId> = tapped.map(|(module, _)| module.id).collect();
    loop {
        let before = above.len();
        for module in modules {
            if before > 0 && below(module).any(|(of, _)| above.contains(&of)) {
                above.insert(module.id);
            }
        }
        if above.len() == before {
            return above;
        }
    }
}

/// What drives each signal of `module`: of those a testbench writes it drives
/// the bits that nothing else does.
fn drivers(module: &Module, tap: Option<&Tap>) -> Vec<Drivers> {
    let mut drivers = vec![Drivers::default(); module.signals.len()];
    let mut add = |part: &astli_ir::Part, by: By| {
        let bits = match &part.bits {
            Part::Range(range) => range.clone(),
            Part::All | Part::Some => 0..width(module, part.signal),
        };
        let has = bits.end - bits.start;
        drivers[part.signal.index()].each.push(Driver { bits, by });
        has
    };
    for (place, node) in module.nodes.iter().enumerate() {
        if node.kind == NodeKind::Simulation || tap.is_some_and(|it| it.nodes.contains(&place)) {
            continue;
        }
        for part in &node.uses.writes {
            add(part, By::Node(place));
        }
    }
    for (instance, of) in module.instances.iter().enumerate() {
        for (connection, it) in of.connections.iter().enumerate() {
            let Link::Out(parts) = &it.link else { continue };
            let mut low = 0;
            for part in parts.iter().rev() {
                low += add(
                    part,
                    By::Port {
                        instance,
                        connection,
                        low,
                    },
                );
            }
        }
    }
    for of in &mut drivers {
        of.each.sort_by_key(|it| it.bits.start);
        let mut next_to = of.each.windows(2);
        of.clash = next_to.any(|it| it[0].bits.end > it[1].bits.start);
    }
    for &signal in tap.iter().flat_map(|it| &it.writes) {
        let each = &mut drivers[signal.index()].each;
        let mut left = Vec::new();
        let mut low = 0;
        let end = width(module, signal);
        for bits in each
            .iter()
            .map(|it| it.bits.clone())
            .chain(std::iter::once(end..end))
        {
            if low < bits.start {
                let by = By::Bench { signal, low };
                let bits = low..bits.start;
                left.push(Driver { bits, by });
            }
            low = low.max(bits.end);
        }
        each.extend(left);
        each.sort_by_key(|it| it.bits.start);
    }
    drivers
}

/// Why what is not lowered is refused.
fn opaque(why: Why) -> String {
    match why {
        Why::NotHardware(what) => format!("{what} is no hardware"),
        Why::Unlowered(what) => format!("astli does not lower {what}"),
        Why::Unknown | Why::Undecided => "`astli check` reports an error here".to_string(),
        Why::Unread(_) => "astli does not read a construct here".to_string(),
    }
}
