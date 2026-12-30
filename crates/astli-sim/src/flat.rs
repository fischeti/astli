//! The modules of a design made one [`Graph`], from what its outputs and its
//! registers need back to its inputs, so that what nothing reads is never
//! met.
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
use astli_sema::Bit;
use rustc_hash::{FxHashMap, FxHashSet};

use crate::graph::{Graph, Id, Op, StateId};
use crate::{Port, Refused};

/// How deep the logic of a design may be: each value and signal on the way
/// back is a call within the one before it.
const STACK: usize = 1 << 30;

#[derive(Debug)]
pub struct Design {
    pub graph: Graph,
    pub states: Vec<State>,
    pub ports: Vec<Port>,
    /// The input that a cycle raises and lowers, where registers load as
    /// their clocks change. Where all load at the rising edge of one input it
    /// is no state, and neither is any clock.
    pub clock: Option<StateId>,
    /// Whether they do.
    pub by_cycles: bool,
}

impl Design {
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
    Input,
    Register {
        /// What it holds after the next edge, its reset aside.
        next: Id,
        /// It loads where this rises, or if there is none in each step, as
        /// what a latch holds while it is closed does.
        clock: Option<Id>,
        reset: Option<Held>,
    },
    /// Where logic feeds itself, what it feeds itself with. It has settled
    /// once `next` is what it holds.
    Loop {
        next: Id,
    },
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
    children: Vec<Vec<usize>>,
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
}

/// What is made of a value: `None` while it is being made.
type Made = FxHashMap<(At, ValueId, Range<u64>), Option<Id>>;

struct Flat<'m> {
    modules: &'m [Module],
    /// The values asked for by some of their bits, though they compute.
    by_bits: &'m FxHashSet<(ModuleId, ValueId)>,
    /// Those that would have to be for what feeds itself not to.
    looped: &'m mut Vec<(ModuleId, ValueId)>,
    /// The values that are being made, each for the one before it.
    within: Vec<(At, ValueId)>,
    /// The input at whose rising edge all registers load, if that is so.
    clock: Option<SignalId>,
    /// Whether it is not.
    is_unfit: bool,
    /// What drives each signal of a module, once an instance of it is met.
    drivers: Vec<Option<Vec<Drivers>>>,
    instances: Vec<Instance<'m>>,
    graph: Graph,
    states: Vec<Option<State>>,
    made: Made,
    /// The register that each node of an instance is.
    registers: FxHashMap<(usize, usize), StateId>,
    /// Those whose next value is not made yet.
    open: Vec<(StateId, usize, usize)>,
    loops: FxHashMap<(At, ValueId, Range<u64>), StateId>,
    inputs: FxHashMap<SignalId, StateId>,
    /// The state that is [`Kind::Changing`].
    changing: StateId,
    /// Whether each clock asked about depends on that.
    unsteady: FxHashMap<Id, bool>,
    refused: Vec<Refused>,
}

