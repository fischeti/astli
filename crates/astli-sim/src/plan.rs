//! In which order a design is computed, in which parts, and where everything
//! is in the memory its code works on: what each state holds, each constant
//! and result of more than 64 bits, and each result that another part reads.

use std::collections::BTreeMap;

use rustc_hash::{FxHashMap, FxHashSet};

use crate::activity::Activity;
use crate::cut::{self, CHUNK, Part};
use crate::flat::{Design, Held, Kind};
use crate::graph::{Id, Op, StateId};
use crate::wide::words;

/// Flags to set: the bits of a word, by where it is.
pub type Flags = Vec<(i32, u64)>;

/// Registers that load where one clock rises, or in each step.
pub struct Group {
    pub clock: Option<Id>,
    pub registers: Vec<StateId>,
}

/// Those of one word as one.
fn join(flags: &mut Flags) {
    flags.sort_unstable();
    flags.dedup_by(|next, first| {
        let is_same = next.0 == first.0;
        if is_same {
            first.1 |= next.1;
        }
        is_same
    });
}

/// Whether each number of `width` bits is that of one of `rows`.
pub fn always_a_row(width: u32, rows: u32) -> bool {
    width < 32 && 1 << width <= u64::from(rows)
}

/// What is computed in which order, and where everything is, each in bytes
/// from the start of the memory.
pub struct Plan<'d> {
    pub design: &'d Design,
    /// The parts that each function runs, each its values in order. They are
    /// what an output or a state needs, but for constants; of the states only
    /// those an edge reads, which are copied.
    pub functions: Vec<Vec<Part>>,
    /// The clocks that are looked at.
    pub clocks: Vec<Id>,
    /// Where each clock's value is, as it was when last looked at, and beside
    /// it whether it rose then.
    pub looked: FxHashMap<Id, i32>,
    /// The registers of at most 64 bits that no flag has to be set for: to
    /// load one is as fast as to ask whether it has to.
    pub loaded: Vec<Group>,
    /// The others, which load if their flag is set.
    pub registers: Vec<Group>,
    /// Those flags.
    due: FxHashMap<StateId, (i32, u64)>,
    /// The loops that something is made of, each with what it feeds itself
    /// with.
    pub loops: Vec<(StateId, Id)>,
    /// How many words of flags there are: one for each function, for its
    /// parts, and then one for each 64 registers.
    pub flags: usize,
    /// What a value sets where it changes.
    pub wakes: FxHashMap<Id, Flags>,
    /// What a state does.
    pub readers: Vec<Flags>,
    /// Whether a state is computed with at all. A clock may only be looked at.
    pub is_read: Vec<bool>,
    pub states: Vec<i32>,
    /// The words of each value of more than 64 bits that has its own.
    pub wide: FxHashMap<Id, i32>,
    /// What stands for each value that is not defined, or for what is not
    /// defined of one: a row past the end.
    pub undefined: FxHashMap<Id, i32>,
    /// Where each value is that other parts read, or an edge, or who reads an
    /// output. A state is there for the edges alone: it is the copy of what it
    /// held before this one.
    pub kept: FxHashMap<Id, i32>,
    pub size: i32,
}

