//! Machine code for a [`Design`], made in memory by Cranelift.
//!
//! All of it works on one array of words: what each state holds, each
//! constant and result of more than 64 bits, and each narrower result that
//! more than one function reads. A narrower value is a word in a register, a
//! wider one a pointer to its words, so that a choice between two of them
//! copies neither.
//!
//! Nothing is computed twice in a cycle and nothing is skipped: the values
//! of the graph are made in its order, cut into functions of [`CHUNK`], as
//! the time to compile one grows faster than its length.

use std::mem::transmute;

use astli_ir::Binary;
use astli_sema::Bit;
use cranelift::codegen::ir::FuncRef;
use cranelift::prelude::types::I64;
use cranelift::prelude::*;
use cranelift_jit::{JITBuilder, JITModule};
use cranelift_module::{FuncId, Linkage, Module, default_libcall_names};
use rustc_hash::{FxHashMap, FxHashSet};

use crate::flat::{Design, Held, Kind};
use crate::graph::{Graph, Id, Op, StateId};
use crate::wide::{self, DIVISIONS, HELPERS, words};

/// How many values, or registers, one function takes.
const CHUNK: usize = 256;

/// What each function is: it is given the memory, and says whether it
/// changed a state that others are computed from.
type Function = unsafe extern "C" fn(*mut u64) -> u64;

pub struct Machine {
    /// Never resized: some of its words point to others.
    pub memory: Vec<u64>,
    /// Where each state is.
    pub states: Vec<usize>,
    /// Where what is drawn from a seed is, and how many bits: what each
    /// register holds at first, and each value that is not defined.
    pub drawn: Vec<(usize, u32)>,
    /// Where each output is, or the word that points to it.
    outputs: FxHashMap<Id, Place>,
    /// Makes every value.
    compute: Vec<Function>,
    /// Gives each register what it holds after an edge.
    clock: Vec<Function>,
    /// Gives the registers of each reset that is active its value.
    reset: Function,
    /// Gives each loop what it feeds itself with.
    feed: Function,
    module: Option<JITModule>,
}

/// Where a value is, in words from the start of the memory.
#[derive(Debug, Clone, Copy)]
enum Place {
    At(usize),
    Pointer(usize),
}

impl Drop for Machine {
    fn drop(&mut self) {
        let module = self.module.take().expect("only this takes it");
        // SAFETY: the functions are private to the machine, and none runs.
        unsafe { module.free_memory() };
    }
}

impl Machine {
    pub fn new(design: &Design) -> Machine {
        let plan = Plan::new(design);
        let mut code = Code::new(design, &plan);
        let mut compute = Vec::new();
        for values in plan.order.chunks(CHUNK) {
            compute.push(code.function(|it| it.compute(values)));
        }
        let mut clock = Vec::new();
        for values in plan.saved.chunks(CHUNK) {
            clock.push(code.function(|it| it.save(values)));
        }
        let registers: Vec<StateId> = plan.registers().collect();
        for registers in registers.chunks(CHUNK) {
            clock.push(code.function(|it| it.load(registers)));
        }
        let resets = plan.resets();
        // Those active at the edge, which it may end.
        clock.push(code.function(|it| it.hold(&resets, Body::before)));
        let reset = code.function(|it| {
            let made = resets
                .iter()
                .flat_map(|(when, of)| [*when].into_iter().chain(of.iter().map(|it| it.1)));
            it.compute(&plan.cone(made));
            it.hold(&resets, Body::get);
        });
        let feed = code.function(|it| it.feed());

        let mut module = code.module;
        module.finalize_definitions().expect("memory for the code");
        let made = |id: FuncId| {
            let code = module.get_finalized_function(id);
            // SAFETY: every function was declared with this signature.
            unsafe { transmute::<*const u8, Function>(code) }
        };
        let all = |of: Vec<FuncId>| of.into_iter().map(made).collect();
        Machine {
            memory: plan.memory(),
            states: plan.states.iter().map(|&at| at as usize / 8).collect(),
            drawn: plan.drawn().collect(),
            outputs: (design.ports.iter())
                .map(|it| (it.value, plan.place(it.value)))
                .collect(),
            compute: all(compute),
            clock: all(clock),
            reset: made(reset),
            feed: made(feed),
            module: Some(module),
        }
    }

