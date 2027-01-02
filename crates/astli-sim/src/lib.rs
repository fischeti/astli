//! A simulator on the word IR, an experiment: no command names it, and it is
//! not published. `docs/sim.md` has its design.
//!
//! A [`Simulator`] runs the design below one module. The design is made one
//! graph, but for large modules that are there more than once, which are one
//! each, and those machine code in memory. It runs fastest where every
//! register loads at the rising edge of one input, unless its clock is gated
//! then; of any other design the clocks are values like others, and looked at
//! for edges. All values are two-state: what a register holds before
//! something gives it a value, and what the source does not define, as a row
//! past the end of an array, is drawn from a seed. A division by zero is 0.

mod access;
mod activity;
mod arms;
mod bench;
mod c;
mod code;
mod cut;
mod flat;
mod graph;
mod jit;
mod machine;
mod plan;
mod threads;
mod wide;

pub use bench::{End, LeftOut, Testbench, Verdict};

/// The source of the package `std`, with the semaphore and the mailbox, which
/// a design with a testbench that uses them needs as one of its files.
pub const STD: &str = include_str!("std.sv");

use std::path::Path;
use std::sync::Arc;
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};
use std::{fmt, io};

use astli_ir::{Module, ModuleId, Source};
use astli_sema::{Bit, Bits};

use activity::{Activity, ENOUGH};
use flat::Design;
use flat::Tap;
use graph::{Id, Op, StateId};
use machine::{How, Machine};
use wide::low;

const RECORDING: How = How {
    records: true,
    activity: None,
    through_c: None,
};

/// How often what feeds itself is computed again before it counts as never
/// settling.
const ROUNDS: usize = 1000;

/// How many values the instances of a module save at least where they share
/// their code. Less code is sooner compiled and stays in the cache, but where
/// there is little of it sharing only costs.
const SHARED: u64 = 20_000;

/// A design makes itself faster once it has run for so many times as long as its
/// code took to compile: what has run for long is likely to go on. `CoreMark` on
/// CVA6, 4 s, takes no longer for it, and all that follows is half as fast
/// again.
const WORTH: u32 = 5;

/// And the part of that time for which it records.
const RECORDED: u32 = 5;

/// How many cycles pass before the time is looked at again.
const LOOKED: u32 = 64;

/// A port of the design, other than its clock.
#[derive(Debug, Clone)]
pub struct Port {
    pub name: String,
    pub width: u32,
    pub input: bool,
    value: Id,
}

/// Why a design is not simulated.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Refused {
    /// The instance it is in, by its names from below the top down: empty
    /// for the top itself.
    pub path: String,
    pub why: String,
    pub source: Option<Source>,
}

impl fmt::Display for Refused {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match &*self.path {
            "" => f.write_str(&self.why),
            path => write!(f, "in `{path}`: {}", self.why),
        }
    }
}

/// Whether the design makes itself faster as it runs. Its code is compiled
/// beside it, so that it goes on meanwhile.
enum Profile {
    /// It doesn't, or has done so.
    Off,
    /// It will if it runs for long enough from its first cycle on.
    Waiting(Option<Instant>),
    /// The code that records is compiled.
    Begun(JoinHandle<Machine>),
    /// It records from then on.
    Recording(Instant),
    /// The code cut by what was recorded is compiled.
    Recorded(JoinHandle<(Machine, Vec<Activity>)>),
}

/// A design as it runs. Its inputs change while its clock is low.
pub struct Simulator {
    design: Arc<Design>,
    machine: Machine,
    profile: Profile,
    threads: usize,
    /// How long the code took to compile, and after how many cycles the time
    /// is looked at.
    took: Duration,
    cycles: u32,
    activity: Option<Vec<Activity>>,
    /// Whether the values are those of the inputs and the registers.
    is_computed: bool,
    /// And no clock has an edge that was not looked at.
    settled: bool,
    /// Whether the clocks have been looked at.
    begun: bool,
    /// Whether the inputs of the units are as the registers were before they
    /// were given other values.
    stale: bool,
}

