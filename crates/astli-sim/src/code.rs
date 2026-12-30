//! The code of a design, whatever it is written with: what each function
//! does, as operations on words of 64 bits.
//!
//! A value of at most 64 bits is a word, and a wider one a pointer to its
//! words, so that a choice between two of them copies neither.

use astli_ir::Binary::{self, *};
use astli_sema::Bit;
use rustc_hash::FxHashMap;
use std::collections::BTreeMap;

use crate::arms::{self, Choice, Step};
use crate::cut::Part;
use crate::flat::{Kind, Unit};
use crate::graph::{Graph, Id, Op, StateId};
use crate::plan::{Flags, Group, Plan, always_a_row};
use crate::wide::{self, DIVISIONS, words};

/// The most bits of a value that are taken out of a wider one by the code
/// itself: a call takes longer than a few words do.
const INLINE: u32 = 512;

/// What code is written with, one operation after another. A function is given
/// the memory, where each place is a number of bytes from the start.
pub trait Target {
    /// A word that is made already.
    type Word: Copy;
    /// A word that is not always the same one.
    type Cell: Copy;

    fn word(&mut self, value: u64) -> Self::Word;
    /// The address of a place in the memory.
    fn address(&mut self, at: i32) -> Self::Word;
    /// The word `at` bytes from `from`, or in the memory if there is none.
    fn load(&mut self, from: Option<Self::Word>, at: i32) -> Self::Word;
    /// Stores a word where [`load`](Target::load) gives it.
    fn store(&mut self, to: Option<Self::Word>, at: i32, value: Self::Word);
    /// An operation on words. A shift is by the low 6 bits, a comparison
    /// gives 0 or 1, and nothing is divided by 0.
    fn op(&mut self, op: Binary, a: Self::Word, b: Self::Word) -> Self::Word;
    /// How many bits of a word are 1.
    fn ones(&mut self, of: Self::Word) -> Self::Word;
    /// `then` where `when` is not 0, and `other` where it is.
    fn select(&mut self, when: Self::Word, then: Self::Word, other: Self::Word) -> Self::Word;
    /// Calls a function of [`wide`](crate::wide), and gives what it returns
    /// if it does.
    fn call(&mut self, name: &'static str, operands: &[Self::Word]) -> Option<Self::Word>;
    /// What follows runs only where `when` is not 0, up to
    /// [`otherwise`](Target::otherwise) or [`end_if`](Target::end_if).
    fn begin_if(&mut self, when: Self::Word);
    /// And what follows this only where it is.
    fn otherwise(&mut self);
    fn end_if(&mut self);
    fn cell(&mut self) -> Self::Cell;
    fn put(&mut self, cell: Self::Cell, value: Self::Word);
    /// What was put there last, by all that ran.
    fn held(&mut self, cell: Self::Cell) -> Self::Word;
}

/// What a function does.
pub enum Task<'p> {
    /// Computes the parts of the function at a place whose flags are set.
    Compute(usize),
    /// Sets the flags of what reads the outputs of a child that have changed.
    Take(usize),
    /// Looks at the clocks: which rose since it last did, if any.
    Look,
    /// Gives registers what they hold after an edge, those without a flag.
    Copy(&'p Group),
    /// As that, those whose flags are set.
    Load(&'p Group),
    /// Gives the registers of each reset that is active its value, with what
    /// an edge that may end the reset has read.
    HoldAtEdge,
    /// As that, between two edges.
    Hold,
    /// Gives each loop what it feeds itself with.
    Feed,
}

/// Writes a function that does `task`, and gives what it returns: whether it
/// changed a state, but where it does not matter.
pub fn write<T: Target>(plan: &Plan, task: &Task, target: &mut T) -> T::Word {
    let changed = target.cell();
    let none = target.word(0);
    target.put(changed, none);
    let mut body = Body {
        unit: plan.unit,
        graph: &plan.unit.graph,
        plan,
        target,
        changed,
        made: FxHashMap::default(),
        order: Vec::new(),
    };
    match *task {
        Task::Compute(place) => body.compute(place, &plan.functions[place]),
        Task::Take(child) => body.take(child),
        Task::Look => body.look(),
        Task::Copy(group) => body.at_edge(group.clock, |it| {
            group.registers.iter().for_each(|&state| it.copy(state));
        }),
        Task::Load(group) => body.at_edge(group.clock, |it| it.load(&group.registers)),
        Task::HoldAtEdge => body.hold(&plan.resets(), Body::before),
        Task::Hold => {
            let resets = plan.resets();
            let made = (resets.iter())
                .flat_map(|(when, of)| [*when].into_iter().chain(of.iter().map(|it| it.1)));
            body.make_all(&plan.cone(made));
            body.hold(&resets, Body::get);
        }
        Task::Feed => body.feed(),
    }
    body.target.held(changed)
}

/// A function as it is written.
struct Body<'f, T: Target> {
    unit: &'f Unit,
    graph: &'f Graph,
    plan: &'f Plan<'f>,
    target: &'f mut T,
    changed: T::Cell,
    /// Each value the function has at hand, and in which order it got them.
    made: FxHashMap<Id, T::Word>,
    order: Vec<Id>,
}

impl<T: Target> Body<'_, T> {
    // What a function does.