/// The design below `top`, whose input `clock` is not one of its ports.
pub fn flatten(
    modules: &[Module],
    top: ModuleId,
    clock: Option<&str>,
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
            loop {
                let mut looped = Vec::new();
                let only = clock.filter(|_| by_cycles);
                let flat = Flat::new(modules, top, only, &by_bits, &mut looped);
                let Some(design) = flat.run(clock) else {
                    by_cycles = false;
                    continue;
                };
                let before = by_bits.len();
                by_bits.extend(looped);
                if by_bits.len() == before {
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
    fn new(
        modules: &'m [Module],
        top: ModuleId,
        clock: Option<SignalId>,
        by_bits: &'m FxHashSet<(ModuleId, ValueId)>,
        looped: &'m mut Vec<(ModuleId, ValueId)>,
    ) -> Flat<'m> {
        let mut flat = Flat {
            modules,
            by_bits,
            looped,
            within: Vec::new(),
            clock,
            is_unfit: false,
            drivers: vec![None; modules.len()],
            instances: Vec::new(),
            graph: Graph::default(),
            states: vec![Some(State {
                width: 1,
                kind: Kind::Changing,
            })],
            changing: StateId(0),
            unsteady: FxHashMap::default(),
            made: Made::default(),
            registers: FxHashMap::default(),
            open: Vec::new(),
            loops: FxHashMap::default(),
            inputs: FxHashMap::default(),
            refused: Vec::new(),
        };
        flat.build(top, None);
        flat
    }

    /// Adds an instance of `module` and those below it.
    fn build(&mut self, module: ModuleId, parent: Option<(usize, usize, u64)>) -> usize {
        let at = self.instances.len();
        let module = &self.modules[module.index()];
        self.instances.push(Instance {
            module,
            parent,
            children: Vec::new(),
        });
        if self.drivers[module.id.index()].is_none() {
            self.drivers[module.id.index()] = Some(drivers(module));
            self.judge(module, at);
        }
        for (place, instance) in module.instances.iter().enumerate() {
            let count = (instance.dims.iter().flatten())
                .map(|(left, right)| left.abs_diff(*right) + 1)
                .product();
            let mut children = Vec::new();
            if let Of::Module(of) = instance.of {
                children
                    .extend((0..count).map(|element| self.build(of, Some((at, place, element)))));
            }
            self.instances[at].children.push(children);
        }
        at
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
        for node in &module.nodes {
            // Whatever else is not lowered matters where something reads it.
            if let NodeKind::Opaque(it) = node.kind
                && node.uses.beyond
            {
                self.refuse(at, Some(it.source), opaque(it.why));
            }
        }
        for instance in &module.instances {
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
        while let Some((state, instance, node)) = self.open.pop() {
            if self.is_unfit {
                return None;
            }
            let kind = self.register(state, instance, node);
            let width = match kind {
                Kind::Register { next, .. } => self.graph.width(next),
                _ => unreachable!("a register is one"),
            };
            self.states[state.index()] = Some(State { width, kind });
        }
        if self.is_unfit {
            return None;
        }
        if !self.refused.is_empty() {
            return Some(Err(self.refused));
        }
        let states = self.states.into_iter();
        Some(Ok(Design {
            graph: self.graph,
            states: states.map(|it| it.expect("each is made")).collect(),
            ports,
            clock: pulsed.and_then(|it| self.inputs.get(&it).copied()),
            by_cycles: self.clock.is_some(),
        }))
    }

    fn add_state(&mut self, state: Option<State>) -> StateId {
        self.states.push(state);
        StateId(self.states.len() as u32 - 1)
    }

    /// What the register at `node` of `instance` does at an edge.
    fn register(&mut self, state: StateId, instance: usize, node: usize) -> Kind {
        let module = self.instances[instance].module;
        let node = &module.nodes[node];
        let at = |phase| At { phase, instance };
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
                };
            }
            _ => unreachable!("only a register or a latch is open"),
        };
        let [before, after] = [Phase::Low, Phase::High].map(|phase| {
            let clock = self.whole(at(phase), clock);
            match edge {
                Edge::Pos => clock,
                Edge::Neg => self.graph.not(clock),
            }
        });
        // A constant has no edge.
        let is_clocked = self.graph.known(before).is_none() || before != after;
        let is_looked_at = is_clocked && self.clock.is_none();
        let mut loads = after;
        if is_looked_at {
            loads = self.graph.filled(Bit::One, 1);
        } else if !self.graph.is(before, Bit::Zero) {
            self.is_unfit |= is_clocked;
            loads = self.graph.filled(Bit::Zero, 1);
        }
        // It is gated by what may change while the clock is high.
        self.is_unfit |= self.is_unsteady(loads);
        if let Some(enable) = enable {
            let enable = self.whole(at(Phase::Low), enable);
            loads = self.graph.binary(astli_ir::Binary::And, loads, enable);
        }
        let data = self.whole(at(Phase::Low), data);
        let held = self.graph.state(state, self.graph.width(data));
        let next = self.graph.mux(loads, data, held);
        let reset = reset.map(|it| {
            let signal = self.whole(at(Phase::Low), it.signal);
            let held = Held {
                when: match it.edge {
                    Edge::Pos => signal,
                    Edge::Neg => self.graph.not(signal),
                },
                value: self.whole(at(Phase::Low), it.value),
            };
            if self.depends(held.value, |_| true) {
                let why = "an asynchronous reset to a value that is no constant";
                self.refuse(instance, Some(node.source), why);
            }
            held
        });
        Kind::Register {
            next,
            clock: is_looked_at.then_some(before),
            reset,
        }
    }

    /// `bits` of a signal.
    fn signal(&mut self, at: At, signal: SignalId, bits: Range<u64>) -> Id {
        let Instance { module, parent, .. } = self.instances[at.instance];
        // The ports are the first signals.
        let port = module.ports.get(signal.index());
        if port.is_some_and(|it| it.direction == Direction::Input) {
            return match parent {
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
            return self.graph.undef((bits.end - bits.start) as u32);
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
                parts.push(self.graph.undef((driver.bits.start - low) as u32));
            }
            let from = low.max(driver.bits.start);
            low = bits.end.min(driver.bits.end);
            let start = driver.bits.start;
            parts.push(self.driven(at, driver.by, from - start..low - start));
        }
        if low < bits.end {
            parts.push(self.graph.undef((bits.end - low) as u32));
        }
        self.graph.concat(parts)
    }

    fn top_input(&mut self, at: At, signal: SignalId, bits: Range<u64>) -> Id {
        if Some(signal) == self.clock {
            let high = at.phase == Phase::High;
            return self.graph.filled(high.into(), 1);
        }
        let width = width(self.instances[0].module, signal) as u32;
        let state = match self.inputs.get(&signal) {
            Some(&state) => state,
            None => {
                let kind = Kind::Input;
                let state = self.add_state(Some(State { width, kind }));
                self.inputs.insert(signal, state);
                state
            }
        };
        let whole = self.graph.state(state, width);
        self.cut(whole, bits)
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
        let name = &module[signal].name;
        let connections = &self.instances[parent].module.instances[place].connections;
        match connections.iter().find(|it| it.port == *name) {
            Some(connection) => {
                let Link::In(value) = connection.link else {
                    unreachable!("an input is given a value");
                };
                let low = element * width(module, signal);
                let at = At {
                    instance: parent,
                    ..at
                };
                self.value(at, value, low + bits.start..low + bits.end)
            }
            None => self.graph.undef((bits.end - bits.start) as u32),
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
                    return self.graph.undef((bits.end - bits.start) as u32);
                }
                NodeKind::Simulation => unreachable!("it drives nothing"),
            },
        };
        if at.phase == Phase::High {
            return self
                .graph
                .state(self.changing, (bits.end - bits.start) as u32);
        }
        let state = self.register_at(at.instance, node);
        let whole = self.graph.state(state, module[value].width as u32);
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
        let held = self.graph.state(state, width);
        let held = self.cut(held, bits.clone());
        let open = self.whole(at, enable);
        let data = self.value(at, data, bits);
        self.graph.mux(open, data, held)
    }

    /// `bits` of a latch of a design that runs by cycles, which is one that is
    /// open while the clock is low, so that it holds nothing then. While the
    /// clock is high it passes on what was there before the edge, if it closes.
    fn latch(&mut self, at: At, enable: ValueId, data: ValueId, bits: Range<u64>) -> Id {
        let phase = |phase| At { phase, ..at };
        let open = self.whole(phase(Phase::Low), enable);
        self.is_unfit |= !self.graph.is(open, Bit::One);
        let width = (bits.end - bits.start) as u32;
        let before = self.value(phase(Phase::Low), data, bits);
        if at.phase == Phase::Low {
            return before;
        }
        let open = self.whole(at, enable);
        let changing = self.graph.state(self.changing, width);
        self.graph.mux(open, changing, before)
    }

    /// Whether `clock` depends on what may change while the clock is high.
    fn is_unsteady(&mut self, clock: Id) -> bool {
        if let Some(&known) = self.unsteady.get(&clock) {
            return known;
        }
        let found = self.depends(clock, |state| state == self.changing);
        self.unsteady.insert(clock, found);
        found
    }

    /// Whether `value` is made of a state that `is` one asked about.
    fn depends(&self, value: Id, is: impl Fn(StateId) -> bool) -> bool {
        let mut seen = FxHashSet::default();
        let mut open = vec![value];
        while let Some(id) = open.pop() {
            match self.graph[id].op {
                Op::State(state) if is(state) => return true,
                _ if seen.insert(id) => self.graph[id].op.operands(|it| open.push(it)),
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
        let module = self.instances[children[0]].module;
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
            let at = At {
                instance: children[element as usize],
                ..at
            };
            parts.push(self.signal(at, signal, from..to));
            low += to - from;
        }
        self.graph.concat(parts)
    }

    fn whole(&mut self, at: At, value: ValueId) -> Id {
        let width = self.instances[at.instance].module[value].width;
        self.value(at, value, 0..width)
    }

    fn cut(&mut self, of: Id, bits: Range<u64>) -> Id {
        let width = (bits.end - bits.start) as u32;
        self.graph.extract(of, bits.start as u32, width)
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
                return self.graph.constant(bits);
            }
            Word::Undef => return self.graph.undef((bits.end - bits.start) as u32),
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
                return self.graph.state(state, width);
            }
            None => {}
        }
        self.made.insert(key.clone(), None);
        self.within.push((at, value));
        let made = self.op(at, value, bits);
        self.within.pop();
        if let Some(state) = self.loops.get(&key) {
            self.states[state.index()] = Some(State {
                width: self.graph.width(made),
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
                self.graph.concat(taken)
            }
            Word::Not(of) => {
                let of = self.value(at, *of, bits);
                self.graph.not(of)
            }
            Word::Parity(of) => {
                let of = self.whole(at, *of);
                self.graph.parity(of)
            }
            Word::Binary {
                op: op @ (Binary::And | Binary::Or | Binary::Xor),
                lhs,
                rhs,
            } => {
                let lhs = self.value(at, *lhs, bits.clone());
                // What a tied-off operand rules out may be a loop.
                let decided = match op {
                    Binary::And => self.graph.is(lhs, Bit::Zero),
                    Binary::Or => self.graph.is(lhs, Bit::One),
                    _ => false,
                };
                if decided {
                    return lhs;
                }
                let rhs = self.value(at, *rhs, bits);
                self.graph.binary(*op, lhs, rhs)
            }
            Word::Binary { op, lhs, rhs } => {
                let (lhs, rhs) = (self.whole(at, *lhs), self.whole(at, *rhs));
                self.graph.binary(*op, lhs, rhs)
            }
            // The first arm that holds counts, `unique` or not.
            Word::Mux { arms, other, .. } => {
                // What a tied-off condition rules out may be a loop.
                let mut taken = Vec::new();
                let mut last = *other;
                for arm in arms {
                    let select = self.whole(at, arm.select);
                    if self.graph.is(select, Bit::One) {
                        last = arm.then;
                        break;
                    }
                    if !self.graph.is(select, Bit::Zero) {
                        taken.push((select, self.value(at, arm.then, bits.clone())));
                    }
                }
                let last = self.value(at, last, bits);
                (taken.into_iter().rev()).fold(last, |other, (select, then)| {
                    self.graph.mux(select, then, other)
                })
            }
            Word::Pick {
                of: from,
                at: row,
                row: rows,
            } => {
                let (from, row) = (self.whole(at, *from), self.whole(at, *row));
                self.graph.pick(from, row, *rows as u32, of.width as u32)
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
                self.graph.put(of, row, *rows as u32, *low as u32, with)
            }
        }
    }
}

/// What drives each signal of `module`.
fn drivers(module: &Module) -> Vec<Drivers> {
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
        if node.kind == NodeKind::Simulation {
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
