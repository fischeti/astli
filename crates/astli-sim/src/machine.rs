//! A design as it runs: its memory, and the functions that work on it.
//!
//! The values of the graph are made in its order, cut into parts, and a part
//! runs only if something it reads has changed: whatever changes a value
//! sets the flag of each part that reads it. So does a register load only if
//! what an edge reads for it has changed. Where little of a design is busy
//! this is most of what makes it fast.

use std::any::Any;
use std::io;
use std::path::Path;
use std::sync::Arc;
use std::thread;

use rustc_hash::FxHashMap;

use crate::access::Access;
use crate::activity::Activity;
use crate::code::Task;
use crate::flat::{Design, Kind};
use crate::graph::{Id, StateId};
use crate::plan::{Flags, Plan, Step};
use crate::threads::{self, Crew, Known};
use crate::{c, jit};

/// What each function is: it is given the memory, and says whether it
/// changed a state that others are computed from.
pub type Function = unsafe extern "C" fn(*mut u64) -> u64;

/// A function of an instance.
#[derive(Clone, Copy)]
pub struct Call {
    pub function: Function,
    /// Where the memory of the instance begins.
    pub begin: usize,
    /// Which of the tasks the function does.
    pub task: usize,
    /// The word that is 0 where it has nothing to do.
    pub flags: usize,
}

pub struct Machine {
    /// Never resized: some of its words point to others.
    pub memory: Vec<u64>,
    /// Where each state of the top is.
    states: Vec<usize>,
    /// The flags of the parts that read each.
    readers: Vec<Flags>,
    is_read: Vec<bool>,
    /// Where the flags are, and how many words.
    flags: Vec<(usize, usize)>,
    /// Where what is drawn from a seed is, and how many bits: what each
    /// register holds at first, and each value that is not defined.
    pub drawn: Vec<(usize, u32, bool)>,
    /// Those that are registers.
    pub registers: Vec<(usize, u32)>,
    /// What another machine of the design has to hold to go on from here:
    /// where it is, and how many words.
    carried: Vec<(usize, usize)>,
    /// Where each output is.
    outputs: FxHashMap<Id, usize>,
    /// The words of flags that something sets after what they are for ran.
    late: Vec<usize>,
    /// Finds which clocks rose, and whether one did.
    look: Vec<Call>,
    /// Gives the registers without a clock what they hold next.
    step: Vec<Call>,
    /// What makes every value, and `step` with the same for the registers whose
    /// clock rose.
    known: Arc<Known>,
    /// Runs what `known` has on several threads, if it may.
    crew: Option<Crew>,
    /// Gives the registers of each reset that is active its value.
    reset: Vec<Call>,
    /// Gives each loop what it feeds itself with.
    feed: Vec<Call>,
    /// Of each unit, and where the instances of each begin.
    pub activity: Option<Vec<Activity>>,
    begins: Vec<Vec<usize>>,
    /// What the functions are in, for as long as they may run.
    _code: Box<dyn Any + Send>,
}

/// The functions of some tasks, in their order, and what they are in.
pub type Compiled = (Vec<Function>, Box<dyn Any + Send>);

/// How a machine is made.
#[derive(Clone, Copy, Default)]
pub struct How<'a> {
    /// Whether it records which values change.
    pub records: bool,
    /// What was recorded, to cut it by.
    pub activity: Option<&'a [Activity]>,
    /// Where it is compiled as C, if it is.
    pub through_c: Option<&'a Path>,
}

/// Which functions do what for a unit, by their places.
#[derive(Default)]
struct Functions {
    compute: Vec<usize>,
    take: Vec<usize>,
    look: Vec<usize>,
    step: Vec<usize>,
    clock: Vec<usize>,
    reset: Vec<usize>,
    feed: Vec<usize>,
}