    /// Runs those of `parts` whose flags are set: the bits of the word of the
    /// function at `place`.
    fn compute(&mut self, place: usize, parts: &[Part]) {
        let plan = self.plan;
        let at = place as i32 * 8;
        for (part, Part { values, always }) in parts.iter().enumerate() {
            let run = |it: &mut Self| {
                let is_read = |id| plan.kept.contains_key(&id);
                it.follow(&arms::steps(it.graph, values, is_read));
                for &id in values {
                    if let Some(&at) = plan.kept.get(&id) {
                        let width = it.graph.width(id);
                        match plan.wakes.get(&id).filter(|it| !it.is_empty()) {
                            Some(flags) => it.update_waking(at, it.made[&id], width, flags),
                            None => it.assign(at, it.made[&id], width),
                        }
                    }
                }
            };
            if *always {
                run(self);
                continue;
            }
            // One before it may have set its flag.
            let flags = self.load_word(at);
            self.only_if_flag(flags, 1 << part, run);
        }
        let none = self.word(0);
        self.store(at, none);
    }

    /// Stores a value at `at`, and does `then` if it was another before.
    fn update(&mut self, at: i32, value: T::Word, width: u32, then: impl FnOnce(&mut Self)) {
        if width > 64 {
            let differs = match width > INLINE {
                true => {
                    let (to, width) = (self.address(at), self.word(width.into()));
                    self.asked("update", &[to, value, width])
                }
                false => {
                    let held = self.address(at);
                    self.differ(held, value, width)
                }
            };
            return self.only_if(differs, |it| {
                if width <= INLINE {
                    it.each_word(at, width, |it, at| it.target.load(Some(value), at));
                }
                then(it);
            });
        }
        let held = self.load_word(at);
        let differs = self.op(Ne, held, value);
        self.only_if(differs, |it| {
            it.store(at, value);
            then(it);
        });
    }

    /// As [`update`](Self::update), and sets `flags` if it was another.
    fn update_waking(&mut self, at: i32, value: T::Word, width: u32, flags: &Flags) {
        if width > 64 || flags.len() > 1 {
            return self.update(at, value, width, |it| it.wake(flags));
        }
        // A branch that is hard to guess takes longer than this.
        let held = self.load_word(at);
        let differs = self.op(Ne, held, value);
        self.store(at, value);
        let zero = self.word(0);
        let all = self.op(Sub, zero, differs);
        for &(at, bits) in flags {
            let bits = self.word(bits);
            let bits = self.op(And, all, bits);
            let set = self.load_word(at);
            let set = self.op(Or, set, bits);
            self.store(at, set);
        }
    }

    fn wake(&mut self, flags: &Flags) {
        for &(at, bits) in flags {
            let set = self.load_word(at);
            let bits = self.word(bits);
            let set = self.op(Or, set, bits);
            self.store(at, set);
        }
    }

    /// Makes `values`, given in order.
    fn make_all(&mut self, values: &[Id]) {
        for &id in values {
            let made = match self.graph[id].op {
                Op::State(_) => self.get(id),
                _ => self.make(id),
            };
            self.has(id, made);
        }
    }

    fn follow(&mut self, steps: &[Step]) {
        for step in steps {
            let Choice {
                select,
                muxes,
                sides,
            } = match step {
                Step::Make(id) => {
                    self.make_all(&[*id]);
                    continue;
                }
                Step::Choose(choice) => choice,
            };
            let select = self.get(*select);
            let cells: Vec<_> = muxes.iter().map(|_| self.target.cell()).collect();
            self.target.begin_if(select);
            for (side, steps) in sides.iter().enumerate() {
                if side == 1 {
                    self.target.otherwise();
                }
                self.scoped(|it| {
                    it.follow(steps);
                    for (&id, &cell) in muxes.iter().zip(&cells) {
                        let Op::Mux { then, other, .. } = it.graph[id].op else {
                            unreachable!("only muxes choose");
                        };
                        let value = it.get([then, other][side]);
                        it.target.put(cell, value);
                    }
                });
            }
            self.target.end_if();
            for (&id, cell) in muxes.iter().zip(cells) {
                let made = self.target.held(cell);
                self.has(id, made);
            }
        }
    }