impl<'d> Plan<'d> {
    /// Cut by what `activity` has recorded, if there is one; `keep_all` keeps
    /// every value, for one to be recorded.
    pub fn new(design: &'d Design, activity: Option<&Activity>, keep_all: bool) -> Plan<'d> {
        let graph = &design.graph;
        let mut plan = Plan {
            design,
            functions: Vec::new(),
            clocks: Vec::new(),
            looked: FxHashMap::default(),
            due: FxHashMap::default(),
            loaded: Vec::new(),
            registers: Vec::new(),
            loops: Vec::new(),
            flags: 0,
            wakes: FxHashMap::default(),
            readers: vec![Flags::new(); design.states.len()],
            is_read: vec![false; design.states.len()],
            states: Vec::new(),
            wide: FxHashMap::default(),
            undefined: FxHashMap::default(),
            kept: FxHashMap::default(),
            size: 0,
        };
        let mut roots: Vec<Id> = design.ports.iter().map(|it| it.value).collect();
        // What an edge reads, and the register it reads it for.
        let mut read_by_edge: Vec<(Id, Option<StateId>)> = Vec::new();
        for (place, state) in design.states.iter().enumerate() {
            match state.kind {
                Kind::Register { next, clock, reset } => {
                    let id = StateId(place as u32);
                    let read = plan.read_by_edge(id, next).into_iter();
                    read_by_edge.extend(read.map(|it| (it, Some(id))));
                    read_by_edge.extend(reset.map(|it| (it.when, None)));
                    roots.extend(reset.map(|it| it.value));
                    roots.extend(clock);
                    plan.clocks.extend(clock);
                }
                Kind::Input | Kind::Changing | Kind::Loop { .. } => {}
            }
        }
        plan.clocks.sort_unstable();
        plan.clocks.dedup();
        roots.extend(read_by_edge.iter().map(|it| it.0));
        let order = plan.order(&roots, &read_by_edge);
        roots.extend(plan.loops.iter().map(|it| it.1));
        plan.functions = cut::functions(graph, &order, activity);

        // What each part reads that it does not make.
        let mut kept: FxHashSet<Id> = roots.iter().copied().collect();
        for (function, parts) in plan.functions.iter().enumerate() {
            for (part, Part { values, always }) in parts.iter().enumerate() {
                let made: FxHashSet<Id> = values.iter().copied().collect();
                let flag = (!always).then_some((function as i32 * 8, 1 << part));
                let mut read = |of: Id| match graph[of].op {
                    Op::State(state) => {
                        plan.readers[state.index()].extend(flag);
                        plan.is_read[state.index()] = true;
                    }
                    Op::Constant(_) | Op::Undef(_) => {}
                    _ if made.contains(&of) => {}
                    _ => {
                        plan.wakes.entry(of).or_default().extend(flag);
                        kept.insert(of);
                    }
                };
                for &id in values {
                    match graph[id].op {
                        Op::State(_) => read(id),
                        ref op => op.operands(&mut read),
                    }
                }
            }
        }
        // So do the functions that have no parts.
        let resets = plan.resets().into_iter();
        let mut read: Vec<Id> = resets
            .flat_map(|(when, of)| [when].into_iter().chain(of.into_iter().map(|it| it.1)))
            .collect();
        read.extend(plan.loops.iter().map(|it| it.1));
        for id in plan.cone(read.iter().copied()) {
            graph[id].op.operands(|of| read.push(of));
        }
        for id in read {
            if let Op::State(state) = graph[id].op {
                plan.is_read[state.index()] = true;
            }
        }
        let is_loaded = |it: &StateId| {
            design.states[it.index()].width <= 64 && plan.readers[it.index()].is_empty()
        };
        let (loaded, registers): (Vec<_>, Vec<_>) = design.registers().partition(is_loaded);
        plan.loaded = plan.groups(&loaded);
        plan.registers = plan.groups(&registers);
        plan.flags = plan.functions.len();
        for group in &plan.registers {
            for registers in group.registers.chunks(64) {
                let flags = (0..64).map(|it| (plan.flags as i32 * 8, 1 << it));
                plan.due.extend(registers.iter().copied().zip(flags));
                plan.flags += 1;
            }
        }
        for (id, register) in read_by_edge {
            if let Some(flag) = register.and_then(|it| plan.due(it)) {
                plan.wakes.entry(id).or_default().push(flag);
            }
        }

        for flags in plan.wakes.values_mut().chain(&mut plan.readers) {
            join(flags);
        }

        plan.size = plan.flags as i32 * 8;
        for state in &design.states {
            let at = plan.take(state.width);
            plan.states.push(at);
        }
        for at in 0..plan.clocks.len() {
            let place = plan.take(64);
            plan.take(64);
            plan.looked.insert(plan.clocks[at], place);
        }
        roots.iter().for_each(|&id| plan.lay_constant(id));

        for &id in &order {
            graph[id].op.operands(|of| plan.lay_constant(of));
            let width = graph.width(id);
            if plan.may_be_undefined(id) {
                plan.lay_undefined(id);
            }
            if kept.contains(&id) || keep_all {
                let at = plan.take(width);
                plan.kept.insert(id, at);
            }
            if width > 64 && !matches!(graph[id].op, Op::State(_) | Op::Mux { .. }) {
                let at = plan.take(width);
                plan.wide.insert(id, at);
            }
        }
        for port in &design.ports {
            // Read from the memory, where no other narrow constant is.
            if graph.known(port.value).is_some() && port.width <= 64 {
                let at = plan.take(64);
                plan.wide.insert(port.value, at);
            }
        }
        plan
    }

    /// The flag of a register that has one.
    pub fn due(&self, register: StateId) -> Option<(i32, u64)> {
        self.due.get(&register).copied()
    }

    /// `registers` by their clocks, in groups that a function can load.
    fn groups(&self, registers: &[StateId]) -> Vec<Group> {
        let mut by_clock: BTreeMap<Option<Id>, Vec<StateId>> = BTreeMap::new();
        for &register in registers {
            if let Kind::Register { clock, .. } = self.design.states[register.index()].kind {
                by_clock.entry(clock).or_default().push(register);
            }
        }
        let mut groups = Vec::new();
        for (clock, registers) in by_clock {
            groups.extend(registers.chunks(CHUNK).map(|registers| Group {
                clock,
                registers: registers.to_vec(),
            }));
        }
        groups
    }

    /// Everything to compute, each after its operands and near what reads it
    /// first, and then the states that an edge reads.
    fn order(&mut self, roots: &[Id], read_by_edge: &[(Id, Option<StateId>)]) -> Vec<Id> {
        let graph = &self.design.graph;
        let (mut order, mut seen) = (Vec::new(), FxHashSet::default());
        let mut open: Vec<(Id, bool)> = roots.iter().rev().map(|&id| (id, false)).collect();
        // What a loop feeds itself with may be made of what reads the loop.
        let mut fed = Vec::new();
        while let Some((id, is_ready)) = open.pop().or_else(|| fed.pop()) {
            let op = &graph[id].op;
            if is_ready {
                order.push(id);
            } else if let Op::State(state) = *op {
                let looped = match self.design.states[state.index()].kind {
                    Kind::Loop { next } => Some((state, next)),
                    _ => None,
                };
                if let Some(it) = looped.filter(|it| !self.loops.contains(it)) {
                    self.loops.push(it);
                    fed.push((it.1, false));
                }
            } else if !matches!(op, Op::Constant(_) | Op::Undef(_)) && seen.insert(id) {
                open.push((id, true));
                op.operands(|of| open.push((of, false)));
            }
        }
        for &(id, _) in read_by_edge {
            if matches!(graph[id].op, Op::State(_)) && seen.insert(id) {
                order.push(id);
            }
        }
        order
    }

    /// Room for `width` bits, and past those of a value of more than 64 two
    /// words that stay 0: what is read of a row it does not have.
    fn take(&mut self, width: u32) -> i32 {
        let at = self.size;
        let words = words(width) + if width > 64 { 2 } else { 0 };
        self.size = i32::try_from(words * 8)
            .ok()
            .and_then(|size| at.checked_add(size))
            .expect("a design whose values fit in 2 GiB");
        at
    }

    /// Room for a constant of more than 64 bits, or for what is not defined.
    fn lay_constant(&mut self, id: Id) {
        let value = &self.design.graph[id];
        match value.op {
            Op::Constant(_) if value.width > 64 && !self.wide.contains_key(&id) => {
                let at = self.take(value.width);
                self.wide.insert(id, at);
            }
            Op::Undef(_) => self.lay_undefined(id),
            _ => {}
        }
    }

    fn lay_undefined(&mut self, id: Id) {
        if !self.undefined.contains_key(&id) {
            let at = self.take(self.design.graph.width(id));
            self.undefined.insert(id, at);
        }
    }

    /// Whether an operation is not defined for all of its operands.
    fn may_be_undefined(&self, id: Id) -> bool {
        let graph = &self.design.graph;
        match graph[id].op {
            Op::Pick { of, at, row } => !always_a_row(graph.width(at), graph.width(of) / row),
            _ => false,
        }
    }

    /// Where what is drawn from a seed is, and its width.
    pub fn drawn(&self) -> impl Iterator<Item = (usize, u32)> {
        let mut undefined: Vec<_> = self.undefined.iter().collect();
        undefined.sort_unstable();
        let undefined = (undefined.into_iter()).map(|(&id, &at)| (at, self.design.graph.width(id)));
        (self.design.registers())
            .map(|it| {
                (
                    self.states[it.index()],
                    self.design.states[it.index()].width,
                )
            })
            .chain(undefined)
            .map(|(at, width)| (at as usize / 8, width))
    }

    /// Where a value is that holds what it did when nothing it reads changes.
    pub fn held(&self, id: Id) -> Option<i32> {
        match self.design.graph[id].op {
            Op::State(state) => Some(self.states[state.index()]),
            _ => self.kept.get(&id).copied(),
        }
    }

    /// Where the value of a port is, in bytes.
    pub fn place(&self, id: Id) -> i32 {
        match self.design.graph[id].op {
            Op::State(state) => self.states[state.index()],
            Op::Undef(_) => self.undefined[&id],
            Op::Constant(_) => self.wide[&id],
            _ => self.kept[&id],
        }
    }

    /// The values an edge reads to give a register `next`, itself aside. One
    /// of more than 64 bits is not copied to change some of them: each choice
    /// and each write that `next` is made of is done on the register itself.
    fn read_by_edge(&self, register: StateId, next: Id) -> Vec<Id> {
        let graph = &self.design.graph;
        let changes = match graph.width(next) {
            ..=64 => vec![next],
            _ => self.changes(next),
        };
        let mut read = Vec::new();
        for id in changes {
            match graph[id].op {
                Op::State(state) if state == register => {}
                Op::Mux { select, .. } if graph.width(id) > 64 => read.push(select),
                Op::Put { at, with, .. } if graph.width(id) > 64 => read.extend([at, with]),
                _ => read.push(id),
            }
        }
        read
    }

    /// The choices and writes that `next` is made of, and the values they
    /// begin with, in order.
    fn changes(&self, next: Id) -> Vec<Id> {
        let mut seen = FxHashSet::default();
        let mut open = vec![next];
        while let Some(id) = open.pop() {
            if seen.insert(id) {
                match self.design.graph[id].op {
                    Op::Mux { then, other, .. } => open.extend([then, other]),
                    Op::Put { of, .. } => open.push(of),
                    _ => {}
                }
            }
        }
        let mut changes: Vec<Id> = seen.into_iter().collect();
        changes.sort_unstable();
        changes
    }

    /// What each of the [`changes`](Plan::changes) of `next` is done after:
    /// for a write what it writes to, and for a choice the last that both
    /// sides are made of, if there is one.
    pub fn done_after(&self, next: Id) -> FxHashMap<Id, Option<Id>> {
        let mut after: FxHashMap<Id, Option<Id>> = FxHashMap::default();
        for id in self.changes(next) {
            let before = match self.design.graph[id].op {
                Op::Put { of, .. } => Some(of),
                Op::Mux { then, other, .. } => {
                    let (mut a, mut b) = (Some(then), Some(other));
                    while a != b {
                        // Each is made after what it is done after.
                        match a > b {
                            true => a = after[&a.expect("more than another")],
                            false => b = after[&b.expect("more than another")],
                        }
                    }
                    a
                }
                _ => None,
            };
            after.insert(id, before);
        }
        after
    }

    /// What `of` are computed from, themselves included, in order.
    pub fn cone(&self, of: impl Iterator<Item = Id>) -> Vec<Id> {
        let graph = &self.design.graph;
        let mut open: Vec<Id> = of.collect();
        let mut seen = FxHashSet::default();
        while let Some(id) = open.pop() {
            let op = &graph[id].op;
            if !matches!(op, Op::Constant(_) | Op::Undef(_) | Op::State(_)) && seen.insert(id) {
                op.operands(|operand| open.push(operand));
            }
        }
        let mut cone: Vec<Id> = seen.into_iter().collect();
        cone.sort_unstable();
        cone
    }

    /// The registers of each reset, with the value each is given.
    pub fn resets(&self) -> Vec<(Id, Vec<(StateId, Id)>)> {
        let mut resets: Vec<(Id, Vec<_>)> = Vec::new();
        let mut places = FxHashMap::default();
        for state in self.design.registers() {
            if let Kind::Register { reset, .. } = self.design.states[state.index()].kind
                && let Some(Held { when, value }) = reset
            {
                let place = *places.entry(when).or_insert(resets.len());
                if place == resets.len() {
                    resets.push((when, Vec::new()));
                }
                resets[place].1.push((state, value));
            }
        }
        resets
    }

    /// The memory before anything is computed: the constants are there.
    pub fn memory(&self) -> Vec<u64> {
        let mut memory = vec![0; self.size as usize / 8];
        for (&id, &at) in &self.wide {
            if let Some(known) = self.design.graph.known(id) {
                let at = at as usize / 8;
                let known = known.words().expect("a constant is known");
                memory[at..][..known.len()].copy_from_slice(known);
            }
        }
        memory
    }
}