/// The plan of each unit, after those of the units in it.
fn plans<'d>(design: &'d Design, how: &How) -> Vec<Plan<'d>> {
    let ports: Vec<Id> = design.ports.iter().map(|it| it.value).collect();
    let mut plans: Vec<Option<Plan>> = design.units.iter().map(|_| None).collect();
    let mut open = vec![0];
    while let Some(&at) = open.last() {
        let unit = &design.units[at];
        let before = open.len();
        open.extend(unit.children.iter().filter(|&&it| plans[it].is_none()));
        if open.len() > before {
            continue;
        }
        open.pop();
        if plans[at].is_none() {
            let children: Vec<&Plan> = (unit.children.iter())
                .map(|&it| plans[it].as_ref().expect("it is made before"))
                .collect();
            let read = if at == 0 { &ports } else { &unit.outputs };
            let activity = how.activity.map(|it| &it[at]);
            // A function with a part that always runs is never left out, which
            // is worth more in a large design than what C gains by it.
            let may_always = how.through_c.is_some() && design.units.len() == 1;
            let plan = Plan::new(
                unit,
                &children,
                activity,
                may_always,
                how.records,
                read,
                at == 0,
            );
            plans[at] = Some(plan);
        }
    }
    let plans = plans.into_iter();
    plans.map(|it| it.expect("each is in another")).collect()
}

/// Puts the functions of every instance in the order they run in.
struct Schedule<'p> {
    plans: &'p [Plan<'p>],
    functions: Vec<Functions>,
    made: Vec<Function>,
    /// The word of an instance that is 0 where each has nothing to do.
    flags: Vec<Option<usize>>,
    /// When the flags of each word are read.
    read: FxHashMap<usize, usize>,
    /// When some of a word are set.
    set: Vec<(usize, usize)>,
}

impl Schedule<'_> {
    /// Every instance below one of `unit` at `begin`, those within it first.
    fn instances(&self, unit: usize, begin: usize, to: &mut Vec<(usize, usize)>) {
        let plan = &self.plans[unit];
        for (&child, &at) in plan.unit.children.iter().zip(&plan.children) {
            self.instances(child, begin + at as usize / 8, to);
        }
        to.push((unit, begin));
    }

    fn compute(&mut self, unit: usize, begin: usize, class: usize, to: &mut Vec<Call>) {
        let plans = self.plans;
        let plan = &plans[unit];
        for &step in &plan.classes[class].steps {
            let function = match step {
                Step::Child { child, class } => {
                    let at = begin + plan.children[child] as usize / 8;
                    self.compute(plan.unit.children[child], at, class, to);
                    continue;
                }
                Step::Compute(at) => {
                    self.read.insert(begin + at, to.len());
                    for id in plan.functions[at].iter().flat_map(|it| &it.values) {
                        let given = plan.gives.get(id).map(|it| &it.1);
                        for flags in given.into_iter().chain(plan.wakes.get(id)) {
                            self.sets(begin, flags, to.len());
                        }
                    }
                    self.functions[unit].compute[at]
                }
                Step::Take(child) => {
                    for (state, flags) in plan.unit.states.iter().zip(&plan.readers) {
                        if matches!(state.kind, Kind::Output { child: of, .. } if of == child) {
                            self.sets(begin, flags, to.len());
                        }
                    }
                    self.functions[unit].take[child]
                }
            };
            to.push(self.call(function, begin));
        }
    }

    fn call(&self, task: usize, begin: usize) -> Call {
        // The memory ends with a word that is never 0.
        let never = self.plans[0].size as usize / 8;
        Call {
            function: self.made[task],
            begin,
            task,
            flags: self.flags[task].map_or(never, |at| begin + at),
        }
    }

    fn sets(&mut self, begin: usize, flags: &Flags, now: usize) {
        let words = flags.iter().map(|it| begin + it.0 as usize / 8);
        self.set.extend(words.map(|word| (word, now)));
    }

    /// The words that are set after they are read.
    fn late(&self) -> Vec<usize> {
        let set = self.set.iter();
        let late = set.filter(|(word, now)| self.read.get(word).is_some_and(|it| it < now));
        let mut late: Vec<usize> = late.map(|it| it.0).collect();
        late.sort_unstable();
        late.dedup();
        late
    }
}

