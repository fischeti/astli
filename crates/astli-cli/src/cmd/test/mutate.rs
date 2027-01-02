//! `astli test --mutate`: how good the tests are, by the faults they notice.
//!
//! Each test is read once and run as it is, which also finds the faults that
//! make no difference in it. Any other is put into the design by itself, and
//! the tests it makes a difference in are run, the shortest first, until one
//! no longer passes. All of it happens in this process, so that a run costs no
//! more than the code of the changed design.

use std::cmp::Reverse;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Instant;

use astli_ir::{Module, ModuleId, Modules};
use astli_package::mark;
use astli_sema::{Built, FileId};
use astli_sim::{Change, Fault, Refused, Testbench};
use astli_text::{Code, Diagnostic, Origins};

use super::{Case, Test, parallel};
use crate::analysis::Analysis;
use crate::cmd::simulate;
use crate::error::{Error, Result};
use crate::render::{Report, duration, plural};
use crate::run::Run;
use crate::sim::{Jobs, list, settings};
use crate::term::{self, status};

/// A fault that made a difference in a test, and that none noticed.
const MISSED: Code = Code("missed-fault");
/// One that made a difference in none.
const UNEXERCISED: Code = Code("unexercised-logic");

/// A test as it is run again and again, under one seed.
struct Subject<'a> {
    case: &'a Case<'a>,
    shown: String,
    seed: u32,
    plusargs: Vec<String>,
    dir: PathBuf,
    analysis: &'a Analysis,
    modules: &'a Modules<'a>,
    lowered: &'a [Module],
    top: ModuleId,
}

/// How a run of a test went.
struct Went {
    passed: bool,
    steps: u64,
    met: Vec<bool>,
}

impl Subject<'_> {
    fn origins(&self, file: FileId) -> &Origins {
        &self.analysis.origins[file.index()]
    }

    /// Runs the test with `lowered` as its design, which finds out which of
    /// `watched` would make a difference, for `most` steps.
    fn run(
        &self,
        lowered: &[Module],
        watched: &[Fault],
        most: u64,
    ) -> std::result::Result<Went, Vec<Refused>> {
        let mut bench = Testbench::watching(
            &self.analysis.elaboration,
            self.modules,
            lowered,
            self.top,
            self.seed.into(),
            watched,
        )?;
        bench.plusargs(self.plusargs.clone());
        bench.within(self.dir.clone());
        bench.at_most(most);
        if !self.case.builder.asserts() {
            bench.no_assertions();
        }
        let should_fail = self.case.package.should_fail.get(&self.case.point.test);
        if should_fail.is_none() {
            bench.until_error();
        }
        let mut out = Vec::new();
        let verdict = bench.run(None, &mut out).expect("memory takes it");
        let passed = match should_fail {
            None => verdict.is_good(),
            Some(text) => !verdict.is_good() && String::from_utf8_lossy(&out).contains(text),
        };
        Ok(Went {
            passed,
            steps: verdict.steps,
            met: verdict.met,
        })
    }
}

/// Where a fault is written, by which the same one of two tests is known: the
/// file and the place that is reported, those of the text itself, which differ
/// in a macro, and what is changed.
type Key = (Place, Place, Change);
type Place = (PathBuf, u32, Reverse<u32>);

fn key(origins: &Origins, fault: &Fault) -> Key {
    let place = |span: astli_text::Span| {
        let path = origins.path(span.src_id).unwrap_or(Path::new(""));
        (path.to_path_buf(), span.start, Reverse(span.end))
    };
    let reported = place(origins.reported_at(fault.span));
    (reported, place(origins.spelled(fault.span)), fault.change)
}

/// One fault of the source, in each test that builds it.
#[derive(Default)]
struct Mutant {
    /// The subjects, and what it is there.
    of: Vec<(usize, Fault)>,
    /// Those among them that it makes a difference in.
    met: Vec<usize>,
}

#[derive(Clone, Copy, PartialEq)]
enum Fate {
    Noticed,
    Missed,
    Unexercised,
}

type Ended<'a> = (&'a Key, &'a Mutant, Fate);