    fn has(&mut self, id: Id, made: T::Word) {
        self.made.insert(id, made);
        self.order.push(id);
    }

    /// What `then` makes is not at hand after it, as it may not have run.
    fn scoped(&mut self, then: impl FnOnce(&mut Self)) {
        let before = self.order.len();
        then(self);
        for id in self.order.drain(before..) {
            self.made.remove(&id);
        }
    }

    fn note(&mut self, changed: bool) {
        let changed = self.target.word(changed.into());
        self.target.put(self.changed, changed);
    }

    fn take(&mut self, of: usize) {
        let plan = self.plan;
        // By the word that has the flags of 64 of its outputs.
        let mut read: BTreeMap<i32, Vec<(u64, &Flags)>> = BTreeMap::new();
        for (state, flags) in self.unit.states.iter().zip(&plan.readers) {
            if let Kind::Output { child, output } = state.kind
                && child == of
            {
                let at = plan.children[child] + plan.told[child] + (output / 64) as i32 * 8;
                let flag = 1 << (output % 64);
                read.entry(at).or_default().push((flag, flags));
            }
        }
        for (at, outputs) in read {
            let told = self.load_word(at);
            self.only_if(told, |it| {
                let none = it.word(0);
                it.store(at, none);
                for (flag, flags) in outputs {
                    it.only_if_flag(told, flag, |it| it.wake(flags));
                }
            });
        }
    }

    fn look(&mut self) {
        let mut any = self.word(0);
        for &clock in &self.plan.clocks {
            let at = self.plan.looked[&clock];
            let (is, was) = (self.get(clock), self.load_word(at));
            let was_low = self.by(Xor, was, 1);
            let rose = self.op(And, is, was_low);
            self.store(at, is);
            self.store(at + 8, rose);
            any = self.op(Or, any, rose);
        }
        self.target.put(self.changed, any);
    }

    /// Does `then` if `clock` rose, or if there is none.
    fn at_edge(&mut self, clock: Option<Id>, then: impl FnOnce(&mut Self)) {
        let Some(clock) = clock else {
            return then(self);
        };
        let rose = self.load_word(self.plan.looked[&clock] + 8);
        self.only_if(rose, then);
    }

    /// Gives those of `registers` whose flags are set their next values.
    fn load(&mut self, registers: &[StateId]) {
        let plan = self.plan;
        for registers in registers.chunks(64) {
            let (at, _) = plan.due(registers[0]).expect("it has a flag");
            let flags = self.load_word(at);
            self.only_if(flags, |it| {
                let none = it.word(0);
                it.store(at, none);
                for (place, &state) in registers.iter().enumerate() {
                    it.only_if_flag(flags, 1 << place, |it| it.load_one(state));
                }
            });
        }
    }

    fn copy(&mut self, state: StateId) {
        let next = self.unit.next(state);
        if self.graph[next].op != Op::State(state) {
            let value = self.before(next);
            self.store(self.plan.states[state.index()], value);
        }
    }

    fn load_one(&mut self, state: StateId) {
        let plan = self.plan;
        let next = self.unit.next(state);
        let at = plan.states[state.index()];
        self.note(false);
        if self.graph.width(next) > 64 {
            self.change_to(state, next, None, &plan.done_after(next));
        } else if self.graph[next].op != Op::State(state) {
            let value = self.before(next);
            return self.update_waking(at, value, 64, &plan.readers[state.index()]);
        }
        let changed = self.target.held(self.changed);
        self.only_if(changed, |it| {
            it.wake(&plan.readers[state.index()]);
        });
    }