impl Machine {
    pub fn new(design: &Design, how: How) -> io::Result<Machine> {
        let plans = plans(design, &how);

        let mut tasks = Vec::new();
        let mut functions = Vec::new();
        for plan in &plans {
            let mut of = Functions::default();
            let mut add = |task| {
                tasks.push((plan, task));
                tasks.len() - 1
            };
            let computed = 0..plan.functions.len();
            of.compute = computed.map(|it| add(Task::Compute(it))).collect();
            let children = 0..plan.children.len();
            of.take = children.map(|it| add(Task::Take(it))).collect();
            if !plan.clocks.is_empty() {
                of.look.push(add(Task::Look));
            }
            let loaded = plan.loaded.iter().map(|it| (it.clock, Task::Copy(it)));
            let flagged = plan.registers.iter().map(|it| (it.clock, Task::Load(it)));
            for (clock, task) in loaded.chain(flagged) {
                match clock {
                    None => of.step.push(add(task)),
                    Some(_) => of.clock.push(add(task)),
                }
            }
            if !plan.resets().is_empty() {
                // Those active at the edge, which it may end.
                of.clock.push(add(Task::HoldAtEdge));
                of.reset.push(add(Task::Hold));
            }
            if !plan.loops.is_empty() {
                of.feed.push(add(Task::Feed));
            }
            functions.push(of);
        }
        let (access, compiled) = thread::scope(|scope| {
            let access = scope.spawn(|| Access::all(&plans, &tasks));
            let compiled = match how.through_c {
                None => Ok(jit::compile(&tasks)),
                Some(dir) => c::compile(&tasks, dir),
            };
            (access.join().expect("what each touches"), compiled)
        });
        let (made, code) = compiled?;

        let mut schedule = Schedule {
            plans: &plans,
            functions,
            made,
            flags: tasks.iter().map(|(plan, it)| plan.flags_of(it)).collect(),
            read: FxHashMap::default(),
            set: Vec::new(),
        };
        let mut instances = Vec::new();
        schedule.instances(0, 0, &mut instances);
        let all = |of: fn(&Functions) -> &Vec<usize>| -> Vec<Call> {
            let calls = instances.iter().flat_map(|&(unit, begin)| {
                let functions = of(&schedule.functions[unit]).iter();
                functions.map(move |&it| (it, begin))
            });
            calls.map(|(it, begin)| schedule.call(it, begin)).collect()
        };
        // An edge may have changed what a child gives out.
        let mut compute = all(|it| &it.take);
        let look = all(|it| &it.look);
        let step = all(|it| &it.step);
        let clock = all(|it| &it.clock);
        let reset = all(|it| &it.reset);
        let feed = all(|it| &it.feed);
        for class in 0..plans[0].classes.len() {
            schedule.compute(0, 0, class, &mut compute);
        }
        let ends = (instances.iter().rev())
            .map(|&(unit, begin)| (begin, begin + plans[unit].size as usize / 8));
        let known = Known {
            programs: [compute, [&step[..], &clock[..]].concat()],
            access,
            instances: ends.collect(),
        };

        let mut memory = vec![0; plans[0].size as usize / 8];
        memory.push(1);
        let mut begins = vec![Vec::new(); plans.len()];
        let (mut flags, mut drawn, mut registers) = (Vec::new(), Vec::new(), Vec::new());
        let mut carried = Vec::new();
        for &(unit, begin) in &instances {
            let plan = &plans[unit];
            plan.begin(&mut memory[begin..]);
            begins[unit].push(begin);
            flags.push((begin, plan.flags));
            carried.extend(plan.carried().map(|(at, words)| (begin + at, words)));
            drawn.extend(
                plan.drawn()
                    .map(|(at, width, is_zero)| (begin + at, width, is_zero)),
            );
            registers.extend(plan.unit.registers().map(|it| {
                let width = plan.unit.states[it.index()].width;
                (begin + plan.states[it.index()] as usize / 8, width)
            }));
        }
        let top = &plans[0];
        Ok(Machine {
            memory,
            states: top.states.iter().map(|&at| at as usize / 8).collect(),
            readers: top.readers.clone(),
            is_read: top.is_read.clone(),
            flags,
            drawn,
            registers,
            carried,
            outputs: (design.ports.iter())
                .map(|it| (it.value, top.place(it.value) as usize / 8))
                .collect(),
            known: Arc::new(known),
            crew: None,
            late: schedule.late(),
            look,
            step,
            reset,
            feed,
            activity: (how.records).then(|| plans.iter().map(Activity::new).collect()),
            begins,
            _code: code,
        })
    }

