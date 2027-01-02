//! In which order a design is computed, in which parts, and where everything
//! is in the memory its code works on: what each state holds, each constant
//! and result of more than 64 bits, and each result that another part reads.

use std::collections::BTreeMap;

use rustc_hash::{FxHashMap, FxHashSet};

use crate::activity::Activity;
use crate::code::Task;
use crate::cut::{self, CHUNK, Part};
use crate::flat::{Held, Kind, Unit};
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

/// What is done, one after another, to compute a unit.
#[derive(Debug, Clone, Copy)]
pub enum Step {
    /// One of the functions.
    Compute(usize),
    /// Some of what a child computes.
    Child { child: usize, class: usize },
    /// Sets the flags of what reads the outputs of a child that have changed.
    Take(usize),
}

/// Some of the steps of a unit, which are done together: what needs the same
/// inputs, as an input may be made of an output that needs others.
#[derive(Debug, Default)]
pub struct Class {
    pub steps: Vec<Step>,
    needs: Vec<StateId>,
    /// The classes that it reads something of.
    after: Vec<usize>,
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum Item {
    Value(Id),
    Child { child: usize, class: usize },
}

impl Item {
    fn child(self) -> Option<usize> {
        match self {
            Item::Value(_) => None,
            Item::Child { child, .. } => Some(child),
        }
    }
}

/// How a unit is computed, in which order, and where everything is, each in
/// bytes from the start of the memory that an instance of it has.
pub struct Plan<'d> {
    pub unit: &'d Unit,
    /// The last has all that is in no other.
    pub classes: Vec<Class>,
    /// That of each output.
    class_of: Vec<usize>,
    /// Where the memory of each child begins.
    pub children: Vec<i32>,
    /// Where the flags of the outputs that have changed are: here, and of each
    /// child in its memory.
    own_told: i32,
    pub told: Vec<i32>,
    /// Where each [`Op::Give`] puts a value, and what that sets.
    pub gives: FxHashMap<Id, (i32, Flags)>,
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
    /// The plan of a unit, given those of its children: cut by what
    /// `activity` has recorded, if there is one; `keep_all` keeps every value,
    /// for one to be recorded. `read` are the values that others read, and
    /// `is_top` says that they are not other units.
    pub fn new(
        unit: &'d Unit,
        children: &[&Plan],
        activity: Option<&Activity>,
        may_always: bool,
        keep_all: bool,
        read: &[Id],
        is_top: bool,
    ) -> Plan<'d> {
        let graph = &unit.graph;
        let mut plan = Plan {
            unit,
            classes: Vec::new(),
            class_of: Vec::new(),
            children: Vec::new(),
            own_told: 0,
            told: children.iter().map(|it| it.own_told).collect(),
            gives: FxHashMap::default(),
            functions: Vec::new(),
            clocks: Vec::new(),
            looked: FxHashMap::default(),
            due: FxHashMap::default(),
            loaded: Vec::new(),
            registers: Vec::new(),
            loops: Vec::new(),
            flags: 0,
            wakes: FxHashMap::default(),
            readers: vec![Flags::new(); unit.states.len()],
            is_read: vec![false; unit.states.len()],
            states: Vec::new(),
            wide: FxHashMap::default(),
            undefined: FxHashMap::default(),
            kept: FxHashMap::default(),
            size: 0,
        };
        let mut roots = read.to_vec();
        // What an edge reads, and the register it reads it for.
        let mut read_by_edge: Vec<(Id, Option<StateId>)> = Vec::new();
        for (place, state) in unit.states.iter().enumerate() {
            match state.kind {
                Kind::Register {
                    next, clock, reset, ..
                } => {
                    let id = StateId(place as u32);
                    let read = plan.read_by_edge(id, next).into_iter();
                    read_by_edge.extend(read.map(|it| (it, Some(id))));
                    read_by_edge.extend(reset.map(|it| (it.when, None)));
                    roots.extend(reset.map(|it| it.value));
                    roots.extend(clock);
                    plan.clocks.extend(clock);
                }
                Kind::Input | Kind::Output { .. } | Kind::Changing | Kind::Loop { .. } => {}
            }
        }
        plan.clocks.sort_unstable();
        plan.clocks.dedup();
        roots.extend(read_by_edge.iter().map(|it| it.0));
        let ordered = plan.order(&roots, read, &read_by_edge, children, is_top);
        roots.extend(plan.loops.iter().map(|it| it.1));
        for (class, items) in ordered.iter().enumerate() {
            for run in items.chunk_by(|a, b| a.child() == b.child()) {
                if let Some(child) = run[0].child() {
                    let steps = &mut plan.classes[class].steps;
                    steps.extend(run.iter().filter_map(|it| match *it {
                        Item::Child { child, class } => Some(Step::Child { child, class }),
                        Item::Value(_) => None,
                    }));
                    steps.push(Step::Take(child));
                    continue;
                }
                let values: Vec<Id> = values(run).collect();
                for function in cut::functions(graph, &values, activity, may_always) {
                    let step = Step::Compute(plan.functions.len());
                    plan.classes[class].steps.push(step);
                    plan.functions.push(function);
                }
            }
        }
        let order: Vec<Id> = ordered.iter().flat_map(|it| values(it)).collect();