    /// Makes a register, which holds `from`, hold `to`; its own value where
    /// `from` is none. `after` is what [`Plan::done_after`] says.
    fn change_to(
        &mut self,
        state: StateId,
        to: Id,
        from: Option<Id>,
        after: &FxHashMap<Id, Option<Id>>,
    ) {
        let mut steps = Vec::new();
        let mut last = Some(to);
        while let Some(id) = last.filter(|_| last != from) {
            steps.push(id);
            last = after[&id];
        }
        let at = self.plan.states[state.index()];
        let width = self.graph.width(to);
        for id in steps.into_iter().rev() {
            match self.graph[id].op {
                Op::State(held) if held == state => {}
                Op::Mux {
                    select,
                    then,
                    other,
                } => {
                    let select = self.before(select);
                    self.only_if(select, |it| it.change_to(state, then, after[&id], after));
                    let not = self.by(Xor, select, 1);
                    self.only_if(not, |it| it.change_to(state, other, after[&id], after));
                }
                Op::Put {
                    at: row,
                    row: rows,
                    low,
                    with,
                    ..
                } => {
                    let (into, index) = (self.address(at), self.before(row));
                    let row = (index, self.graph.width(row), rows);
                    let has = self.graph.width(with);
                    let with = self.before(with);
                    self.insert(into, width, row, low, with, has);
                    self.note(true);
                }
                _ => {
                    let value = self.before(id);
                    self.assign(at, value, width);
                    self.note(true);
                }
            }
        }
    }

    /// Gives the registers of each reset that is active its value; `read`
    /// says whether it is.
    fn hold(
        &mut self,
        resets: &[(Id, Vec<(StateId, Id)>)],
        read: impl Fn(&mut Self, Id) -> T::Word,
    ) {
        for (when, registers) in resets {
            let when = read(self, *when);
            self.only_if(when, |it| {
                for &(state, value) in registers {
                    let value = it.get(value);
                    it.change(state, value);
                }
            });
        }
    }

    /// Gives each loop what it feeds itself with.
    fn feed(&mut self) {
        for &(state, next) in &self.plan.loops {
            let next = self.get(next);
            self.change(state, next);
        }
    }

    // What it is made of.

    fn op(&mut self, op: Binary, a: T::Word, b: T::Word) -> T::Word {
        self.target.op(op, a, b)
    }

    fn by(&mut self, op: Binary, a: T::Word, b: u32) -> T::Word {
        let b = self.word(b.into());
        self.op(op, a, b)
    }

    fn word(&mut self, value: u64) -> T::Word {
        self.target.word(value)
    }

    fn load_word(&mut self, at: i32) -> T::Word {
        self.target.load(None, at)
    }

    fn store(&mut self, at: i32, value: T::Word) {
        self.target.store(None, at, value);
    }

    fn address(&mut self, at: i32) -> T::Word {
        self.target.address(at)
    }

    /// Calls a function of [`wide`](crate::wide), and gives what it returns
    /// if it does.
    fn call(&mut self, name: &'static str, operands: &[T::Word]) -> Option<T::Word> {
        self.target.call(name, operands)
    }

    fn asked(&mut self, name: &'static str, operands: &[T::Word]) -> T::Word {
        self.call(name, operands).expect("it returns a word")
    }

    /// The low `width` bits of a word.
    fn mask(&mut self, value: T::Word, width: u32) -> T::Word {
        match width {
            64.. => value,
            _ => {
                let mask = self.word(wide::low(width));
                self.op(And, value, mask)
            }
        }
    }

    /// Runs `then` only where `when` is not 0. What is made there is not at
    /// hand after it.
    fn only_if(&mut self, when: T::Word, then: impl FnOnce(&mut Self)) {
        self.target.begin_if(when);
        self.scoped(then);
        self.target.end_if();
    }

    fn only_if_flag(&mut self, flags: T::Word, flag: u64, then: impl FnOnce(&mut Self)) {
        let flag = self.word(flag);
        let set = self.op(And, flags, flag);
        self.only_if(set, then);
    }

    /// Copies a value to `at`, unless it is there.
    fn assign(&mut self, at: i32, value: T::Word, width: u32) {
        if width <= 64 {
            return self.store(at, value);
        }
        let to = self.address(at);
        let differs = self.op(Ne, to, value);
        self.only_if(differs, |it| {
            if width > INLINE {
                let width = it.word(width.into());
                it.call("copy", &[to, value, width]);
            } else {
                it.each_word(at, width, |it, at| it.target.load(Some(value), at));
            }
        });
    }

    /// Stores the words of a value at `at`, each made by where it is in it.
    fn each_word(&mut self, at: i32, width: u32, mut make: impl FnMut(&mut Self, i32) -> T::Word) {
        for low in (0..words(width) as i32 * 8).step_by(8) {
            let word = make(self, low);
            self.store(at + low, word);
        }
    }

    /// Whether two values of more than 64 bits differ: not 0 if they do.
    fn differ(&mut self, a: T::Word, b: T::Word, width: u32) -> T::Word {
        let mut any = self.word(0);
        for at in (0..words(width) as i32 * 8).step_by(8) {
            let (a, b) = (self.target.load(Some(a), at), self.target.load(Some(b), at));
            let bits = self.op(Xor, a, b);
            any = self.op(Or, any, bits);
        }
        any
    }