    fn run(&mut self, function: Function) -> bool {
        // SAFETY: the code reads and writes the words the plan laid out,
        // which are all in `memory`.
        unsafe { function(self.memory.as_mut_ptr()) != 0 }
    }

    /// Where the words of `output` are.
    pub fn output(&self, output: Id) -> usize {
        match self.outputs[&output] {
            Place::At(at) => at,
            Place::Pointer(at) => {
                let start = self.memory.as_ptr() as usize;
                (self.memory[at] as usize - start) / 8
            }
        }
    }

    /// Computes every value.
    pub fn compute(&mut self) {
        for at in 0..self.compute.len() {
            self.run(self.compute[at]);
        }
    }

    /// The edge of the clock, once everything is computed.
    pub fn clock(&mut self) {
        for at in 0..self.clock.len() {
            self.run(self.clock[at]);
        }
    }

    /// Whether a register changed as its reset is active. It may drive
    /// another's.
    pub fn reset(&mut self) -> bool {
        self.run(self.reset)
    }

    /// Whether a loop has not settled.
    pub fn feed(&mut self) -> bool {
        self.run(self.feed)
    }
}

/// Whether each number of `width` bits is that of one of `rows`.
fn always_a_row(width: u32, rows: u32) -> bool {
    width < 32 && 1 << width <= u64::from(rows)
}

/// What is computed in which order, and where everything is, each in bytes
/// from the start of the memory.
struct Plan<'d> {
    design: &'d Design,
    /// What an output or a state needs, but for constants and states.
    order: Vec<Id>,
    states: Vec<i32>,
    /// The words of each value of more than 64 bits that has its own.
    wide: FxHashMap<Id, i32>,
    /// What stands for each value that is not defined, or for what is not
    /// defined of one: a row past the end.
    undefined: FxHashMap<Id, i32>,
    /// The word a value is kept in for other functions: itself, or where its
    /// words are.
    kept: FxHashMap<Id, i32>,
    /// What an edge reads of the states, copied before it changes them.
    saved: Vec<Id>,
    copies: FxHashMap<Id, i32>,
    size: i32,
}