        // What each part reads that it does not make.
        let mut kept: FxHashSet<Id> = roots.iter().copied().collect();
        let mut done: FxHashSet<Id> = FxHashSet::default();
        for (function, parts) in plan.functions.iter().enumerate() {
            for (part, Part { values, always }) in parts.iter().enumerate() {
                let made: FxHashSet<Id> = values.iter().copied().collect();
                let word = function as i32 * 8;
                let flag = (!always).then_some((word, 1 << part));
                // One that always runs may do so before the value is there.
                let early = flag.or(Some((word, 1 << 63)));
                let told = |state: StateId| match unit.states[state.index()].kind {
                    Kind::Input if is_top => flag,
                    Kind::Input | Kind::Output { .. } => early,
                    _ => flag,
                };
                let mut read = |of: Id| match graph[of].op {
                    Op::State(state) => {
                        plan.readers[state.index()].extend(told(state));
                        plan.is_read[state.index()] = true;
                    }
                    Op::Constant(_) | Op::Undef(_) => {}
                    _ if made.contains(&of) => {}
                    _ => {
                        let flag = if done.contains(&of) { flag } else { early };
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
                done.extend(made);
            }
        }
        // So do the functions that have no parts.
        let resets = plan.resets().into_iter();
        let mut used: Vec<Id> = resets
            .flat_map(|(when, of)| [when].into_iter().chain(of.into_iter().map(|it| it.1)))
            .collect();
        used.extend(plan.loops.iter().map(|it| it.1));
        for id in plan.cone(used.iter().copied()) {
            graph[id].op.operands(|of| used.push(of));
        }
        for id in used {
            if let Op::State(state) = graph[id].op {
                plan.is_read[state.index()] = true;
            }
        }
        // Who reads an output of a unit is told.
        let given: FxHashSet<StateId> = (read.iter())
            .filter(|_| !is_top)
            .filter_map(|&id| match graph[id].op {
                Op::State(state) => Some(state),
                _ => None,
            })
            .collect();
        let is_loaded = |it: &StateId| {
            let has_flags = !plan.readers[it.index()].is_empty() || given.contains(it);
            unit.states[it.index()].width <= 64 && !has_flags
        };
        let (loaded, registers): (Vec<_>, Vec<_>) = unit.registers().partition(is_loaded);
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
        if !is_top {
            plan.own_told = plan.flags as i32 * 8;
            plan.flags += read.len().div_ceil(64);
            for (output, &id) in read.iter().enumerate() {
                let flag = (plan.own_told + (output / 64) as i32 * 8, 1 << (output % 64));
                match graph[id].op {
                    Op::State(state) => plan.readers[state.index()].push(flag),
                    Op::Constant(_) | Op::Undef(_) => {}
                    _ => plan.wakes.entry(id).or_default().push(flag),
                }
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
        for child in children {
            plan.children.push(plan.size);
            plan.size = (plan.size.checked_add(child.size)).expect(TOO_LARGE);
        }
        for state in &unit.states {
            let at = match state.kind {
                Kind::Output { child, output } => {
                    let of = children[child];
                    plan.children[child] + of.place(of.unit.outputs[output])
                }
                _ => plan.take(state.width),
            };
            plan.states.push(at);
        }
        for &id in &unit.gives {
            if let Op::Give { child, input, .. } = graph[id].op {
                let (at, of) = (plan.children[child as usize], children[child as usize]);
                let flags = of.readers[input.index()].iter();
                let flags = flags.map(|(word, bits)| (at + word, *bits)).collect();
                let place = at + of.states[input.index()];
                plan.gives.insert(id, (place, flags));
            }
        }
        for at in 0..plan.clocks.len() {
            let place = plan.take(64);
            plan.take(64);
            plan.looked.insert(plan.clocks[at], place);
        }
        roots.iter().for_each(|&id| plan.lay_constant(id));

        for &id in &order {
            let is_give = matches!(graph[id].op, Op::Give { .. });
            graph[id].op.operands(|of| plan.lay_constant(of));
            let width = graph.width(id);
            if plan.may_be_undefined(id) {
                plan.lay_undefined(id);
            }
            if (kept.contains(&id) || keep_all) && !is_give {
                let at = plan.take(width);
                plan.kept.insert(id, at);
            }
            if width > 64 && !is_give && !matches!(graph[id].op, Op::State(_) | Op::Mux { .. }) {
                let at = plan.take(width);
                plan.wide.insert(id, at);
            }
        }
        for &id in read {
            // Read from the memory, where no other narrow constant is.
            if graph.known(id).is_some() && graph.width(id) <= 64 {
                let at = plan.take(64);
                plan.wide.insert(id, at);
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
            if let Kind::Register { clock, .. } = self.unit.states[register.index()].kind {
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

    /// Everything to compute, by the classes: each after its operands and near
    /// what reads it first, and then the states that an edge reads.
    fn order(
        &mut self,
        roots: &[Id],
        read: &[Id],
        read_by_edge: &[(Id, Option<StateId>)],
        children: &[&Plan],
        is_top: bool,
    ) -> Vec<Vec<Item>> {
        let mut gives = FxHashMap::default();
        for &id in &self.unit.gives {
            if let Op::Give { child, input, .. } = self.unit.graph[id].op {
                gives.insert((child as usize, input), id);
            }
        }
        // The outputs that need the same inputs, those that need few first.
        let mut classes: BTreeMap<(usize, Vec<StateId>), Vec<usize>> = BTreeMap::new();
        if !is_top {
            for (output, &id) in read.iter().enumerate() {
                let needs = self.needs(id, children, &gives);
                classes
                    .entry((needs.len(), needs))
                    .or_default()
                    .push(output);
            }
        }
        self.class_of = vec![0; read.len()];
        let mut done: FxHashMap<Item, usize> = FxHashMap::default();
        let mut ordered = Vec::new();
        for ((_, needs), outputs) in classes {
            let class = ordered.len();
            outputs.iter().for_each(|&it| self.class_of[it] = class);
            let roots = outputs.iter().map(|&it| Item::Value(read[it]));
            let (items, after) = self.follow(roots.collect(), class, &mut done, children, &gives);
            ordered.push(items);
            self.classes.push(Class {
                steps: Vec::new(),
                needs,
                after,
            });
        }

        let mut rest: Vec<Item> = roots.iter().map(|&id| Item::Value(id)).collect();
        rest.extend(self.unit.gives.iter().map(|&id| Item::Value(id)));
        for (child, of) in children.iter().enumerate() {
            let class = of.classes.len() - 1;
            rest.push(Item::Child { child, class });
        }
        let class = ordered.len();
        let (mut items, _) = self.follow(rest, class, &mut done, children, &gives);
        for &(id, _) in read_by_edge {
            if matches!(self.unit.graph[id].op, Op::State(_))
                && done.insert(Item::Value(id), class).is_none()
            {
                items.push(Item::Value(id));
            }
        }
        ordered.push(items);
        let inputs = (0..).map(StateId).zip(&self.unit.states);
        let inputs = inputs.filter(|(_, it)| matches!(it.kind, Kind::Input));
        self.classes.push(Class {
            steps: Vec::new(),
            needs: inputs.map(|it| it.0).collect(),
            after: (0..class).collect(),
        });
        ordered
    }

    /// What `roots` need that is not `done`, and which classes did some of
    /// the rest.
    fn follow(
        &mut self,
        roots: Vec<Item>,
        class: usize,
        done: &mut FxHashMap<Item, usize>,
        children: &[&Plan],
        gives: &FxHashMap<(usize, StateId), Id>,
    ) -> (Vec<Item>, Vec<usize>) {
        let graph = &self.unit.graph;
        let before = |child: usize, class: usize| -> Vec<Item> {
            let of = &children[child].classes[class];
            let classes = of.after.iter().map(|&class| Item::Child { child, class });
            let given = (of.needs.iter()).filter_map(|&input| gives.get(&(child, input)));
            classes.chain(given.map(|&id| Item::Value(id))).collect()
        };
        let (mut items, mut after) = (Vec::new(), Vec::new());
        // How many times in a row it takes children to make each.
        let mut rounds: FxHashMap<Item, usize> = FxHashMap::default();
        let round = |rounds: &FxHashMap<Item, usize>, of| rounds.get(&of).copied().unwrap_or(0);
        let mut open: Vec<(Item, bool)> = roots.into_iter().rev().map(|it| (it, false)).collect();
        // What a loop feeds itself with may be made of what reads the loop.
        let mut fed = Vec::new();
        while let Some((item, is_ready)) = open.pop().or_else(|| fed.pop()) {
            if is_ready {
                let mut last = 0;
                match item {
                    Item::Value(id) => graph[id].op.operands(|of| {
                        last = last.max(match self.output(of, children) {
                            Some(made) => rounds.get(&made).map_or(0, |it| it + 1),
                            None => round(&rounds, Item::Value(of)),
                        });
                    }),
                    Item::Child { child, class } => {
                        for of in before(child, class) {
                            last = last.max(round(&rounds, of));
                        }
                    }
                }
                rounds.insert(item, last);
                items.push(item);
                continue;
            }
            let op = match item {
                Item::Value(id) => Some(&graph[id].op),
                Item::Child { .. } => None,
            };
            if let Some(Op::Constant(_) | Op::Undef(_)) = op {
                continue;
            }
            if let Some(&Op::State(state)) = op {
                match self.unit.states[state.index()].kind {
                    Kind::Loop { next } if !self.loops.contains(&(state, next)) => {
                        self.loops.push((state, next));
                        fed.push((Item::Value(next), false));
                    }
                    _ => {
                        if let Item::Value(id) = item {
                            let made = self.output(id, children);
                            open.extend(made.map(|it| (it, false)));
                        }
                    }
                }
                continue;
            }
            if let Some(&of) = done.get(&item) {
                if of != class && !after.contains(&of) {
                    after.push(of);
                }
                continue;
            }
            done.insert(item, class);
            open.push((item, true));
            match item {
                Item::Value(id) => {
                    graph[id]
                        .op
                        .operands(|of| open.push((Item::Value(of), false)));
                }
                Item::Child { child, class } => {
                    open.extend(before(child, class).into_iter().map(|it| (it, false)));
                }
            }
        }
        // All that a child can do at once, it does at once.
        items.sort_by_key(|it| (rounds[it], it.child()));
        (items, after)
    }

    /// What makes `id`, if it is an output of a child.
    fn output(&self, id: Id, children: &[&Plan]) -> Option<Item> {
        let Op::State(state) = self.unit.graph[id].op else {
            return None;
        };
        match self.unit.states[state.index()].kind {
            Kind::Output { child, output } => {
                let class = children[child].class_of[output];
                Some(Item::Child { child, class })
            }
            _ => None,
        }
    }

    /// The inputs that `id` is made of in the same cycle.
    fn needs(
        &self,
        id: Id,
        children: &[&Plan],
        gives: &FxHashMap<(usize, StateId), Id>,
    ) -> Vec<StateId> {
        let graph = &self.unit.graph;
        let (mut needs, mut seen) = (Vec::new(), FxHashSet::default());
        let mut open = vec![id];
        while let Some(id) = open.pop() {
            if !seen.insert(id) {
                continue;
            }
            let Op::State(state) = graph[id].op else {
                graph[id].op.operands(|of| open.push(of));
                continue;
            };
            match self.unit.states[state.index()].kind {
                Kind::Input => needs.push(state),
                Kind::Loop { next } => open.push(next),
                Kind::Output { child, output } => {
                    let of = &children[child];
                    let needs = of.classes[of.class_of[output]].needs.iter();
                    open.extend(needs.filter_map(|&input| gives.get(&(child, input))));
                }
                Kind::Register { .. } | Kind::Changing => {}
            }
        }
        needs.sort_unstable();
        needs
    }

    /// Room for `width` bits, and past those of a value of more than 64 two
    /// words that stay 0: what is read of a row it does not have.
    fn take(&mut self, width: u32) -> i32 {
        let at = self.size;
        let words = words(width) + if width > 64 { 2 } else { 0 };
        self.size = i32::try_from(words * 8)
            .ok()
            .and_then(|size| at.checked_add(size))
            .expect(TOO_LARGE);
        at
    }

    /// Room for a constant of more than 64 bits, or for what is not defined.
    fn lay_constant(&mut self, id: Id) {
        let value = &self.unit.graph[id];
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
            let at = self.take(self.unit.graph.width(id));
            self.undefined.insert(id, at);
        }
    }

    /// Whether an operation is not defined for all of its operands.
    fn may_be_undefined(&self, id: Id) -> bool {
        let graph = &self.unit.graph;
        match graph[id].op {
            Op::Pick { of, at, row } => !always_a_row(graph.width(at), graph.width(of) / row),
            _ => false,
        }
    }

    /// Where what the source does not define at first is, its width, and
    /// whether it is then 0, as what has no `x` is, or drawn from a seed.
    pub fn drawn(&self) -> impl Iterator<Item = (usize, u32, bool)> {
        let mut undefined: Vec<_> = self.undefined.iter().collect();
        undefined.sort_unstable();
        let undefined =
            (undefined.into_iter()).map(|(&id, &at)| (at, self.unit.graph.width(id), false));
        (self.unit.registers())
            .map(|it| {
                let state = &self.unit.states[it.index()];
                let is_zero = matches!(
                    state.kind,
                    Kind::Register {
                        is_two_state: true,
                        ..
                    }
                );
                (self.states[it.index()], state.width, is_zero)
            })
            .chain(undefined)
            .map(|(at, width, is_zero)| (at as usize / 8, width, is_zero))
    }

    /// Where everything is that is not computed from anything else, and how
    /// many words: the same for each plan of a unit, in the same order.
    pub fn carried(&self) -> impl Iterator<Item = (usize, usize)> {
        let states = self.states.iter().zip(&self.unit.states);
        let states = states
            .filter(|(_, state)| !matches!(state.kind, Kind::Output { .. }))
            .map(|(&at, state)| (at as usize / 8, words(state.width)));
        // What each clock was, and whether it rose.
        let looked = self
            .clocks
            .iter()
            .map(|it| (self.looked[it] as usize / 8, 2));
        let drawn = self.drawn().map(|(at, width, _)| (at, words(width)));
        states.chain(looked).chain(drawn)
    }

    /// Which of the words that `task` is given is 0 where it has nothing to do,
    /// if there is one that says so.
    pub fn flags_of(&self, task: &Task) -> Option<usize> {
        match *task {
            Task::Compute(at) => (self.functions[at].iter().all(|it| !it.always)).then_some(at),
            Task::Take(child) => {
                let is_second = |kind: &Kind| matches!(*kind, Kind::Output { child: of, output } if of == child && output >= 64);
                let mut states = self.unit.states.iter();
                let is_one = !states.any(|it| is_second(&it.kind));
                is_one.then_some((self.children[child] + self.told[child]) as usize / 8)
            }
            Task::Load(group) if group.registers.len() <= 64 => {
                let (at, _) = self.due(group.registers[0]).expect("it has a flag");
                Some(at as usize / 8)
            }
            _ => None,
        }
    }

    /// Where everything is that code may name but flags, here and of the
    /// children, in words, how many each has, and that it is no flag.
    pub fn places(&self) -> Vec<(i32, i32, bool)> {
        let graph = &self.unit.graph;
        let place = |at: i32, width: u32| {
            // The address and the width of a wide one may be beside it.
            let more = if width > 64 { 2 } else { 0 };
            (at / 8, words(width) as i32 + more, false)
        };
        let states = self.states.iter().zip(&self.unit.states);
        let states = states.map(|(&at, it)| place(at, it.width));
        let values = [&self.wide, &self.undefined, &self.kept];
        let values = values.into_iter().flatten().map(|(&id, &at)| (id, at));
        let given = self.gives.iter().map(|(&id, it)| (id, it.0));
        let values = values
            .chain(given)
            .map(|(id, at)| place(at, graph.width(id)));
        let looked = self.looked.values();
        let looked = looked.flat_map(|&at| [place(at, 1), place(at + 8, 1)]);
        states.chain(values).chain(looked).collect()
    }

    /// Where a value is that holds what it did when nothing it reads changes.
    pub fn held(&self, id: Id) -> Option<i32> {
        match self.unit.graph[id].op {
            Op::State(state) => Some(self.states[state.index()]),
            _ => self.kept.get(&id).copied(),
        }
    }

    /// Where the value of a port is, in bytes.
    pub fn place(&self, id: Id) -> i32 {
        match self.unit.graph[id].op {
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
        let graph = &self.unit.graph;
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
                match self.unit.graph[id].op {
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
            let before = match self.unit.graph[id].op {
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
        let graph = &self.unit.graph;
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
        for state in self.unit.registers() {
            if let Kind::Register { reset, .. } = self.unit.states[state.index()].kind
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

    /// Gives `memory` what an instance has before anything is computed: the
    /// constants.
    pub fn begin(&self, memory: &mut [u64]) {
        for (&id, &at) in &self.wide {
            if let Some(known) = self.unit.graph.known(id) {
                let at = at as usize / 8;
                let known = known.words().expect("a constant is known");
                memory[at..][..known.len()].copy_from_slice(known);
            }
        }
    }
}

const TOO_LARGE: &str = "a design whose values fit in 2 GiB";

fn values(items: &[Item]) -> impl Iterator<Item = Id> {
    items.iter().filter_map(|it| match *it {
        Item::Value(id) => Some(id),
        Item::Child { .. } => None,
    })
}
