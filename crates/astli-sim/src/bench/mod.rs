//! Testbenches: the processes of a design that are no hardware, run beside the
//! [`Simulator`] of what is.
//!
//! The word IR says which those are: an `initial`, what has a delay in it or
//! prints, and what it is opaque for. They are translated from the typed body
//! to steps and interpreted, with all four states; the rest is compiled as
//! that of a design without a testbench, and has two.

mod code;
mod eval;
mod faults;
mod input;
mod objects;
mod randomize;
mod run;
mod translate;
mod word;

use std::borrow::Cow;
use std::io::{self, Write};
use std::path::PathBuf;

use astli_ir::{Module, ModuleId, Modules};
use astli_sema::{Bits, Elaboration, FileId, Value};
use astli_text::Span;
use rustc_hash::FxHashMap;

use crate::flat::{Written, flatten};
use crate::{Refused, SHARED, Simulator};
use code::{Code, CodeId};
pub use faults::{Change, Fault};
use run::{Link, Watch, World};
pub use translate::LeftOut;
use translate::{Program, When, translate};

/// A testbench and the design in it.
pub struct Testbench {
    simulator: Simulator,
    codes: Vec<Code>,
    world: World,
    /// Each process with the first variable of its instance: those before all
    /// others, those that are then begun, and those at the end.
    processes: [Vec<(CodeId, usize)>; 3],
    left_out: LeftOut,
    /// Which fault each bit of each of the world's watches is for, and how many
    /// faults there are.
    watched: (Vec<Vec<usize>>, usize),
}

/// How a run came to its end.
#[derive(Debug, Clone, PartialEq)]
pub enum End {
    /// By `$finish`.
    Finished,
    /// By `$stop`.
    Stopped,
    /// By `$fatal`.
    Fatal,
    /// Nothing was left to happen.
    Idle,
    /// The time or the steps that it was given are over.
    Late,
    /// astli can't go on.
    Failed {
        why: String,
        file: FileId,
        span: Span,
    },
}

#[derive(Debug, Clone, PartialEq)]
pub struct Verdict {
    pub end: End,
    /// How many errors were reported, by `$error`, `$fatal` or an assertion.
    pub errors: usize,
    /// When it ended, in seconds.
    pub time: f64,
    /// How many steps its processes took.
    pub steps: u64,
    /// Of each fault that was [watched for](Testbench::watching), whether it
    /// would have made a difference to what the design computes.
    pub met: Vec<bool>,
}

impl Verdict {
    /// Whether it ended as a testbench should, without an error. A `$stop` asks
    /// for someone to look.
    pub fn is_good(&self) -> bool {
        self.errors == 0 && matches!(self.end, End::Finished | End::Idle)
    }
}

fn translated(
    elaboration: &Elaboration,
    modules: &Modules,
    lowered: &[Module],
    top: ModuleId,
) -> Result<Program, Vec<Refused>> {
    let program = translate(elaboration, modules, lowered, top)?;
    if program.codes.is_empty() {
        return Err(vec![Refused {
            path: String::new(),
            why: "nothing in it is run: it has no `initial`".to_string(),
            source: None,
        }]);
    }
    Ok(program)
}

impl Testbench {
    /// What [`new`](Self::new) refuses, and what it leaves out, found without
    /// compiling anything.
    pub fn check(
        elaboration: &Elaboration,
        modules: &Modules,
        lowered: &[Module],
        top: ModuleId,
    ) -> Result<LeftOut, Vec<Refused>> {
        let program = translated(elaboration, modules, lowered, top)?;
        let taps: Vec<_> = program.modules.into_iter().map(|it| it.tap).collect();
        flatten(lowered, top, None, SHARED, &taps)?;
        Ok(program.left_out)
    }