impl Simulator {
    /// The design below `top`, one of `modules`, which are all there are by
    /// their ids, as [`Modules::each`](astli_ir::Modules::each) gives them.
    /// Its input `clock` is what [`clock`](Self::clock) raises and lowers, and
    /// is not one of its [`ports`](Self::ports). Any other clock is, and with
    /// `None` all are. Its inputs are 0, and it begins as [`start`](Self::start)
    /// with the seed 0 has it.
    pub fn new(
        modules: &[Module],
        top: ModuleId,
        clock: Option<&str>,
    ) -> Result<Simulator, Vec<Refused>> {
        Simulator::sharing(modules, top, clock, SHARED)
    }

    /// As [`new`](Self::new), but the instances of a module share their code
    /// where that saves `least` values: with 0 those of each module that is
    /// there more than once.
    pub fn sharing(
        modules: &[Module],
        top: ModuleId,
        clock: Option<&str>,
        least: u64,
    ) -> Result<Simulator, Vec<Refused>> {
        Simulator::tapped(modules, top, clock, least, &[])
    }

    fn tapped(
        modules: &[Module],
        top: ModuleId,
        clock: Option<&str>,
        least: u64,
        taps: &[Tap],
    ) -> Result<Simulator, Vec<Refused>> {
        let design = Arc::new(flat::flatten(modules, top, clock, least, taps)?);
        let begun = Instant::now();
        let machine = made(&design, How::default());
        let mut simulator = Simulator {
            design,
            machine,
            profile: Profile::Waiting(None),
            threads: 1,
            took: begun.elapsed(),
            cycles: 0,
            activity: None,
            is_computed: false,
            settled: false,
            begun: false,
            stale: false,
        };
        simulator.start(0);
        Ok(simulator)
    }

    /// Whether a long run makes itself faster, which it does if nobody says:
    /// after a while it records for a stretch which values change, and goes on
    /// with code that is compiled by that. What it computes is the same.
    pub fn profile(&mut self, is_on: bool) {
        self.profile = match is_on {
            true => Profile::Waiting(None),
            false => Profile::Off,
        };
    }

    /// On how many threads it may run, one if nobody says. It measures itself
    /// and uses them only where it is faster then. What it computes is the
    /// same.
    pub fn threads(&mut self, most: usize) {
        // More than there are processors would wait for one another.
        let all = thread::available_parallelism().map_or(1, usize::from);
        self.threads = most.min(all);
        self.machine.threads(self.threads, None);
    }

    /// Runs on so many threads even if that is slower, in one of the orders that
    /// compute the same, chosen by `seed`: to test with, until its code is
    /// another.
    pub fn shuffle(&mut self, threads: usize, seed: u64) {
        self.machine.threads(threads, Some(seed));
    }

    /// Records which values change from here on, for
    /// [`optimize`](Self::optimize). The design runs half as fast until then,
    /// so a stretch of its usual work is enough.
    pub fn record(&mut self) {
        self.profile = Profile::Off;
        self.go_on(made(&self.design, RECORDING));
    }

    /// Goes on with code that is compiled again, by what was recorded if
    /// something was: as C in the directory `through_c`, by the compiler that
    /// `CC` names or `cc`, which takes a while and runs fastest.
    ///
    /// # Errors
    ///
    /// If a file can't be written or the compiler not be run, or it fails. The
    /// design can go on as it was then.
    pub fn optimize(&mut self, through_c: Option<&Path>) -> io::Result<()> {
        self.profile = Profile::Off;
        let recorded = self.machine.activity.take();
        self.activity = recorded.or(self.activity.take());
        let how = How {
            activity: self.activity.as_deref(),
            through_c,
            ..How::default()
        };
        let machine = Machine::new(&self.design, how)?;
        self.go_on(machine);
        Ok(())
    }

    /// Whether its code is compiled by what a run of it recorded.
    pub fn is_profiled(&self) -> bool {
        self.activity.is_some()
    }

    /// Goes on from the same state with the code of `machine`.
    fn go_on(&mut self, mut machine: Machine) {
        machine.take_over(&self.machine);
        machine.threads(self.threads, None);
        self.machine = machine;
        self.settled = false;
        self.is_computed = false;
    }