pub(super) fn mutated(test: &Test, cases: &[Case], run: &Run) -> Result {
    let started = Instant::now();
    let pool = Jobs::new(run.args.jobs)?;
    let mut ready = Vec::new();
    let simulations = super::built(cases, &pool, run);
    super::warn(cases, &simulations, run);
    for (case, simulation) in cases.iter().zip(simulations) {
        let Ok(simulation) = simulation else {
            left_out(&case.shown, "does not build", run);
            continue;
        };
        let params: Vec<String> = settings(case.listed).collect();
        let top = &case.listed.elaborated.top.module;
        let analysis = simulate::elaborated(&list(&simulation.dir), top, &params, run)?;
        ready.push((case, simulation.dir, analysis));
    }
    let built: Vec<Built> = (ready.iter())
        .map(|(.., analysis)| Built::new(&analysis.elaboration, &analysis.bodies()))
        .collect();
    let modules: Vec<Modules> = (ready.iter().zip(&built))
        .map(|((.., analysis), built)| Modules::new(&analysis.elaboration, built))
        .collect();
    let lowered: Vec<Vec<Module>> = modules.iter().map(|it| it.each(|it| it)).collect();

    let mut subjects = Vec::new();
    for (at, (case, dir, analysis)) in ready.iter().enumerate() {
        for &seed in &case.seeds {
            let mut args = case.builder.backend.run_args(&case.package.root, seed);
            args.extend(case.builder.run_args());
            args.extend(test.args.iter().cloned());
            let (seed, plusargs) = simulate::given(&args)?;
            subjects.push(Subject {
                case,
                shown: case.run(seed),
                seed,
                plusargs,
                dir: dir.join("run").join(seed.to_string()),
                analysis,
                modules: &modules[at],
                lowered: &lowered[at],
                top: modules[at].tops()[0],
            });
        }
    }

    // Each test as it is.
    let begun: Vec<Result<_>> = parallel(&subjects, pool.count(), |subject| {
        let (keys, faults): (Vec<Key>, Vec<Fault>) = own_faults(subject)?.into_iter().unzip();
        let went = (subject.run(subject.lowered, &faults, u64::MAX)).map_err(refused)?;
        Ok((keys, faults, went))
    });
    let mut steps = Vec::new();
    let mut mutants: BTreeMap<Key, Mutant> = BTreeMap::new();
    let mut passed = 0;
    for (at, begun) in begun.into_iter().enumerate() {
        let (keys, faults, went) = begun?;
        steps.push(went.steps);
        if !went.passed {
            left_out(&subjects[at].shown, "fails without a fault", run);
            continue;
        }
        passed += 1;
        for ((key, fault), met) in keys.into_iter().zip(faults).zip(went.met) {
            let mutant = mutants.entry(key).or_default();
            if met {
                mutant.met.push(mutant.of.len());
            }
            mutant.of.push((at, fault));
        }
    }
    if passed == 0 {
        return Err(Error::failed("no test is left to run with a fault"));
    }
    let mut mutants: Vec<(Key, Mutant)> = mutants.into_iter().collect();
    for (_, Mutant { of, met }) in &mut mutants {
        met.sort_by_key(|&it| steps[of[it].0]);
    }
    // The last one to end would otherwise be a long one that began late.
    mutants.sort_by_cached_key(|(_, Mutant { of, met })| {
        Reverse(met.iter().map(|&it| steps[of[it].0]).sum::<u64>())
    });

    let spinner = term::spin("Running", "the tests with one fault at a time");
    let done = AtomicUsize::new(0);
    let fates = parallel(&mutants, pool.count(), |(_, mutant)| {
        let is_noticed = mutant.met.iter().any(|&it| {
            let (at, fault) = &mutant.of[it];
            let changed = fault.put_in(subjects[*at].lowered);
            // A run that waits for what the fault keeps from happening ends at
            // some point too.
            let went = subjects[*at].run(&changed, &[], steps[*at] * 3 + 10_000);
            // One that the simulator can't run is none to report.
            went.map_or(true, |it| !it.passed)
        });
        let done = done.fetch_add(1, Ordering::Relaxed) + 1;
        spinner.message(&format!("{done}/{}", mutants.len()));
        match is_noticed {
            true => Fate::Noticed,
            false if mutant.met.is_empty() => Fate::Unexercised,
            false => Fate::Missed,
        }
    });
    drop(spinner);
    let mut ended: Vec<Ended> = (mutants.iter().zip(&fates))
        .map(|((key, mutant), fate)| (key, mutant, *fate))
        .collect();
    ended.sort_by_key(|(key, ..)| *key);
    report(&subjects, &ended)?;
    let count = |fate| fates.iter().filter(|it| **it == fate).count();
    status!(
        "Finished",
        "{} in {}: {} noticed, {} missed, {} in logic that no test exercises",
        plural(mutants.len(), "fault"),
        duration(started.elapsed()),
        count(Fate::Noticed),
        count(Fate::Missed),
        count(Fate::Unexercised),
    );
    Ok(())
}