    /// The testbench `top`, one of `lowered`, which are all there are of
    /// `modules` by their ids. Its random numbers are drawn from
    /// `seed`.
    pub fn new(
        elaboration: &Elaboration,
        modules: &Modules,
        lowered: &[Module],
        top: ModuleId,
        seed: u64,
    ) -> Result<Testbench, Vec<Refused>> {
        Testbench::watching(elaboration, modules, lowered, top, seed, &[])
    }

    /// The faults that can be put into the files of the design that `wanted`
    /// says yes to, in the order written. What the testbench runs itself, as a
    /// process that prints, has none.
    pub fn faults(
        elaboration: &Elaboration,
        modules: &Modules,
        lowered: &[Module],
        top: ModuleId,
        wanted: impl Fn(FileId) -> bool,
    ) -> Result<Vec<Fault>, Vec<Refused>> {
        let program = translated(elaboration, modules, lowered, top)?;
        let taps: Vec<_> = program.modules.into_iter().map(|it| it.tap).collect();
        Ok(faults::faults(elaboration.design(), lowered, &taps, wanted))
    }

    /// As [`new`](Self::new), but its run finds out which of `faults` would make
    /// a difference in it, [`Verdict::met`]: a run with any other is the same as
    /// without.
    pub fn watching(
        elaboration: &Elaboration,
        modules: &Modules,
        lowered: &[Module],
        top: ModuleId,
        seed: u64,
        faults: &[Fault],
    ) -> Result<Testbench, Vec<Refused>> {
        let Program {
            codes,
            modules,
            globals,
            far,
            classes,
            views,
            left_out,
        } = translated(elaboration, modules, lowered, top)?;
        let (mut taps, running): (Vec<_>, Vec<_>) = (modules.into_iter())
            .map(|it| (it.tap, (it.cells, it.processes)))
            .unzip();
        let mut lowered = Cow::Borrowed(lowered);
        let watched = match faults {
            [] => vec![Vec::new(); lowered.len()],
            _ => faults::watch(lowered.to_mut(), &mut taps, faults),
        };
        let lowered = &*lowered;
        let mut simulator = Simulator::tapped(lowered, top, None, SHARED, &taps)?;
        simulator.start_at_zero();
        let design = &simulator.design;
        let name = |module: ModuleId| {
            &elaboration
                .design()
                .symbol(lowered[module.index()].definition)
                .name
                .text
        };
        let mut cells = Vec::new();
        let mut bases = FxHashMap::default();
        let mut links = Vec::new();
        let (mut watches, mut watched_by) = (Vec::new(), Vec::new());
        let mut paths = Vec::new();
        let mut processes: [Vec<(CodeId, usize)>; 3] = Default::default();
        for tapped in &design.tapped {
            let base = cells.len();
            let (values, codes) = &running[tapped.module.index()];
            cells.extend(values.iter().cloned());
            if values.is_empty() {
                // Each instance begins with a variable of its own.
                cells.push(Value::Bits(Bits::from_i64(1, false, 0)));
            }
            bases.insert(&*tapped.path, base);
            paths.push((
                base,
                match &*tapped.path {
                    "" => name(top).to_string(),
                    path => format!("{}.{path}", name(top)),
                },
            ));
            let module = &lowered[tapped.module.index()];
            let tap = &taps[tapped.module.index()];
            let mut reads = &tapped.reads[..];
            let bits = &watched[tapped.module.index()];
            if let Some((&port, rest)) = reads.split_last().filter(|_| !bits.is_empty()) {
                reads = rest;
                let seen = vec![0; bits.len().div_ceil(64)];
                watches.extend(port.map(|port| Watch { port, seen }));
                watched_by.push(bits.clone());
            }
            for (&signal, &port) in tap.reads.iter().zip(reads) {
                let written = tap.writes.iter().position(|&it| it == signal);
                let (given, registers) = written.map_or((None, Vec::new()), |at| {
                    let Written { given, registers } = &tapped.writes[at];
                    let registers = registers
                        .iter()
                        .map(|&(low, state)| (low, state, simulator.width(state)));
                    (*given, registers.collect())
                });
                if port.is_none() && given.is_none() && registers.is_empty() {
                    continue;
                }
                let ty = module[signal].ty.clone();
                let width = module[signal].width().expect("it has a size");
                links.push(Link {
                    cell: base + signal.index(),
                    ty,
                    port,
                    given,
                    registers,
                    words: vec![0; width.div_ceil(64) as usize],
                    is_given: false,
                });
            }
            for &(code, when) in codes {
                let of = match when {
                    When::First => 0,
                    When::Start => 1,
                    When::End => 2,
                };
                processes[of].push((code, base));
            }
        }
        let base = cells.len();
        cells.extend(globals);
        let mut world = World::new(cells, base, links, &codes, seed);
        world.paths.extend(paths);
        world.watches = watches;
        world.objects.classes = classes;
        world.objects.views = views;
        for tapped in &design.tapped {
            let base = bases[&*tapped.path];
            for (at, far) in far.iter().enumerate() {
                if far.from != tapped.module {
                    continue;
                }
                let path = match &*tapped.path {
                    "" => far.path.to_string(),
                    path => format!("{path}.{}", far.path),
                };
                if let Some(of) = bases.get(&*path) {
                    let cell = of + far.signal.index();
                    world.far.insert((base, at as u32), cell);
                }
            }
        }
        Ok(Testbench {
            simulator,
            codes,
            world,
            processes,
            left_out,
            watched: (watched_by, faults.len()),
        })
    }