    /// Gives a state a value, noting whether that changes it.
    fn change(&mut self, state: StateId, value: T::Word) {
        let plan = self.plan;
        let (at, width) = (
            plan.states[state.index()],
            self.unit.states[state.index()].width,
        );
        self.update(at, value, width, |it| {
            it.note(true);
            it.wake(&plan.readers[state.index()]);
            // The next edge gives a register what it would have held.
            it.wake(&plan.due(state).into_iter().collect());
        });
    }

    /// A value as it was before the edge.
    fn before(&mut self, id: Id) -> T::Word {
        match self.graph[id].op {
            Op::State(_) => self.kept(id),
            _ => self.get(id),
        }
    }

    fn kept(&mut self, id: Id) -> T::Word {
        let at = self.plan.kept[&id];
        match self.graph.width(id) {
            65.. => self.address(at),
            _ => self.load_word(at),
        }
    }

    /// A value that is made already: here, or by another function.
    fn get(&mut self, id: Id) -> T::Word {
        if let Some(&made) = self.made.get(&id) {
            return made;
        }
        let of = &self.graph[id];
        let is_wide = of.width > 64;
        let made = match &of.op {
            Op::State(state) => {
                let at = self.plan.states[state.index()];
                match is_wide {
                    true => self.address(at),
                    false => self.load_word(at),
                }
            }
            Op::Constant(bits) if !is_wide => {
                self.word(bits.words().expect("a constant is known")[0])
            }
            Op::Undef(_) => self.undefined(id),
            Op::Constant(_) => self.address(self.plan.wide[&id]),
            _ => self.kept(id),
        };
        self.has(id, made);
        made
    }

    /// What stands for `id` where it is not defined.
    fn undefined(&mut self, id: Id) -> T::Word {
        let at = self.plan.undefined[&id];
        match self.graph.width(id) {
            65.. => self.address(at),
            _ => self.load_word(at),
        }
    }

    /// Computes a value from its operands, or its
    /// [`undefined`](Body::undefined) one.
    fn make(&mut self, id: Id) -> T::Word {
        let graph = self.graph;
        let width = graph.width(id);
        let is_wide = width > 64;
        match &graph[id].op {
            Op::Constant(_) | Op::Undef(_) | Op::State(_) => unreachable!("nothing makes it"),
            Op::Give { of, .. } => {
                let (of, (at, flags)) = (self.get(*of), &self.plan.gives[&id]);
                self.update_waking(*at, of, width, flags);
                of
            }
            Op::Not(of) => {
                let of = self.get(*of);
                if is_wide && width <= INLINE {
                    let own = self.plan.wide[&id];
                    self.each_word(own, width, |it, at| {
                        let ones = it.word(wide::low(width - at as u32 * 8));
                        let of = it.target.load(Some(of), at);
                        it.op(Xor, of, ones)
                    });
                    return self.address(own);
                }
                if is_wide {
                    return self.own(id, "not", &[of]);
                }
                let ones = self.word(u64::MAX);
                let not = self.op(Xor, of, ones);
                self.mask(not, width)
            }
            Op::Parity(of) => {
                let (width, of) = (graph.width(*of), self.get(*of));
                if width > 64 {
                    let width = self.word(width.into());
                    return self.asked("parity", &[of, width]);
                }
                let ones = self.target.ones(of);
                self.mask(ones, 1)
            }
            Op::Binary { op, lhs, rhs } => {
                let operands = graph.width(*lhs);
                let (lhs, rhs) = (self.get(*lhs), self.get(*rhs));
                match operands {
                    65.. => self.binary_wide(id, *op, lhs, rhs, operands),
                    width => self.binary(*op, lhs, rhs, width),
                }
            }
            Op::Mux {
                select,
                then,
                other,
            } => {
                let select = self.get(*select);
                let (then, other) = (self.get(*then), self.get(*other));
                self.target.select(select, then, other)
            }
            Op::Extract { of, low } => self.extract(id, *of, *low),
            Op::Concat(parts) => self.concat(id, parts),
            Op::Pick { of, at, row } => self.pick(id, *of, *at, *row),
            Op::Put {
                of,
                at,
                row,
                low,
                with,
            } => {
                let index = self.get(*at);
                let (of, has) = (self.get(*of), graph.width(*with));
                let with = self.get(*with);
                if is_wide {
                    let at_row = (index, graph.width(*at), *row);
                    let at = self.plan.wide[&id];
                    self.assign(at, of, width);
                    let own = self.address(at);
                    self.insert(own, width, at_row, *low, with, has);
                    return own;
                }
                let (start, _) = self.row(index, graph.width(*at), *row, width);
                let start = self.by(Add, start, *low);
                // A shift goes round where it is more than the word.
                let ones = self.word(wide::low(has));
                let (ones, with) = (self.shl(ones, start), self.shl(with, start));
                let both = self.replaced(of, ones, with);
                self.mask(both, width)
            }
        }
    }