fn refused(why: Vec<Refused>) -> Error {
    Error::failed(why[0].to_string())
}

/// Says that the test `shown` tells nothing of a fault.
fn left_out(shown: &str, why: &str, run: &Run) {
    term::warning(format!("{} is left out: it {why}", mark::name(shown))).report(run);
}

/// The faults of the package's own files in what a test builds.
fn own_faults(subject: &Subject) -> Result<Vec<(Key, Fault)>> {
    let Subject {
        analysis, lowered, ..
    } = subject;
    let tests = lowered[subject.top.index()].definition.file;
    let wanted = |file: FileId| {
        let origins = subject.origins(file);
        let design = &subject.case.package.design;
        let mut paths = origins.files().filter_map(|it| origins.path(it));
        file != tests && paths.any(|it| design.contains(it))
    };
    let faults = Testbench::faults(
        &analysis.elaboration,
        subject.modules,
        lowered,
        subject.top,
        wanted,
    )
    .map_err(refused)?;
    let mut own: BTreeMap<Key, Fault> = BTreeMap::new();
    for fault in faults {
        let key = key(subject.origins(fault.file), &fault);
        match own.get_mut(&key) {
            Some(there) => there.join(fault),
            None => {
                own.insert(key, fault);
            }
        }
    }
    Ok(own.into_iter().collect())
}

/// Warns of those that no test noticed, which are in the order of their keys.
fn report(subjects: &[Subject], ended: &[Ended]) -> Result {
    for of_file in ended.chunk_by(|(a, ..), (b, ..)| a.0.0 == b.0.0) {
        let mut found: Vec<(&Origins, [Diagnostic; 1])> = Vec::new();
        for of_place in of_file.chunk_by(|(a, ..), (b, ..)| (&a.0, &a.1) == (&b.0, &b.1)) {
            let missed = |is| (of_place.iter()).any(|it| it.0.2 == is && it.2 == Fate::Missed);
            let is_either = missed(Change::Never) && missed(Change::Always);
            for ((.., change), mutant, fate) in of_place {
                let (code, message) = match fate {
                    Fate::Noticed => continue,
                    // Said of the other one.
                    Fate::Missed if is_either && *change == Change::Always => continue,
                    Fate::Missed if is_either && *change == Change::Never => (
                        MISSED,
                        "no test notices whether this condition holds".into(),
                    ),
                    Fate::Missed => (MISSED, missed_by_all(*change)),
                    Fate::Unexercised => (UNEXERCISED, unexercised(*change)),
                };
                let (at, fault) = &mutant.of[mutant.met.first().copied().unwrap_or(0)];
                let subject = &subjects[*at];
                let mut said = Diagnostic::warning(code, fault.span, message);
                if *fate == Fate::Missed {
                    let shown = &subject.shown;
                    said = said.note(format!(
                        "it makes a difference in `{shown}`, which passes all the same"
                    ));
                }
                found.push((subject.origins(fault.file), [said]));
            }
        }
        let sets: Vec<(&Origins, &[Diagnostic])> = found
            .iter()
            .map(|(origins, it)| (*origins, &it[..]))
            .collect();
        Report::findings(&of_file[0].0.0.0, &sets)?.tell()?;
    }
    Ok(())
}

fn missed_by_all(change: Change) -> String {
    match change {
        Change::Swapped { from, to } => {
            format!("no test notices `{to}` in place of `{from}`")
        }
        Change::Dropped(op) => format!("no test notices that `{op}` is left out"),
        Change::Never => "no test notices that this condition never holds".to_string(),
        Change::Always => "no test notices that this condition always holds".to_string(),
        Change::Unmatched => "no test notices that this label never matches".to_string(),
    }
}

fn unexercised(change: Change) -> String {
    match change {
        Change::Swapped { from, to } => {
            format!("in no test do `{from}` and `{to}` differ here")
        }
        Change::Dropped(op) => format!("no test has anything to do with this `{op}`"),
        Change::Never => "this condition holds in no test".to_string(),
        Change::Always => "this condition holds in every test, at all times".to_string(),
        Change::Unmatched => "this label matches in no test".to_string(),
    }
}