    /// What of it is not run.
    pub fn left_out(&self) -> LeftOut {
        self.left_out
    }

    /// Draws from `seed` what the source does not define: what a register holds
    /// before its reset, and what the hardware sees of an `x`. Otherwise each
    /// such bit is 0, as testbenches may need that were only ever run with
    /// four states, where an `if` on an `x` is not taken.
    pub fn undefined(&mut self, seed: u64) {
        self.simulator.start(seed);
        self.world.undefined = Some(seed);
    }

    /// Has an immediate assertion, `assert (..)`, do nothing.
    pub fn no_assertions(&mut self) {
        self.world.is_asserted = false;
    }

    /// How a message of `$error` and its like names its place in the source.
    /// Without it, only the instance is named.
    pub fn place(&mut self, place: impl Fn(FileId, Span) -> String + 'static) {
        self.world.place = Some(Box::new(place));
    }

    /// What `$test$plusargs` looks for, each without its `+`.
    pub fn plusargs(&mut self, plusargs: Vec<String>) {
        self.world.plusargs = plusargs;
    }

    /// Where it finds a file that it names by a relative path, if not where the
    /// program runs.
    pub fn within(&mut self, dir: PathBuf) {
        self.world.dir = dir;
    }

    /// Ends the run as [`End::Late`] after so many steps of its processes, which
    /// one that waits for what never happens takes at some point.
    pub fn at_most(&mut self, steps: u64) {
        self.world.most_steps = steps;
    }

    /// Ends the run as [`End::Fatal`] at the first error, if only whether there
    /// is one matters.
    pub fn until_error(&mut self) {
        self.world.is_over_at_error = true;
    }

    /// Runs it from the beginning until it ends, or for the time `until` in
    /// seconds, and writes what it prints to `out`.
    ///
    /// # Errors
    ///
    /// If `out` can't be written to.
    pub fn run(mut self, until: Option<f64>, out: &mut dyn Write) -> io::Result<Verdict> {
        let [first, start, end] = &self.processes;
        let processes = [&first[..], &start[..], &end[..]];
        let mut verdict =
            (self.world).go(&self.codes, &mut self.simulator, processes, until, out)?;
        let (watched, count) = self.watched;
        verdict.met = vec![false; count];
        for (watch, faults) in self.world.watches.iter().zip(watched) {
            for (bit, fault) in faults.into_iter().enumerate() {
                verdict.met[fault] |= watch.seen[bit / 64] >> (bit % 64) & 1 == 1;
            }
        }
        Ok(verdict)
    }
}