    /// `held`, but `with` where `ones` are.
    fn replaced(&mut self, held: T::Word, ones: T::Word, with: T::Word) -> T::Word {
        let all = self.word(u64::MAX);
        let others = self.op(Xor, ones, all);
        let kept = self.op(And, held, others);
        self.op(Or, kept, with)
    }

    /// Calls `name` to put a value of more than 64 bits where it belongs.
    fn own(&mut self, id: Id, name: &'static str, operands: &[T::Word]) -> T::Word {
        let own = self.address(self.plan.wide[&id]);
        let width = self.word(self.graph.width(id).into());
        let operands = [&[own], operands, &[width]].concat();
        self.call(name, &operands);
        own
    }

    /// `value << by`, 0 where that is 64 or more.
    fn shl(&mut self, value: T::Word, by: T::Word) -> T::Word {
        let shifted = self.op(Shl, value, by);
        self.unless_past(shifted, by, 64)
    }

    fn shr(&mut self, value: T::Word, by: T::Word) -> T::Word {
        let shifted = self.op(ShrU, value, by);
        self.unless_past(shifted, by, 64)
    }

    /// `value` where `at` is below `end`, and 0 where not.
    fn unless_past(&mut self, value: T::Word, at: T::Word, end: u32) -> T::Word {
        let zero = self.word(0);
        let within = self.by(LtU, at, end);
        self.target.select(within, value, zero)
    }

    /// The first bit of the row that `index`, of `width` bits, names in a
    /// value of `has` bits, or one past it all if it has no such row, and
    /// whether it has: nothing if it always does.
    fn row(
        &mut self,
        mut index: T::Word,
        width: u32,
        row: u32,
        has: u32,
    ) -> (T::Word, Option<T::Word>) {
        let rows = has.div_ceil(row);
        if width > 64 {
            // All of it counts, and beyond 64 bits nothing has a row.
            index = self.clamped(index, width);
        }
        let start = self.by(Mul, index, row);
        if always_a_row(width, rows) {
            return (start, None);
        }
        let end = self.word(has.into());
        let within = self.by(LtU, index, rows);
        (self.target.select(within, start, end), Some(within))
    }

    /// The first word of a wider value, or all ones if another is not 0.
    fn clamped(&mut self, of: T::Word, width: u32) -> T::Word {
        let first = self.target.load(Some(of), 0);
        let mut rest = self.word(0);
        for at in 1..words(width) as i32 {
            let word = self.target.load(Some(of), at * 8);
            rest = self.op(Or, rest, word);
        }
        let ones = self.word(u64::MAX);
        self.target.select(rest, ones, first)
    }

    /// Writes `with`, of `has` bits, to a value of `width`, from the bit `low`
    /// of a row up: the row by its index, how wide that is, and how many bits
    /// a row has.
    fn insert(
        &mut self,
        into: T::Word,
        width: u32,
        (index, index_width, row): (T::Word, u32, u32),
        low: u32,
        with: T::Word,
        has: u32,
    ) {
        let (start, within) = self.row(index, index_width, row, width);
        let at = self.by(Add, start, low);
        let in_one_word = match row % 64 {
            0 => low % 64 + has <= 64,
            _ => 64 % row == 0 && low + has <= row,
        };
        if in_one_word && width.is_multiple_of(row) {
            let one = self.word(1);
            return self.only_if(within.unwrap_or(one), |it| {
                let place = it.by(ShrU, at, 6);
                let offset = it.by(Shl, place, 3);
                let to = it.op(Add, into, offset);
                let shift = it.by(And, at, 63);
                let ones = it.word(wide::low(has));
                let ones = it.op(Shl, ones, shift);
                let with = it.op(Shl, with, shift);
                let held = it.target.load(Some(to), 0);
                let word = it.replaced(held, ones, with);
                it.target.store(Some(to), 0, word);
            });
        }
        let name = if has > 64 { "insert" } else { "insert_word" };
        let (width, has) = (self.word(width.into()), self.word(has.into()));
        self.call(name, &[into, width, at, with, has]);
    }

