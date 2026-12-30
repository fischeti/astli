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

use rustc_hash::FxHashMap;

use crate::activity::Activity;
use crate::code::Task;
use crate::flat::Design;
use crate::graph::{Id, StateId};
use crate::plan::{Flags, Plan};
use crate::{c, jit};

/// What each function is: it is given the memory, and says whether it
/// changed a state that others are computed from.
pub type Function = unsafe extern "C" fn(*mut u64) -> u64;

pub struct Machine {
    /// Never resized: some of its words point to others.
    pub memory: Vec<u64>,
    /// Where each state is.
    pub states: Vec<usize>,
    /// The flags of the parts that read each state.
    readers: Vec<Flags>,
    is_read: Vec<bool>,
    /// How many words of flags the memory begins with.
    flags: usize,
    /// Where what is drawn from a seed is, and how many bits: what each
    /// register holds at first, and each value that is not defined.
    pub drawn: Vec<(usize, u32)>,
    /// Where each output is.
    outputs: FxHashMap<Id, usize>,
    /// Makes every value.
    compute: Vec<Function>,
    /// Finds which clocks rose, and whether one did.
    look: Function,
    /// Gives the registers without a clock what they hold next.
    step: Vec<Function>,
    /// As that, those whose clock rose.
    clock: Vec<Function>,
    /// Gives the registers of each reset that is active its value.
    reset: Function,
    /// Gives each loop what it feeds itself with.
    feed: Function,
    pub activity: Option<Activity>,
    /// What the functions are in, for as long as they may run.
    _code: Box<dyn Any>,
}

/// The functions of some tasks, in their order, and what they are in.
pub type Compiled = (Vec<Function>, Box<dyn Any>);

/// How a machine is made.
#[derive(Clone, Copy)]
pub enum How<'a> {
    /// Soon.
    Fast,
    /// As that, but it records which values change.
    Recording,
    /// Through C in a directory, by what was recorded.
    Optimized(&'a Path, Option<&'a Activity>),
}

impl Machine {
    pub fn new(design: &Design, how: How) -> io::Result<Machine> {
        let (activity, dir) = match how {
            How::Fast | How::Recording => (None, None),
            How::Optimized(dir, activity) => (activity, Some(dir)),
        };
        let is_recorded = matches!(how, How::Recording);
        let plan = Plan::new(design, activity, is_recorded);
        let mut tasks: Vec<Task> = (0..plan.functions.len()).map(Task::Compute).collect();
        tasks.push(Task::Look);
        let copied = plan.loaded.iter().map(|it| (it.clock, Task::Copy(it)));
        let loaded = plan.registers.iter().map(|it| (it.clock, Task::Load(it)));
        let mut loads: Vec<_> = copied.chain(loaded).collect();
        loads.sort_by_key(|it| it.0.is_some());
        let steps = loads.partition_point(|it| it.0.is_none());
        tasks.extend(loads.into_iter().map(|it| it.1));
        // Those active at the edge, which it may end.
        tasks.extend([Task::HoldAtEdge, Task::Hold, Task::Feed]);
        let (mut functions, code) = match dir {
            None => jit::compile(&plan, &tasks),
            Some(dir) => c::compile(&plan, &tasks, dir)?,
        };
        let [reset, feed] = [functions.len() - 2, functions.len() - 1].map(|at| functions[at]);
        functions.truncate(functions.len() - 2);
        let clock = functions.split_off(plan.functions.len() + 1 + steps);
        let step = functions.split_off(plan.functions.len() + 1);
        let look = functions.pop().expect("one more than computes");
        Ok(Machine {
            memory: plan.memory(),
            states: plan.states.iter().map(|&at| at as usize / 8).collect(),
            flags: plan.flags,
            drawn: plan.drawn().collect(),
            outputs: (design.ports.iter())
                .map(|it| (it.value, plan.place(it.value) as usize / 8))
                .collect(),
            compute: functions,
            look,
            step,
            clock,
            reset,
            feed,
            activity: is_recorded.then(|| Activity::new(&plan)),
            readers: plan.readers,
            is_read: plan.is_read,
            _code: code,
        })
    }

    fn run(&mut self, function: Function) -> bool {
        // SAFETY: the code reads and writes the words the plan laid out,
        // which are all in `memory`.
        unsafe { function(self.memory.as_mut_ptr()) != 0 }
    }

    /// Where the words of `output` are.
    pub fn output(&self, output: Id) -> usize {
        self.outputs[&output]
    }

    /// Whether a value is computed with `state`.
    pub fn is_read(&self, state: StateId) -> bool {
        self.is_read[state.index()]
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

    /// Has everything computed again.
    pub fn forget(&mut self) {
        self.memory[..self.flags].fill(u64::MAX);
    }

    /// Computes every value that something it is made of has changed for.
    pub fn compute(&mut self) {
        for at in 0..self.compute.len() {
            self.run(self.compute[at]);
        }
    }

    /// Whether a clock rose since this was last asked. The registers of those
    /// that did load at the next [`clock`](Self::clock).
    pub fn look(&mut self) -> bool {
        self.run(self.look)
    }

    /// What is no register of a clock loads, once everything is computed.
    pub fn step(&mut self) {
        for at in 0..self.step.len() {
            self.run(self.step[at]);
        }
    }

    /// As that, and so do the registers whose clock rose.
    pub fn clock(&mut self) {
        self.step();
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