    /// Makes the design faster if it is time to.
    fn adapt(&mut self) {
        self.cycles = self.cycles.wrapping_add(1);
        if !self.cycles.is_multiple_of(LOOKED) {
            return;
        }
        let worth = self.took * WORTH;
        self.profile = match std::mem::replace(&mut self.profile, Profile::Off) {
            Profile::Waiting(None) => Profile::Waiting(Some(Instant::now())),
            Profile::Waiting(Some(since)) if since.elapsed() > worth => {
                let design = self.design.clone();
                Profile::Begun(thread::spawn(move || made(&design, RECORDING)))
            }
            Profile::Begun(code) if code.is_finished() => {
                self.go_on(code.join().expect("code that compiles"));
                Profile::Recording(Instant::now())
            }
            Profile::Recording(since) if since.elapsed() > worth / RECORDED => {
                let recorded = self.machine.activity.iter().flatten();
                match recorded.map(Activity::taken).all(|it| it >= ENOUGH) {
                    true => self.compile_recorded(),
                    false => Profile::Recording(since),
                }
            }
            Profile::Recorded(code) if code.is_finished() => {
                let (machine, activity) = code.join().expect("code that compiles");
                self.go_on(machine);
                self.activity = Some(activity);
                Profile::Off
            }
            profile => profile,
        };
    }

    fn compile_recorded(&mut self) -> Profile {
        let activity = self.machine.activity.take().expect("it was recorded");
        let design = self.design.clone();
        Profile::Recorded(thread::spawn(move || {
            let how = How {
                activity: Some(&activity),
                ..How::default()
            };
            (made(&design, how), activity)
        }))
    }