    fn extract(&mut self, id: Id, of: Id, low: u32) -> T::Word {
        let (width, has) = (self.graph.width(id), self.graph.width(of));
        let of = self.get(of);
        if has <= 64 {
            let shifted = self.by(ShrU, of, low);
            return match low + width == has {
                true => shifted,
                false => self.mask(shifted, width),
            };
        }
        if width <= 64 {
            return self.bits(of, low, width);
        }
        let at = self.plan.wide[&id];
        if width > INLINE {
            let (own, low) = (self.address(at), self.word(low.into()));
            let (width, has) = (self.word(width.into()), self.word(has.into()));
            self.call("window", &[own, width, of, has, low]);
            return own;
        }
        for start in (0..width).step_by(64) {
            let word = self.bits(of, low + start, (width - start).min(64));
            self.store(at + start as i32 / 8, word);
        }
        self.address(at)
    }

    /// `width` bits, at most 64, from bit `low` up of a value that is wider.
    fn bits(&mut self, of: T::Word, low: u32, width: u32) -> T::Word {
        let (at, shift) = ((low / 64) as i32 * 8, (low % 64));
        let mut made = self.target.load(Some(of), at);
        if shift > 0 {
            made = self.by(ShrU, made, shift);
        }
        if low % 64 + width > 64 {
            let second = self.target.load(Some(of), at + 8);
            let second = self.by(Shl, second, 64 - shift);
            made = self.op(Or, made, second);
        }
        self.mask(made, width)
    }

    fn concat(&mut self, id: Id, parts: &[Id]) -> T::Word {
        let width = self.graph.width(id);
        let mut made: Vec<Option<T::Word>> = vec![None; words(width)];
        let mut at = 0;
        let mut rest = parts;
        while let [part, ..] = *rest {
            let has = self.graph.width(part);
            // A sign is one bit many times.
            let times = match has {
                1 => rest.iter().take_while(|&&it| it == part).count(),
                _ => 1,
            };
            rest = &rest[times..];
            let total = has * times as u32;
            if !self.graph.is(part, Bit::Zero) {
                let value = self.get(part);
                if times > 1 {
                    let zero = self.word(0);
                    let ones = self.op(Sub, zero, value);
                    for low in (0..total).step_by(64) {
                        let count = (total - low).min(64);
                        let ones = self.mask(ones, count);
                        self.join(&mut made, at + low, ones, count);
                    }
                } else if has <= 64 {
                    self.join(&mut made, at, value, has);
                } else {
                    for low in (0..has).step_by(64) {
                        let word = self.target.load(Some(value), low as i32 / 8);
                        self.join(&mut made, at + low, word, (has - low).min(64));
                    }
                }
            }
            at += total;
        }
        let made: Vec<T::Word> = (made.into_iter())
            .map(|it| it.unwrap_or_else(|| self.word(0)))
            .collect();
        if let [word] = made[..] {
            return word;
        }
        let own = self.plan.wide[&id];
        for (place, word) in made.into_iter().enumerate() {
            self.store(own + place as i32 * 8, word);
        }
        self.address(own)
    }

    /// Adds `count` bits, those of `value`, to words that have none there.
    fn join(&mut self, words: &mut [Option<T::Word>], at: u32, value: T::Word, count: u32) {
        let (place, shift) = ((at / 64) as usize, at % 64);
        let mut add = |it: &mut Self, place: usize, bits: T::Word| {
            words[place] = Some(match words[place] {
                Some(word) => it.op(Or, word, bits),
                None => bits,
            });
        };
        let low = self.by(Shl, value, shift);
        add(self, place, low);
        if shift + count > 64 {
            let high = self.by(ShrU, value, 64 - shift);
            add(self, place + 1, high);
        }
    }

    fn pick(&mut self, id: Id, of: Id, at: Id, row: u32) -> T::Word {
        let index = self.get(at);
        let (start, within) = self.row(index, self.graph.width(at), row, self.graph.width(of));
        let picked = self.picked(id, of, row, start);
        match within {
            Some(within) => {
                let undefined = self.undefined(id);
                self.target.select(within, picked, undefined)
            }
            None => picked,
        }
    }