    /// Runs on at most so many threads, as is fastest, or on so many in an order
    /// chosen by a seed.
    pub fn threads(&mut self, most: usize, shuffled: Option<u64>) {
        let known = self.known.clone();
        self.crew = match shuffled {
            Some(seed) => Some(Crew::shuffled(known, most, seed)),
            None => (most > 1).then(|| Crew::new(known, most)),
        };
    }

    /// Whether one of `calls` says so.
    fn run(memory: &mut [u64], calls: &[Call]) -> bool {
        threads::alone(calls, memory)
    }

    /// Where the words of `output` are.
    pub fn output(&self, output: Id) -> usize {
        self.outputs[&output]
    }

    /// Whether a value is computed with `state`.
    pub fn is_read(&self, state: StateId) -> bool {
        self.is_read[state.index()]
    }

    /// The words of a state.
    pub fn held(&self, state: StateId, count: usize) -> &[u64] {
        &self.memory[self.states[state.index()]..][..count]
    }

    /// Gives a state other words, and says whether they differ.
    pub fn set(&mut self, state: StateId, words: &[u64]) -> bool {
        let held = &mut self.memory[self.states[state.index()]..][..words.len()];
        let differs = held != words;
        if differs {
            held.copy_from_slice(words);
            for &(at, bits) in &self.readers[state.index()] {
                self.memory[at as usize / 8] |= bits;
            }
        }
        differs
    }

    /// Has it go on from where another machine of the same design is, once
    /// everything is computed again.
    pub fn take_over(&mut self, from: &Machine) {
        for (&(at, words), &(there, _)) in self.carried.iter().zip(&from.carried) {
            self.memory[at..][..words].copy_from_slice(&from.memory[there..][..words]);
        }
        self.forget();
    }

    /// Has everything computed again.
    pub fn forget(&mut self) {
        for &(at, words) in &self.flags {
            self.memory[at..][..words].fill(u64::MAX);
        }
    }

    /// Computes every value that something it is made of has changed for, and
    /// says whether there may be more.
    pub fn compute(&mut self) -> bool {
        match &mut self.crew {
            Some(crew) => crew.run(0, &mut self.memory),
            None => _ = Self::run(&mut self.memory, &self.known.programs[0]),
        }
        self.late.iter().any(|&at| self.memory[at] != 0)
    }

    /// Looks at the memory for what is recorded.
    pub fn record(&mut self) {
        for (activity, begins) in self.activity.iter_mut().flatten().zip(&self.begins) {
            activity.look(&self.memory, begins);
        }
    }

    /// Whether a clock rose since this was last asked. The registers of those
    /// that did load at the next [`clock`](Self::clock).
    pub fn look(&mut self) -> bool {
        Self::run(&mut self.memory, &self.look)
    }

    /// What is no register of a clock loads, once everything is computed.
    pub fn step(&mut self) {
        Self::run(&mut self.memory, &self.step);
    }

    /// As that, and so do the registers whose clock rose.
    pub fn clock(&mut self) {
        match &mut self.crew {
            Some(crew) => crew.run(1, &mut self.memory),
            None => _ = Self::run(&mut self.memory, &self.known.programs[1]),
        }
    }

    /// Whether a register changed as its reset is active. It may drive
    /// another's.
    pub fn reset(&mut self) -> bool {
        Self::run(&mut self.memory, &self.reset)
    }

    /// Whether a loop has not settled.
    pub fn feed(&mut self) -> bool {
        Self::run(&mut self.memory, &self.feed)
    }
}