    /// Gives each register, and each value that is not defined, one drawn
    /// from `seed`.
    pub fn start(&mut self, mut seed: u64) {
        // SplitMix64, which takes any seed.
        let mut next = || {
            seed = seed.wrapping_add(0x9e37_79b9_7f4a_7c15);
            let mixed = (seed ^ (seed >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
            let mixed = (mixed ^ (mixed >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
            mixed ^ (mixed >> 31)
        };
        self.begin(&mut next);
    }

    /// As [`start`](Self::start), but each of them is 0.
    pub(crate) fn start_at_zero(&mut self) {
        self.begin(&mut || 0);
    }

    fn begin(&mut self, next: &mut dyn FnMut() -> u64) {
        for &(at, width, is_zero) in &self.machine.drawn {
            for low_bit in (0..width).step_by(64) {
                let word = match is_zero {
                    true => 0,
                    false => next() & low(width - low_bit),
                };
                self.machine.memory[at + low_bit as usize / 64] = word;
            }
        }
        self.machine.forget();
        self.settled = false;
        self.is_computed = false;
        self.begun = false;
        self.stale = self.design.units.len() > 1;
    }

    /// Gives every bit of every register the value `bit`, 0 or 1.
    pub fn fill(&mut self, bit: Bit) {
        for &(at, width) in &self.machine.registers {
            let filled = Bits::filled(width, false, bit);
            let words = filled.words().expect("a bit that is 0 or 1");
            self.machine.memory[at..][..words.len()].copy_from_slice(words);
        }
        self.machine.forget();
        self.settled = false;
        self.is_computed = false;
        self.begun = false;
        self.stale = self.design.units.len() > 1;
    }

    /// Whether all its registers load at the rising edge of its clock, which
    /// is what it is fastest at. The clocks of any other are looked at each
    /// time something has changed.
    pub fn by_cycles(&self) -> bool {
        self.design.by_cycles
    }

    /// Its ports but for the clock, in the order the module declares them.
    pub fn ports(&self) -> &[Port] {
        &self.design.ports
    }

    /// Gives the input at `port` of [`ports`](Self::ports) a value of its
    /// width.
    ///
    /// # Panics
    ///
    /// If it is no input, or `value` is not as wide or holds an `x`.
    pub fn set(&mut self, port: usize, value: &Bits) {
        let port = &self.design.ports[port];
        assert!(port.input, "`{}` is an input", port.name);
        assert_eq!(port.width, value.width(), "the width of `{}`", port.name);
        let Op::State(state) = self.design.units[0].graph[port.value].op else {
            unreachable!("an input is a state");
        };
        let words = value.words().expect("a two-state value");
        self.change(state, words);
    }

    /// What the port at `port` of [`ports`](Self::ports) holds while the
    /// clock is low.
    ///
    /// # Panics
    ///
    /// If the logic never settles, as that of a ring oscillator.
    pub fn get(&mut self, port: usize) -> Bits {
        let width = self.design.ports[port].width;
        Bits::from_words(width, self.words(port))
    }

    /// As [`get`](Self::get), its words, the lowest first.
    ///
    /// # Panics
    ///
    /// As [`get`](Self::get) does.
    pub fn words(&mut self, port: usize) -> &[u64] {
        self.settle();
        self.computed(port)
    }

    /// One cycle: the clock rises, each register loads, and it falls. Without
    /// one, what the inputs have changed takes hold, as before
    /// [`get`](Self::get).
    ///
    /// # Panics
    ///
    /// As [`get`](Self::get) does.
    pub fn clock(&mut self) {
        if !matches!(self.profile, Profile::Off) {
            self.adapt();
        }
        self.settle();
        if self.design.by_cycles {
            self.load();
            // A reset that a register drives takes hold before an input
            // changes.
            match self.design.resets_across {
                true => self.compute(),
                false => self.reset(),
            }
        } else if let Some(clock) = self.design.clock {
            for level in [1, 0] {
                self.change(clock, &[level]);
                self.settle();
            }
        }
    }

    /// What a state holds, and how wide it is.
    fn held(&self, state: StateId) -> &[u64] {
        self.machine.held(state, wide::words(self.width(state)))
    }

    fn width(&self, state: StateId) -> u32 {
        self.design.units[0].states[state.index()].width
    }

    /// Gives an input a value.
    fn change(&mut self, input: StateId, words: &[u64]) {
        if self.machine.set(input, words) {
            self.settled = false;
            self.is_computed &= !self.machine.is_read(input);
        }
    }

    fn settle(&mut self) {
        if self.settled {
            return;
        }
        if self.design.by_cycles {
            self.compute();
            self.settled = true;
            return;
        }
        let mut rounds = 0;
        // The registers of one clock may be another.
        while self.edges() {
            self.load();
            rounds += 1;
            assert!(rounds < ROUNDS, "the clocks of the design do not settle");
        }
    }

    /// Computes what follows of what has changed, and says whether a clock has
    /// an edge by that, at which its registers are to [`load`](Self::load).
    fn edges(&mut self) -> bool {
        if self.settled {
            return false;
        }
        self.compute();
        // What a clock is at first is no edge.
        if !std::mem::replace(&mut self.begun, true) {
            self.machine.look();
        }
        if self.machine.look() {
            return true;
        }
        // A latch goes on giving out what it now holds, so there is nothing to
        // compute.
        self.machine.step();
        self.settled = true;
        false
    }

    /// The words of a port as they were last computed.
    fn computed(&self, port: usize) -> &[u64] {
        let port = &self.design.ports[port];
        &self.machine.memory[self.machine.output(port.value)..][..wide::words(port.width)]
    }

    /// Each register loads whose clock has an edge.
    fn load(&mut self) {
        self.machine.clock();
        self.settled = false;
        self.is_computed = false;
    }

    fn compute(&mut self) {
        if self.is_computed {
            return;
        }
        for _ in 0..ROUNDS {
            if !std::mem::take(&mut self.stale) {
                self.reset();
            }
            // A reset of a unit is an input of it, computed only then.
            let is_open = self.machine.compute()
                || self.machine.feed()
                || self.design.units.len() > 1 && self.machine.reset();
            if !is_open {
                self.is_computed = true;
                self.machine.record();
                return;
            }
        }
        panic!("the logic of the design does not settle");
    }

    fn reset(&mut self) {
        // One may drive another's, and so on, but none is taken back.
        for _ in 0..ROUNDS {
            if !self.machine.reset() {
                return;
            }
        }
        panic!("the resets of the design do not settle");
    }
}

/// A machine that needs no compiler.
fn made(design: &Design, how: How) -> Machine {
    Machine::new(design, how).expect("no file is read or written")
}