    /// The bits of `of` from bit `start` up, 0 past its end.
    fn picked(&mut self, id: Id, of: Id, row: u32, start: T::Word) -> T::Word {
        let (width, has) = (self.graph.width(id), self.graph.width(of));
        let of = self.get(of);
        if width > 64 {
            let own = self.address(self.plan.wide[&id]);
            let (width, has) = (self.word(width.into()), self.word(has.into()));
            self.call("window", &[own, width, of, has, start]);
            return own;
        }
        if has <= 64 {
            let made = self.shr(of, start);
            return self.mask(made, width);
        }
        let place = self.by(ShrU, start, 6);
        let offset = self.by(Shl, place, 3);
        let from = self.op(Add, of, offset);
        let shift = self.by(And, start, 63);
        let first = self.target.load(Some(from), 0);
        let mut made = self.op(ShrU, first, shift);
        if 64 % row != 0 || width > row {
            // The next word's bits, shifted by 64 where none are needed: by
            // one, and then by at most 63.
            let second = self.target.load(Some(from), 8);
            let second = self.by(Shl, second, 1);
            let rest = self.by(Xor, shift, 63);
            let second = self.op(Shl, second, rest);
            made = self.op(Or, made, second);
        }
        self.mask(made, width)
    }

    /// An operation on two values of `width` bits, at most 64.
    fn binary(&mut self, op: Binary, a: T::Word, b: T::Word, width: u32) -> T::Word {
        let signed = |it: &mut Self, value: T::Word| {
            let unused = 64 - width;
            let value = it.by(Shl, value, unused);
            it.by(ShrS, value, unused)
        };
        let made = match op {
            And => return self.op(And, a, b),
            Or => return self.op(Or, a, b),
            Xor => return self.op(Xor, a, b),
            Eq => return self.op(Eq, a, b),
            Ne => return self.op(Ne, a, b),
            LtU => return self.op(LtU, a, b),
            LeU => return self.op(LeU, a, b),
            LtS | LeS => {
                let (a, b) = (signed(self, a), signed(self, b));
                return self.op(op, a, b);
            }
            Add => self.op(Add, a, b),
            Sub => self.op(Sub, a, b),
            Mul => self.op(Mul, a, b),
            DivU | RemU => {
                // The machine traps on a division by zero, so 0 is divided
                // by 1 then.
                let one = self.word(1);
                let a = self.target.select(b, a, b);
                let by = self.target.select(b, b, one);
                self.op(op, a, by)
            }
            DivS | RemS => {
                let (a, b) = (signed(self, a), signed(self, b));
                let name = if op == DivS { "div_word" } else { "rem_word" };
                self.asked(name, &[a, b])
            }
            Shl => self.shl(a, b),
            ShrU => return self.shr(a, b),
            ShrS => {
                let a = signed(self, a);
                let most = self.word(63);
                let is_less = self.op(LtU, b, most);
                let by = self.target.select(is_less, b, most);
                self.op(ShrS, a, by)
            }
        };
        self.mask(made, width)
    }

    /// An operation on two values of more than 64 bits.
    fn binary_wide(
        &mut self,
        id: Id,
        op: Binary,
        a: T::Word,
        b: T::Word,
        operands: u32,
    ) -> T::Word {
        if operands <= INLINE && matches!(op, And | Or | Xor) {
            let own = self.plan.wide[&id];
            self.each_word(own, operands, |it, at| {
                let (a, b) = (it.target.load(Some(a), at), it.target.load(Some(b), at));
                it.op(op, a, b)
            });
            return self.address(own);
        }
        if operands <= INLINE && matches!(op, Eq | Ne) {
            let differ = self.differ(a, b, operands);
            return self.by(op, differ, 0);
        }
        let name = match op {
            And => "and",
            Or => "or",
            Xor => "xor",
            Add => "add",
            Sub => "sub",
            Mul => "mul",
            Shl => "shl",
            ShrU => "shr",
            ShrS => "shr_signed",
            DivU | DivS | RemU | RemS => {
                let own = self.address(self.plan.wide[&id]);
                let place = DIVISIONS.iter().position(|&it| it == op);
                let place = self.word(place.expect("it is one of them") as u64);
                let width = self.word(operands.into());
                self.call("divide", &[own, a, b, width, place]);
                return own;
            }
            Eq | Ne => {
                return self.order("equal", a, b, operands, op == Ne);
            }
            LtU => return self.order("less", a, b, operands, false),
            LeU => return self.order("less", b, a, operands, true),
            LtS => return self.order("less_signed", a, b, operands, false),
            LeS => return self.order("less_signed", b, a, operands, true),
        };
        self.own(id, name, &[a, b])
    }

    fn order(
        &mut self,
        name: &'static str,
        a: T::Word,
        b: T::Word,
        width: u32,
        not: bool,
    ) -> T::Word {
        let width = self.word(width.into());
        let holds = self.asked(name, &[a, b, width]);
        self.by(Xor, holds, not.into())
    }
}