impl<'d> Plan<'d> {
    fn new(design: &'d Design) -> Plan<'d> {
        let graph = &design.graph;
        let mut plan = Plan {
            design,
            order: Vec::new(),
            states: Vec::new(),
            wide: FxHashMap::default(),
            undefined: FxHashMap::default(),
            kept: FxHashMap::default(),
            saved: Vec::new(),
            copies: FxHashMap::default(),
            size: 0,
        };
        for state in &design.states {
            let at = plan.take(state.width);
            plan.states.push(at);
        }
        let mut roots: Vec<Id> = design.ports.iter().map(|it| it.value).collect();
        let mut read_by_edge = Vec::new();
        for (place, state) in design.states.iter().enumerate() {
            match state.kind {
                Kind::Register { next, reset } => {
                    read_by_edge.extend(plan.read_by_edge(StateId(place as u32), next));
                    read_by_edge.extend(reset.map(|it| it.when));
                    roots.extend(reset.map(|it| it.value));
                }
                Kind::Loop { next } => roots.push(next),
                Kind::Input | Kind::Changing => {}
            }
        }
        roots.extend(&read_by_edge);
        plan.order = plan.cone(roots.iter().copied());
        roots.iter().for_each(|&id| plan.lay_constant(id));
        for id in read_by_edge {
            if plan.is_state(id) {
                plan.save(id);
            }
        }

        // What a function reads and another has made.
        let place: FxHashMap<Id, usize> = (plan.order.iter().enumerate())
            .map(|(place, &id)| (id, place / CHUNK))
            .collect();
        let mut kept: FxHashSet<Id> = roots.into_iter().collect();
        for (&id, chunk) in &place {
            graph[id].op.operands(|of| {
                if place.get(&of).is_some_and(|it| it != chunk) {
                    kept.insert(of);
                }
            });
        }
        for id in plan.order.clone() {
            graph[id].op.operands(|of| plan.lay_constant(of));
            let width = graph.width(id);
            if plan.may_be_undefined(id) {
                plan.lay_undefined(id);
            }
            if width > 64 && !matches!(graph[id].op, Op::Mux { .. }) {
                let at = plan.take(width);
                plan.wide.insert(id, at);
            } else if kept.contains(&id) {
                let at = plan.take(64);
                plan.kept.insert(id, at);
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
    fn drawn(&self) -> impl Iterator<Item = (usize, u32)> {
        let mut undefined: Vec<_> = self.undefined.iter().collect();
        undefined.sort_unstable();
        let undefined = (undefined.into_iter()).map(|(&id, &at)| (at, self.design.graph.width(id)));
        (self.registers())
            .map(|it| {
                (
                    self.states[it.index()],
                    self.design.states[it.index()].width,
                )
            })
            .chain(undefined)
            .map(|(at, width)| (at as usize / 8, width))
    }

    /// Where the value of a port is.
    fn place(&self, id: Id) -> Place {
        let value = &self.design.graph[id];
        let words = |at: i32| at as usize / 8;
        match (value.op.clone(), self.wide.get(&id)) {
            (Op::State(state), _) => Place::At(words(self.states[state.index()])),
            (Op::Undef(_), _) => Place::At(words(self.undefined[&id])),
            (_, Some(&at)) => Place::At(words(at)),
            _ if value.width > 64 => Place::Pointer(words(self.kept[&id])),
            _ => Place::At(words(self.kept[&id])),
        }
    }

    fn save(&mut self, id: Id) {
        if !self.copies.contains_key(&id) {
            let at = self.take(self.design.graph.width(id));
            self.copies.insert(id, at);
            self.saved.push(id);
        }
    }

    /// Whether `id` is, or may point to, what a state holds.
    fn is_state(&self, id: Id) -> bool {
        let graph = &self.design.graph;
        let mut seen = FxHashSet::default();
        let mut open = vec![id];
        while let Some(id) = open.pop() {
            match graph[id].op {
                Op::State(_) => return true,
                Op::Mux { then, other, .. } if graph.width(id) > 64 && seen.insert(id) => {
                    open.extend([then, other]);
                }
                _ => {}
            }
        }
        false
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
    fn done_after(&self, next: Id) -> FxHashMap<Id, Option<Id>> {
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
    fn cone(&self, of: impl Iterator<Item = Id>) -> Vec<Id> {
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

    fn registers(&self) -> impl Iterator<Item = StateId> {
        let states = self.design.states.iter().enumerate();
        states
            .filter(|(_, it)| matches!(it.kind, Kind::Register { .. }))
            .map(|(place, _)| StateId(place as u32))
    }

    /// The registers of each reset, with the value each is given.
    fn resets(&self) -> Vec<(Id, Vec<(StateId, Id)>)> {
        let mut resets: Vec<(Id, Vec<_>)> = Vec::new();
        let mut places = FxHashMap::default();
        for state in self.registers() {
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
    fn memory(&self) -> Vec<u64> {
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

/// The code made so far.
struct Code<'d> {
    design: &'d Design,
    plan: &'d Plan<'d>,
    module: JITModule,
    helpers: FxHashMap<&'static str, FuncId>,
    context: codegen::Context,
    builder: FunctionBuilderContext,
}

impl<'d> Code<'d> {
    fn new(design: &'d Design, plan: &'d Plan<'d>) -> Code<'d> {
        let mut flags = settings::builder();
        let check = if cfg!(debug_assertions) {
            "true"
        } else {
            "false"
        };
        for (name, value) in [("opt_level", "speed"), ("enable_verifier", check)] {
            flags.set(name, value).expect("a setting of Cranelift");
        }
        let isa = cranelift_native::builder()
            .expect("a machine Cranelift knows")
            .finish(settings::Flags::new(flags))
            .expect("settings that fit it");
        let mut builder = JITBuilder::with_isa(isa, default_libcall_names());
        for &(name, address, ..) in HELPERS {
            builder.symbol(name, address);
        }
        let mut module = JITModule::new(builder);
        let mut helpers = FxHashMap::default();
        for &(name, _, operands, gives) in HELPERS {
            let mut signature = module.make_signature();
            signature.params = vec![AbiParam::new(I64); operands];
            signature.returns = vec![AbiParam::new(I64); gives.into()];
            let id = module.declare_function(name, Linkage::Import, &signature);
            helpers.insert(name, id.expect("each is declared once"));
        }
        Code {
            design,
            plan,
            context: module.make_context(),
            module,
            helpers,
            builder: FunctionBuilderContext::new(),
        }
    }

    /// The function whose body `write` makes.
    fn function(&mut self, write: impl FnOnce(&mut Body)) -> FuncId {
        let signature = &mut self.context.func.signature;
        signature.params.push(AbiParam::new(I64));
        signature.returns.push(AbiParam::new(I64));
        let mut builder = FunctionBuilder::new(&mut self.context.func, &mut self.builder);
        let entry = builder.create_block();
        builder.append_block_params_for_function_params(entry);
        builder.switch_to_block(entry);
        let memory = builder.block_params(entry)[0];
        let changed = builder.declare_var(I64);
        let mut body = Body {
            design: self.design,
            graph: &self.design.graph,
            plan: self.plan,
            module: &mut self.module,
            helpers: &self.helpers,
            called: FxHashMap::default(),
            builder,
            memory,
            changed,
            made: FxHashMap::default(),
        };
        let zero = body.word(0);
        body.builder.def_var(changed, zero);
        write(&mut body);
        let changed = body.builder.use_var(changed);
        body.builder.ins().return_(&[changed]);
        body.builder.seal_all_blocks();
        body.builder.finalize();
        let id = (self.module)
            .declare_anonymous_function(&self.context.func.signature)
            .expect("one more function");
        (self.module.define_function(id, &mut self.context)).expect("code Cranelift compiles");
        self.module.clear_context(&mut self.context);
        id
    }
}

/// A value of the machine code, a word.
type Word = cranelift::prelude::Value;

/// A function as it is written.
struct Body<'f> {
    design: &'f Design,
    graph: &'f Graph,
    plan: &'f Plan<'f>,
    module: &'f mut JITModule,
    helpers: &'f FxHashMap<&'static str, FuncId>,
    called: FxHashMap<&'static str, FuncRef>,
    builder: FunctionBuilder<'f>,
    memory: Word,
    /// What the function returns.
    changed: Variable,
    /// Each value the function has at hand.
    made: FxHashMap<Id, Word>,
}

impl Body<'_> {
    // What a function does.

    /// Makes `values`, given in order.
    fn compute(&mut self, values: &[Id]) {
        for &id in values {
            let made = self.make(id);
            self.made.insert(id, made);
            if let Some(&at) = self.plan.kept.get(&id) {
                self.store(at, made);
            }
        }
    }

    /// Copies what an edge would change before it reads it.
    fn save(&mut self, values: &[Id]) {
        for &id in values {
            let value = self.get(id);
            self.assign(self.plan.copies[&id], value, self.graph.width(id));
        }
    }

    /// Gives `registers` their next values.
    fn load(&mut self, registers: &[StateId]) {
        for &state in registers {
            let Kind::Register { next, .. } = self.design.states[state.index()].kind else {
                unreachable!("only registers are loaded");
            };
            if self.graph.width(next) <= 64 {
                if self.graph[next].op != Op::State(state) {
                    let value = self.before(next);
                    self.store(self.plan.states[state.index()], value);
                }
            } else {
                let after = self.plan.done_after(next);
                self.change_to(state, next, None, &after);
            }
        }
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
                    let not = self.builder.ins().bxor_imm(select, 1);
                    self.only_if(not, |it| it.change_to(state, other, after[&id], after));
                }
                Op::Put {
                    at: row,
                    row: rows,
                    low,
                    with,
                    ..
                } => {
                    let index = self.before(row);
                    let (start, _) = self.row(index, self.graph.width(row), rows, width);
                    let start = self.builder.ins().iadd_imm(start, i64::from(low));
                    let (into, has) = (self.address(at), self.graph.width(with));
                    let with = self.before(with);
                    self.insert(into, width, start, with, has);
                }
                _ => {
                    let value = self.before(id);
                    self.assign(at, value, width);
                }
            }
        }
    }

    /// Gives the registers of each reset that is active its value; `read`
    /// says whether it is.
    fn hold(&mut self, resets: &[(Id, Vec<(StateId, Id)>)], read: impl Fn(&mut Self, Id) -> Word) {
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
        for (place, state) in self.design.states.iter().enumerate() {
            if let Kind::Loop { next } = state.kind {
                let next = self.get(next);
                self.change(StateId(place as u32), next);
            }
        }
    }

    // What it is made of.

    fn word(&mut self, value: u64) -> Word {
        self.builder.ins().iconst(I64, value as i64)
    }

    fn load_word(&mut self, at: i32) -> Word {
        let flags = MemFlags::trusted();
        self.builder.ins().load(I64, flags, self.memory, at)
    }

    fn store(&mut self, at: i32, value: Word) {
        let flags = MemFlags::trusted();
        self.builder.ins().store(flags, value, self.memory, at);
    }

    fn address(&mut self, at: i32) -> Word {
        self.builder.ins().iadd_imm(self.memory, i64::from(at))
    }

    /// Calls a function of [`wide`](crate::wide), and gives what it returns
    /// if it does.
    fn call(&mut self, name: &'static str, operands: &[Word]) -> Option<Word> {
        let function = *self.called.entry(name).or_insert_with(|| {
            let id = self.helpers[name];
            self.module.declare_func_in_func(id, self.builder.func)
        });
        let call = self.builder.ins().call(function, operands);
        self.builder.inst_results(call).first().copied()
    }

    fn asked(&mut self, name: &'static str, operands: &[Word]) -> Word {
        self.call(name, operands).expect("it returns a word")
    }

    /// The low `width` bits of a word.
    fn mask(&mut self, value: Word, width: u32) -> Word {
        match width {
            64.. => value,
            _ => {
                let mask = self.word(wide::low(width));
                self.builder.ins().band(value, mask)
            }
        }
    }

    /// 1 where the condition holds, and 0 where not.
    fn compare(&mut self, holds: IntCC, a: Word, b: Word) -> Word {
        let bit = self.builder.ins().icmp(holds, a, b);
        self.builder.ins().uextend(I64, bit)
    }

    /// Runs `then` only where `when` is not 0. What is made there is not at
    /// hand after it.
    fn only_if(&mut self, when: Word, then: impl FnOnce(&mut Self)) {
        let block = self.builder.create_block();
        let after = self.builder.create_block();
        self.builder.ins().brif(when, block, &[], after, &[]);
        self.builder.switch_to_block(block);
        let made = self.made.clone();
        then(self);
        self.made = made;
        self.builder.ins().jump(after, &[]);
        self.builder.switch_to_block(after);
    }

    /// Copies a value to `at`, unless it is there.
    fn assign(&mut self, at: i32, value: Word, width: u32) {
        if width <= 64 {
            return self.store(at, value);
        }
        let to = self.address(at);
        let differs = self.builder.ins().icmp(IntCC::NotEqual, to, value);
        self.only_if(differs, |it| {
            let width = it.word(width.into());
            it.call("copy", &[to, value, width]);
        });
    }

    /// As [`assign`](Body::assign), to a state, noting whether that changes
    /// it.
    fn change(&mut self, state: StateId, value: Word) {
        let (at, width) = (
            self.plan.states[state.index()],
            self.design.states[state.index()].width,
        );
        let same = if width <= 64 {
            let held = self.load_word(at);
            self.compare(IntCC::Equal, held, value)
        } else {
            let (held, width) = (self.address(at), self.word(width.into()));
            self.asked("equal", &[held, value, width])
        };
        let differs = self.builder.ins().bxor_imm(same, 1);
        let changed = self.builder.use_var(self.changed);
        let changed = self.builder.ins().bor(changed, differs);
        self.builder.def_var(self.changed, changed);
        self.assign(at, value, width);
    }

    /// A value as it was before the edge.
    fn before(&mut self, id: Id) -> Word {
        match self.plan.copies.get(&id) {
            Some(&at) if self.graph.width(id) <= 64 => self.load_word(at),
            Some(&at) => self.address(at),
            None => self.get(id),
        }
    }

    /// A value that is made already: here, or by another function.
    fn get(&mut self, id: Id) -> Word {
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
            _ => match self.plan.wide.get(&id) {
                Some(&at) => self.address(at),
                None => self.load_word(self.plan.kept[&id]),
            },
        };
        self.made.insert(id, made);
        made
    }

    /// What stands for `id` where it is not defined.
    fn undefined(&mut self, id: Id) -> Word {
        let at = self.plan.undefined[&id];
        match self.graph.width(id) {
            65.. => self.address(at),
            _ => self.load_word(at),
        }
    }

    /// Computes a value from its operands, or its
    /// [`undefined`](Body::undefined) one.
    fn make(&mut self, id: Id) -> Word {
        let graph = self.graph;
        let width = graph.width(id);
        let is_wide = width > 64;
        match &graph[id].op {
            Op::Constant(_) | Op::Undef(_) | Op::State(_) => unreachable!("nothing makes it"),
            Op::Not(of) => {
                let of = self.get(*of);
                if is_wide {
                    return self.own(id, "not", &[of]);
                }
                let not = self.builder.ins().bnot(of);
                self.mask(not, width)
            }
            Op::Parity(of) => {
                let (width, of) = (graph.width(*of), self.get(*of));
                if width > 64 {
                    let width = self.word(width.into());
                    return self.asked("parity", &[of, width]);
                }
                let ones = self.builder.ins().popcnt(of);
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
                self.builder.ins().select(select, then, other)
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
                let (start, _) = self.row(index, graph.width(*at), *row, width);
                let start = self.builder.ins().iadd_imm(start, i64::from(*low));
                let (of, has) = (self.get(*of), graph.width(*with));
                let with = self.get(*with);
                if is_wide {
                    let own = self.own(id, "copy", &[of]);
                    self.insert(own, width, start, with, has);
                    return own;
                }
                // A shift goes round where it is more than the word.
                let ones = self.word(wide::low(has));
                let (ones, with) = (self.shl(ones, start), self.shl(with, start));
                let kept = self.builder.ins().band_not(of, ones);
                let both = self.builder.ins().bor(kept, with);
                self.mask(both, width)
            }
        }
    }

    /// Calls `name` to put a value of more than 64 bits where it belongs.
    fn own(&mut self, id: Id, name: &'static str, operands: &[Word]) -> Word {
        let own = self.address(self.plan.wide[&id]);
        let width = self.word(self.graph.width(id).into());
        let operands = [&[own], operands, &[width]].concat();
        self.call(name, &operands);
        own
    }

    /// `value << by`, 0 where that is 64 or more.
    fn shl(&mut self, value: Word, by: Word) -> Word {
        let shifted = self.builder.ins().ishl(value, by);
        self.unless_past(shifted, by, 64)
    }

    fn shr(&mut self, value: Word, by: Word) -> Word {
        let shifted = self.builder.ins().ushr(value, by);
        self.unless_past(shifted, by, 64)
    }

    /// `value` where `at` is below `end`, and 0 where not.
    fn unless_past(&mut self, value: Word, at: Word, end: u32) -> Word {
        let zero = self.word(0);
        let within = (self.builder.ins()).icmp_imm(IntCC::UnsignedLessThan, at, i64::from(end));
        self.builder.ins().select(within, value, zero)
    }

    /// The first bit of the row that `index`, of `width` bits, names in a
    /// value of `has` bits, or one past it all if it has no such row, and
    /// whether it has: nothing if it always does.
    fn row(&mut self, mut index: Word, width: u32, row: u32, has: u32) -> (Word, Option<Word>) {
        let rows = has.div_ceil(row);
        if width > 64 {
            // All of it counts, and beyond 64 bits nothing has a row.
            index = self.clamped(index, width);
        }
        let start = self.builder.ins().imul_imm(index, i64::from(row));
        if always_a_row(width, rows) {
            return (start, None);
        }
        let end = self.word(has.into());
        let within = (self.builder.ins()).icmp_imm(IntCC::UnsignedLessThan, index, i64::from(rows));
        (self.builder.ins().select(within, start, end), Some(within))
    }

    /// The first word of a wider value, or all ones if another is not 0.
    fn clamped(&mut self, of: Word, width: u32) -> Word {
        let flags = MemFlags::trusted();
        let first = self.builder.ins().load(I64, flags, of, 0);
        let mut rest = self.word(0);
        for at in 1..words(width) as i32 {
            let word = self.builder.ins().load(I64, flags, of, at * 8);
            rest = self.builder.ins().bor(rest, word);
        }
        let ones = self.word(u64::MAX);
        self.builder.ins().select(rest, ones, first)
    }

    fn insert(&mut self, into: Word, width: u32, at: Word, with: Word, has: u32) {
        let name = if has > 64 { "insert" } else { "insert_word" };
        let (width, has) = (self.word(width.into()), self.word(has.into()));
        self.call(name, &[into, width, at, with, has]);
    }

    fn extract(&mut self, id: Id, of: Id, low: u32) -> Word {
        let (width, has) = (self.graph.width(id), self.graph.width(of));
        let of = self.get(of);
        if has <= 64 {
            let shifted = self.builder.ins().ushr_imm(of, i64::from(low));
            return match low + width == has {
                true => shifted,
                false => self.mask(shifted, width),
            };
        }
        if width > 64 {
            let (own, low) = (self.address(self.plan.wide[&id]), self.word(low.into()));
            let (width, has) = (self.word(width.into()), self.word(has.into()));
            self.call("window", &[own, width, of, has, low]);
            return own;
        }
        let flags = MemFlags::trusted();
        let (at, shift) = ((low / 64) as i32 * 8, i64::from(low % 64));
        let first = self.builder.ins().load(I64, flags, of, at);
        let mut made = self.builder.ins().ushr_imm(first, shift);
        if low % 64 + width > 64 {
            let second = self.builder.ins().load(I64, flags, of, at + 8);
            let second = self.builder.ins().ishl_imm(second, 64 - shift);
            made = self.builder.ins().bor(made, second);
        }
        self.mask(made, width)
    }

    fn concat(&mut self, id: Id, parts: &[Id]) -> Word {
        let width = self.graph.width(id);
        let mut made: Vec<Option<Word>> = vec![None; words(width)];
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
                    let ones = self.builder.ins().ineg(value);
                    for low in (0..total).step_by(64) {
                        let count = (total - low).min(64);
                        let ones = self.mask(ones, count);
                        self.join(&mut made, at + low, ones, count);
                    }
                } else if has <= 64 {
                    self.join(&mut made, at, value, has);
                } else {
                    for low in (0..has).step_by(64) {
                        let flags = MemFlags::trusted();
                        let word = (self.builder.ins()).load(I64, flags, value, low as i32 / 8);
                        self.join(&mut made, at + low, word, (has - low).min(64));
                    }
                }
            }
            at += total;
        }
        let made: Vec<Word> = (made.into_iter())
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
    fn join(&mut self, words: &mut [Option<Word>], at: u32, value: Word, count: u32) {
        let (place, shift) = ((at / 64) as usize, at % 64);
        let mut add = |it: &mut Self, place: usize, bits: Word| {
            words[place] = Some(match words[place] {
                Some(word) => it.builder.ins().bor(word, bits),
                None => bits,
            });
        };
        let low = self.builder.ins().ishl_imm(value, i64::from(shift));
        add(self, place, low);
        if shift + count > 64 {
            let high = self.builder.ins().ushr_imm(value, i64::from(64 - shift));
            add(self, place + 1, high);
        }
    }

    fn pick(&mut self, id: Id, of: Id, at: Id, row: u32) -> Word {
        let index = self.get(at);
        let (start, within) = self.row(index, self.graph.width(at), row, self.graph.width(of));
        let picked = self.picked(id, of, row, start);
        match within {
            Some(within) => {
                let undefined = self.undefined(id);
                self.builder.ins().select(within, picked, undefined)
            }
            None => picked,
        }
    }

    /// The bits of `of` from bit `start` up, 0 past its end.
    fn picked(&mut self, id: Id, of: Id, row: u32, start: Word) -> Word {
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
        let place = self.builder.ins().ushr_imm(start, 6);
        let offset = self.builder.ins().ishl_imm(place, 3);
        let from = self.builder.ins().iadd(of, offset);
        let shift = self.builder.ins().band_imm(start, 63);
        let flags = MemFlags::trusted();
        let first = self.builder.ins().load(I64, flags, from, 0);
        let mut made = self.builder.ins().ushr(first, shift);
        if 64 % row != 0 || width > row {
            // The next word's bits, shifted by 64 where none are needed: by
            // one, and then by at most 63.
            let second = self.builder.ins().load(I64, flags, from, 8);
            let second = self.builder.ins().ishl_imm(second, 1);
            let rest = self.builder.ins().bxor_imm(shift, 63);
            let second = self.builder.ins().ishl(second, rest);
            made = self.builder.ins().bor(made, second);
        }
        self.mask(made, width)
    }

    /// An operation on two values of `width` bits, at most 64.
    fn binary(&mut self, op: Binary, a: Word, b: Word, width: u32) -> Word {
        use IntCC::*;
        let signed = |it: &mut Self, value: Word| {
            let unused = i64::from(64 - width);
            let value = it.builder.ins().ishl_imm(value, unused);
            it.builder.ins().sshr_imm(value, unused)
        };
        let made = match op {
            Binary::And => return self.builder.ins().band(a, b),
            Binary::Or => return self.builder.ins().bor(a, b),
            Binary::Xor => return self.builder.ins().bxor(a, b),
            Binary::Eq => return self.compare(Equal, a, b),
            Binary::Ne => return self.compare(NotEqual, a, b),
            Binary::LtU => return self.compare(UnsignedLessThan, a, b),
            Binary::LeU => return self.compare(UnsignedLessThanOrEqual, a, b),
            Binary::LtS | Binary::LeS => {
                let (a, b) = (signed(self, a), signed(self, b));
                let order = match op {
                    Binary::LtS => SignedLessThan,
                    _ => SignedLessThanOrEqual,
                };
                return self.compare(order, a, b);
            }
            Binary::Add => self.builder.ins().iadd(a, b),
            Binary::Sub => self.builder.ins().isub(a, b),
            Binary::Mul => self.builder.ins().imul(a, b),
            Binary::DivU | Binary::RemU => {
                // The machine traps on a division by zero, so 0 is divided
                // by 1 then.
                let one = self.word(1);
                let a = self.builder.ins().select(b, a, b);
                let by = self.builder.ins().select(b, b, one);
                match op {
                    Binary::DivU => self.builder.ins().udiv(a, by),
                    _ => self.builder.ins().urem(a, by),
                }
            }
            Binary::DivS | Binary::RemS => {
                let (a, b) = (signed(self, a), signed(self, b));
                let name = if op == Binary::DivS {
                    "div_word"
                } else {
                    "rem_word"
                };
                self.asked(name, &[a, b])
            }
            Binary::Shl => self.shl(a, b),
            Binary::ShrU => return self.shr(a, b),
            Binary::ShrS => {
                let a = signed(self, a);
                let most = self.word(63);
                let by = self.builder.ins().umin(b, most);
                self.builder.ins().sshr(a, by)
            }
        };
        self.mask(made, width)
    }

    /// An operation on two values of more than 64 bits.
    fn binary_wide(&mut self, id: Id, op: Binary, a: Word, b: Word, operands: u32) -> Word {
        let name = match op {
            Binary::And => "and",
            Binary::Or => "or",
            Binary::Xor => "xor",
            Binary::Add => "add",
            Binary::Sub => "sub",
            Binary::Mul => "mul",
            Binary::Shl => "shl",
            Binary::ShrU => "shr",
            Binary::ShrS => "shr_signed",
            Binary::DivU | Binary::DivS | Binary::RemU | Binary::RemS => {
                let own = self.address(self.plan.wide[&id]);
                let place = DIVISIONS.iter().position(|&it| it == op);
                let place = self.word(place.expect("it is one of them") as u64);
                let width = self.word(operands.into());
                self.call("divide", &[own, a, b, width, place]);
                return own;
            }
            Binary::Eq | Binary::Ne => {
                return self.order("equal", a, b, operands, op == Binary::Ne);
            }
            Binary::LtU => return self.order("less", a, b, operands, false),
            Binary::LeU => return self.order("less", b, a, operands, true),
            Binary::LtS => return self.order("less_signed", a, b, operands, false),
            Binary::LeS => return self.order("less_signed", b, a, operands, true),
        };
        self.own(id, name, &[a, b])
    }

    fn order(&mut self, name: &'static str, a: Word, b: Word, width: u32, not: bool) -> Word {
        let width = self.word(width.into());
        let holds = self.asked(name, &[a, b, width]);
        self.builder.ins().bxor_imm(holds, i64::from(not))
    }
}
