//! `astli test` subcommand.
//!
//! A test is a module of the package the command acts on marked
//! `(* astli_test *)`, in any of its files, dev sources included: a
//! dependency's tests are its own CI's, and so are those of a sibling the
//! package requires by `path`. Each file is read as written, every branch
//! of a conditional, since a `[top.NAME]` table's defines may decide
//! whether a test is declared at all.
//!
//! A test is run once for each point its sweeps give, named for the values
//! of its swept parameters, `tb_fifo[Depth=16,Mode=Bypass]`, or for the
//! test alone when it sweeps nothing. The values are read once the design
//! is elaborated, so the tests are elaborated even to be listed. A filter
//! selects the points whose name holds it, or with `--exact` the one it
//! names, and one matching no point of any package is an error, so that a
//! misspelt name fails CI rather than passing it. `--list` writes the
//! points selected, and fails for a file it could not read. `-G` sets a
//! parameter in every selected test that declares it, and is an error
//! where none does, or on a swept parameter, whose value a filter selects.
//!
//! Otherwise each point is a top as `build` builds one, under the
//! `[top.NAME]` table named as its test if there is one: checked once for
//! each set of defines the tables give, every design before any build,
//! then built and run in parallel, a point in a directory of its own in
//! its test's, named for the hash of its values and of what `-D` defines,
//! once under the seed its name gives or under each of several random
//! seeds from one build. A run starts in `run/<seed>/` in the point's build
//! directory, told the root of its package, and passes if the simulation
//! exits with status 0. Its output is kept as a log there, and shown for a
//! failure, with the command that repeats it. What follows `--` is passed
//! to every run after what astli gives it, as `run` passes it. `--junit`
//! writes how every run went as a JUnit report too.

use std::collections::{BTreeMap, HashSet};
use std::ffi::OsString;
use std::fmt;
use std::hash::{BuildHasher, RandomState};
use std::io::Write;
use std::num::NonZeroU32;
use std::path::PathBuf;
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use astli_package::{Root, Simulator, mark};
use usage_rs::{Args, RunWith};

use crate::analysis::{Analysis, Designs, Elaborated};
use crate::cli::{FeatureArgs, Members, SimArgs, Sources};
use crate::cmd::build::{Builder, Listed, listed_tops};
use crate::cmd::check::Found;
use crate::cmd::{self, Ctx};
use crate::discovery::Plan;
use crate::error::{Error, Result};
use crate::points;
use crate::render::{self, Out, plural};
use crate::run::Run;
use crate::sim::{Backend, Ended, Jobs, SLOW, Simulation, ended_by, shown_output, simulated};
use crate::target::Target;
use crate::term::{self, status};
use crate::tops::{Chosen, Flags, point_of};

mod junit;
mod mutate;

use junit::{Suite, Verdict, junit};

/// Build and run the tests the package marks
#[derive(Args)]
pub struct Test {
    /// Select the tests whose name holds this, or with `--exact` the one it names
    #[usage(arg, value_name = "FILTER")]
    pub filter: Option<String>,
    /// Select only the test whose whole name is the filter
    #[usage(long)]
    pub exact: bool,
    /// List the tests selected, one per line, without building them
    #[usage(long)]
    pub list: bool,
    /// Build the tests selected, and run none
    #[usage(long)]
    pub no_run: bool,
    /// Show the output of every run, not only of one that fails
    #[usage(long)]
    pub nocapture: bool,
    /// Run each test with this seed, in place of the one its name gives
    #[usage(long, value_name = "SEED")]
    pub seed: Option<u32>,
    /// Run each test under this many random seeds, in place of the one its name gives
    #[usage(long, value_name = "N")]
    pub seeds: Option<u32>,
    /// Put one small fault into the design at a time, and report those that no test notices: a preview, with astli's own simulator
    #[usage(
        long,
        conflicts("--list"),
        conflicts("--no-run"),
        conflicts("--nocapture"),
        conflicts("--junit")
    )]
    pub mutate: bool,
    /// Also write a JUnit report of the runs to this file
    #[usage(long, value_name = "PATH")]
    pub junit: Option<PathBuf>,
    #[usage(flatten)]
    pub members: Members,
    #[usage(flatten)]
    pub features: FeatureArgs,
    #[usage(flatten)]
    pub sim: SimArgs,
    /// Set a parameter as NAME=VALUE in each test that declares it, over what its [top.NAME] table sets (can be repeated)
    #[usage(short = 'G', long = "param")]
    pub param: Vec<String>,
    /// Arguments passed to every run's simulation, such as plusargs, after `--`
    #[usage(arg, value_name = "ARGS", double_dash = "required")]
    pub args: Vec<OsString>,
}

/// One build and run of a test: the test, and the value of each parameter
/// it sweeps, in declaration order. Named `tb_fifo[Depth=16,Mode=Bypass]`,
/// which is what a filter matches, or the test's name alone when it sweeps
/// nothing.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct Point {
    pub test: String,
    pub values: Vec<(String, String)>,
}

impl Point {
    /// The point `top` is.
    fn of(elaborated: &Elaborated) -> Point {
        Point {
            test: test_of(elaborated).to_string(),
            values: (elaborated.values.iter())
                .map(|(name, value)| (name.clone(), value.short()))
                .collect(),
        }
    }

    /// The seed a run of the point takes without `--seed`: one its name
    /// gives, so that a rerun is the same run. FNV-1a, since `std`'s hasher
    /// may change between builds, kept to what the simulator takes, at most
    /// `max`, and never 0.
    fn seed(&self, max: u32) -> u32 {
        let hash = (self.to_string().bytes()).fold(0x811c_9dc5_u32, |hash, byte| {
            (hash ^ u32::from(byte)).wrapping_mul(0x0100_0193)
        });
        (hash & max).max(1)
    }
}

/// The test `elaborated` is a point of.
fn test_of(elaborated: &Elaborated) -> &str {
    let name = &elaborated.top.name;
    point_of(name).unwrap_or(name)
}

impl fmt::Display for Point {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.test)?;
        if self.values.is_empty() {
            return Ok(());
        }
        let values: Vec<String> = (self.values.iter())
            .map(|(name, value)| format!("{name}={value}"))
            .collect();
        write!(f, "[{}]", values.join(","))
    }
}

/// The points one package's run selects, and once checked, what builds
/// them.
struct Selected {
    /// What the package is called, or its directory's path without a name.
    package: String,
    /// The package's root, which a run is told of.
    root: PathBuf,
    points: Vec<Point>,
    /// How long a run may take, from the package's `[test]` table.
    timeout: Option<Duration>,
    /// How many random seeds the package's `[test]` table runs each point
    /// under.
    seeds: Option<NonZeroU32>,
    /// The package's files but for its testbenches: what faults are put into.
    design: HashSet<PathBuf>,
    /// The text each test `astli_should_fail` marks passes only by failing
    /// with in its output, by the test's name.
    should_fail: BTreeMap<String, String>,
    /// What builds the points, once checked; `None` under `--list`, with
    /// no point selected, or if the check failed.
    built: Option<Built>,
    /// What `-G` sets, and whether a selected test declares each.
    flags: Flags,
}

/// What builds a package's points, and for each, in order, what its build
/// reads.
struct Built {
    builder: Builder,
    lists: Vec<Listed>,
}

/// One point to build, and run under each of its seeds.
struct Case<'a> {
    /// The point as the run shows it: with its package's name before it
    /// where the run reads several.
    shown: String,
    /// Its package's name, where the run reads several.
    named: Option<&'a str>,
    point: &'a Point,
    package: &'a Selected,
    builder: &'a Builder,
    listed: &'a Listed,
    seeds: Vec<u32>,
    /// Whether the seeds were drawn at random, and so a run's name says
    /// which it took.
    random: bool,
}

impl Case<'_> {
    /// How many runs the case makes.
    fn runs(&self) -> usize {
        self.seeds.len()
    }

    /// What the run under `seed` is shown as.
    fn run(&self, seed: u32) -> String {
        match self.random {
            true => format!("{} seed {seed}", self.shown),
            false => self.shown.clone(),
        }
    }
}

/// How a case went: why its build failed, or how each of its runs did.
enum Tested {
    Unbuilt(String),
    Built(Vec<Ran>),
}

/// How one run went.
struct Ran {
    seed: u32,
    took: Duration,
    /// Why it failed, and what it wrote, if it did; `None` if it passed or
    /// was not run.
    failed: Option<(String, Vec<u8>)>,
}

impl RunWith<Ctx<'_>> for Test {
    type Output = Result;

    fn run_with(mut self, ctx: Ctx<'_>) -> Result {
        let Ctx { out, run } = ctx;
        if self.mutate
            && let Some(other) = self.sim.sim.replace(Simulator::Astli)
            && other != Simulator::Astli
        {
            return Err(Error::failed(format!(
                "{} runs with astli's own simulator, not with {}",
                mark::code("--mutate"),
                mark::code(other.name())
            )));
        }
        if self.exact && self.filter.is_none() {
            return Err(Error::failed(format!(
                "{} takes the name of a test",
                mark::code("--exact")
            )));
        }
        match (self.seed, self.seeds) {
            (Some(_), Some(_)) => {
                return Err(Error::failed(format!(
                    "{} runs each test under one seed, and {} under several",
                    mark::code("--seed"),
                    mark::code("--seeds")
                )));
            }
            (_, Some(0)) => {
                return Err(Error::failed(format!(
                    "{} takes a number of seeds, more than none",
                    mark::code("--seeds")
                )));
            }
            _ => {}
        }

        let mut selected: Vec<Selected> = Vec::new();
        // Found once, for the first package with a test to build.
        let mut backend = None;
        let checked = cmd::members(run, &self.members, false, out, |out, target| {
            let mut unchecked = None;
            let found = self.selected(out, target, run, &mut backend, &mut unchecked);
            selected.extend(unchecked);
            selected.push(found?);
            Ok(())
        });
        if let Some(filter) = &self.filter
            && selected.iter().all(|it| it.points.is_empty())
        {
            checked?;
            let how = if self.exact { "is" } else { "is part of" };
            return Err(
                term::error(format!("no test's name {how} {}", mark::code(filter)))
                    .help(format!(
                        "{} lists every test",
                        mark::code("astli test --list")
                    ))
                    .into(),
            );
        }
        // Under `--workspace`, a parameter need only be declared in one
        // package.
        let mut flags = Flags::tests(&self.param)?;
        selected.iter().for_each(|it| flags.add(&it.flags));
        if checked.is_ok() && selected.iter().any(|it| !it.points.is_empty()) {
            flags.undeclared("no test selected")?;
        }
        let several = selected.len() > 1;
        selected.sort_by(|a, b| a.package.cmp(&b.package));

        if self.list {
            for package in &selected {
                for point in &package.points {
                    match several {
                        true => writeln!(out, "{} {point}", package.package)?,
                        false => writeln!(out, "{point}")?,
                    }
                }
            }
            return checked;
        }
        let mut cases = Vec::new();
        for package in &selected {
            let Some(Built { builder, lists }) = &package.built else {
                continue;
            };
            let max = builder.backend.max_seed();
            for (point, listed) in package.points.iter().zip(lists) {
                let count = self.seeds.and_then(NonZeroU32::new).or(package.seeds);
                let (seeds, random) = match (self.seed, count) {
                    (Some(seed), _) => (vec![seed], false),
                    (None, Some(count)) => (random_seeds(count, max), true),
                    (None, None) => (vec![point.seed(max)], false),
                };
                cases.push(Case {
                    shown: match several {
                        true => format!("{} {point}", package.package),
                        false => point.to_string(),
                    },
                    named: several.then_some(package.package.as_str()),
                    point,
                    package,
                    builder,
                    listed,
                    seeds,
                    random,
                });
            }
        }
        if cases.is_empty() {
            if checked.is_ok() {
                term::note("no module of the package is marked `astli_test`").report(run);
            }
            self.reported(&selected, &[], &[])?;
            return checked;
        }
        out.flush()?;
        if self.mutate {
            checked?;
            return mutate::mutated(&self, &cases, run);
        }
        let tested = self.tested(&cases, run)?;
        self.reported(&selected, &cases, &tested)?;

        // A point that did not build is named once, and is each of its runs
        // failed.
        let mut failures = Vec::new();
        let mut count = 0;
        for (case, tested) in cases.iter().zip(&tested) {
            match tested {
                Tested::Unbuilt(_) => {
                    failures.push(case.shown.clone());
                    count += case.runs();
                }
                Tested::Built(runs) => {
                    for ran in runs.iter().filter(|ran| ran.failed.is_some()) {
                        failures.push(case.run(ran.seed));
                        count += 1;
                    }
                }
            }
        }
        let tally = (!failures.is_empty()).then(|| {
            let names: Vec<String> = failures.iter().map(mark::name).collect();
            format!(
                "{count} of {} failed: {}",
                counted(&cases),
                names.join(", ")
            )
        });
        match (checked, tally) {
            (Ok(()), None) => Ok(()),
            (Ok(()), Some(tally)) => Err(Error::tally(tally)),
            (Err(err), tally) => {
                if let Some(tally) = tally {
                    term::tally(tally).report(run);
                }
                Err(err)
            }
        }
    }
}

impl Test {
    /// The points the package `target` chose selects, and unless the run
    /// only lists them, what builds them once every design of theirs is
    /// checked, with the simulator `backend` holds or one it finds and
    /// keeps there. If the check fails, what it selected is left in
    /// `unchecked`, so that the report can name its points.
    fn selected(
        &self,
        out: &mut Out,
        target: &Target,
        run: &Run,
        backend: &mut Option<Backend>,
        unchecked: &mut Option<Selected>,
    ) -> Result<Selected> {
        let build = self.sim.build_args()?;
        let plan = Plan::new(target, &Sources::default(), &self.features, &build, run)?;
        let Some((package, _)) = plan.packages() else {
            return Err(Error::failed("a test is a package's"));
        };
        let Root {
            package, tables, ..
        } = package;
        let mut selected = Selected {
            package: (package.manifest.name.clone())
                .unwrap_or_else(|| package.root.display().to_string()),
            root: package.root.clone(),
            points: Vec::new(),
            timeout: tables.tests.timeout,
            seeds: tables.tests.seeds,
            design: HashSet::new(),
            should_fail: BTreeMap::new(),
            built: None,
            flags: Flags::tests(&self.param)?,
        };
        if self.mutate {
            let naming = package.naming()?;
            let own = plan.units.iter().filter(|unit| unit.reported);
            let design = own.filter(|unit| !naming.dev(&unit.path));
            selected.design = design.map(|unit| unit.path.clone()).collect();
        }
        let marked = points::marked(out, &plan, run)?;
        selected.should_fail = (marked.iter())
            .filter_map(|it| Some((it.name.clone(), it.should_fail.clone()?)))
            .collect();
        let tests = points::names(marked);
        if tests.is_empty() {
            return Ok(selected);
        }
        let mut designs = Designs {
            chosen: Chosen::tests(tables, &tests),
            flags: Flags::tests(&self.param)?,
        };

        let mut points = Vec::new();
        let mut builder = None;
        let mut chosen = |plan: &Plan, analysis: &mut Analysis, flags: &mut Flags| {
            analysis.tops.retain(|top| self.selects(&Point::of(top)));
            // Found before the check, as `build` finds it, once a point is
            // to be built.
            if !self.list && builder.is_none() && !analysis.tops.is_empty() {
                let found = Builder::new(plan, &self.sim, backend, run)?;
                let max = found.backend.max_seed();
                if let Some(seed) = self.seed.filter(|it| *it > max) {
                    return Err(Error::failed(format!(
                        "{} is larger than the largest seed a simulator takes, {max}",
                        mark::code(format!("--seed {seed}"))
                    )));
                }
                builder = Some(found);
            }
            flags.check(analysis)?;
            points.extend(analysis.tops.iter().map(Point::of));
            Ok(true)
        };
        let lists = match self.list {
            // Not checked, but failing for a file that could not be read,
            // whose tests the list may lack.
            true => {
                let mut found = Found::default();
                designs.each(out, plan, run, true, true, |_, plan, analysis, flags| {
                    if chosen(&plan, analysis, flags)? && !analysis.tops.is_empty() {
                        found.add(Found::unchecked(&plan, analysis)?);
                    }
                    Ok(())
                })?;
                let read = found.report(out).and_then(|checked| checked.finish());
                Some(read.map(|()| Vec::new()))
            }
            false => Some(listed_tops(out, plan, &mut designs, run, chosen)),
        };
        selected.flags = designs.flags;
        // The points of one test stay in the order its sweeps give them.
        points.sort_by(|a, b| a.test.cmp(&b.test));
        selected.points = points;
        let lists = match lists.transpose() {
            Ok(lists) => lists,
            Err(err) => {
                *unchecked = Some(selected);
                return Err(err);
            }
        };
        let (Some(builder), Some(mut lists)) = (builder, lists.filter(|it| !it.is_empty())) else {
            return Ok(selected);
        };
        // Sorted as the points are, and the points made again from them,
        // so that each is beside what its build reads.
        lists.sort_by(|a, b| test_of(&a.elaborated).cmp(test_of(&b.elaborated)));
        selected.points = (lists.iter()).map(|it| Point::of(&it.elaborated)).collect();
        selected.built = Some(Built { builder, lists });
        Ok(selected)
    }

    /// Whether the filter selects `point`: every point without one.
    fn selects(&self, point: &Point) -> bool {
        let Some(filter) = &self.filter else {
            return true;
        };
        let name = point.to_string();
        match self.exact {
            true => name == *filter,
            false => name.contains(filter.as_str()),
        }
    }

    /// Builds every case, and unless `--no-run` runs every one that built
    /// under each of its seeds, whatever failed before it, and hands back
    /// how each case went. Builds share one pool of the run's jobs, the
    /// longest started first, and runs take one each.
    fn tested(&self, cases: &[Case], run: &Run) -> Result<Vec<Tested>> {
        let started = Instant::now();
        let pool = Jobs::new(run.args.jobs)?;
        let jobs = pool.count();
        let built = built(cases, &pool, run);
        let unbuilt = built.iter().any(|it| it.is_err());
        if self.no_run {
            if !unbuilt {
                status!(
                    "Finished",
                    "building {} in {}",
                    plural(cases.len(), "test"),
                    render::duration(started.elapsed())
                );
            }
            return Ok((built.into_iter())
                .map(|built| match built {
                    Ok(_) => Tested::Built(Vec::new()),
                    Err(why) => Tested::Unbuilt(why),
                })
                .collect());
        }

        let mut runs: Vec<(&Case, &Simulation, u32)> = Vec::new();
        warn(cases, &built, run);
        for (case, built) in cases.iter().zip(&built) {
            let Ok(simulation) = built else {
                continue;
            };
            for seed in &case.seeds {
                runs.push((case, simulation, *seed));
            }
        }
        let mut ran = parallel(
            &runs,
            jobs.min(runs.len()).max(1),
            |(case, simulation, seed)| self.ran(run, case, simulation, *seed),
        )
        .into_iter();
        let tested: Vec<Tested> = (cases.iter().zip(built))
            .map(|(case, built)| match built {
                Ok(_) => Tested::Built(ran.by_ref().take(case.runs()).collect()),
                Err(why) => Tested::Unbuilt(why),
            })
            .collect();
        let passed = tested.iter().all(|it| match it {
            Tested::Unbuilt(_) => false,
            Tested::Built(runs) => runs.iter().all(|ran| ran.failed.is_none()),
        });
        if passed {
            status!(
                "Finished",
                "{} in {}, all passed",
                counted(cases),
                render::duration(started.elapsed())
            );
        }
        Ok(tested)
    }

    /// Runs `case`, built as `simulation`, under `seed`, and says how it
    /// went: a status if it passed, an error with the command that repeats
    /// it if not, and its output if it failed or `--nocapture` asks.
    fn ran(&self, run: &Run, case: &Case, simulation: &Simulation, seed: u32) -> Ran {
        let shown = case.run(seed);
        let dir = simulation.dir.join("run").join(seed.to_string());
        let log = dir.join("output.log");
        let started = Instant::now();
        let spinner = term::spin("Running", &mark::name(&shown));
        // Without a spinner, a log says which run it waits on only once one
        // is slow, as a line for each would double a long run's.
        let slow = || {
            if !spinner.drawn() {
                status!(
                    "Running",
                    "{}, for over {}s",
                    mark::name(&shown),
                    SLOW.as_secs()
                )
            }
        };
        let mut args = case.builder.backend.run_args(&case.package.root, seed);
        args.extend(case.builder.run_args());
        args.extend(self.args.iter().cloned());
        let ended = simulated(simulation, &dir, &log, &args, case.package.timeout, slow);
        drop(spinner);
        let took = started.elapsed();
        let output = std::fs::read(&log).unwrap_or_default();
        let shown_took = render::duration(took);
        let should_fail = case.package.should_fail.get(&case.point.test);
        let held = |text: &str| String::from_utf8_lossy(&output).contains(text);
        let passed = match (&ended, should_fail) {
            (Ok(Ended::Status(status)), None) => status.success(),
            (Ok(Ended::Status(status)), Some(text)) => !status.success() && held(text),
            _ => false,
        };
        if passed {
            let how = match should_fail {
                Some(_) => ", failing as it should",
                None => "",
            };
            status!("Passed", "{} in {shown_took}{how}", mark::name(&shown));
            if self.nocapture {
                shown_output(&output);
            }
            return Ran {
                seed,
                took,
                failed: None,
            };
        }
        let why = match ended {
            Ok(Ended::Status(status)) => match should_fail {
                None => format!("{}, after {shown_took}", ended_by(status)),
                Some(text) if status.success() => format!(
                    "it passed, and should fail with {} in its output",
                    mark::code(text)
                ),
                Some(text) => format!(
                    "{}, after {shown_took}, without {} in its output",
                    ended_by(status),
                    mark::code(text)
                ),
            },
            Ok(Ended::TimedOut(after)) => {
                format!("it ran past its timeout of {}s", after.as_secs())
            }
            Err(err) => {
                let mut problem = err.problem();
                let why = mark::plain(&problem.message);
                problem.message = format!("{shown}: {}", problem.message);
                problem.report(run);
                return Ran {
                    seed,
                    took,
                    failed: Some((why, output)),
                };
            }
        };
        let repeat = self.repeat(case, seed);
        let here = std::env::current_dir().unwrap_or_default();
        let shown_log = log.strip_prefix(&here).unwrap_or(&log);
        term::error(format!("{} failed: {why}", mark::name(&shown)))
            .note(format!(
                "its output is in {}",
                mark::path(shown_log.display())
            ))
            .help(format!("{} repeats it", mark::code(repeat)))
            .report(run);
        shown_output(&output);
        Ran {
            seed,
            took,
            failed: Some((mark::plain(&why), output)),
        }
    }

    /// The command that repeats the run of `case` under `seed`, with
    /// waveforms where there are any, and then every flag of the run that
    /// decides what is built and how it runs, in the order `--help` lists
    /// them: one word for each argument, quoted where a shell needs it.
    fn repeat(&self, case: &Case, seed: u32) -> String {
        let mut words: Vec<String> = ["astli", "test", "--exact"].map(String::from).into();
        words.extend([
            case.point.to_string(),
            "--seed".to_string(),
            seed.to_string(),
        ]);
        words.extend((case.builder.backend.traces()).then(|| "--trace".to_string()));
        if case.named.is_some() || self.members.package.is_some() {
            words.extend(["-p".to_string(), case.package.package.clone()]);
        }
        words.extend(self.features.repeat_args());
        // Every repeat traces, whatever the run did.
        let untraced = SimArgs {
            trace: false,
            ..self.sim.clone()
        };
        words.extend(untraced.repeat_args());
        for param in &self.param {
            words.extend(["-G".to_string(), param.clone()]);
        }
        if !self.args.is_empty() {
            words.push("--".to_string());
            words.extend((self.args.iter()).map(|arg| arg.to_string_lossy().into_owned()));
        }
        let quoted: Vec<String> = words.iter().map(|word| quoted(word)).collect();
        quoted.join(" ")
    }

    /// Writes the JUnit report `--junit` asks for, if it does, of how each
    /// of `cases` went: a test suite for each package with a point
    /// selected, and a test case for each run. Under `--no-run` a point
    /// built is a case skipped, and one whose package's check failed is a
    /// case in error, so that the report names every point selected.
    fn reported(&self, selected: &[Selected], cases: &[Case], tested: &[Tested]) -> Result {
        let Some(path) = &self.junit else {
            return Ok(());
        };
        let mut suites = Vec::new();
        for package in selected.iter().filter(|it| !it.points.is_empty()) {
            let mut suite = Suite::new(package.package.clone());
            let ours =
                (cases.iter().zip(tested)).filter(|(case, _)| std::ptr::eq(case.package, package));
            for (case, tested) in ours {
                match tested {
                    Tested::Unbuilt(why) => {
                        suite.case(
                            &case.point.to_string(),
                            Duration::ZERO,
                            Verdict::Failed(why, b""),
                        );
                    }
                    Tested::Built(runs) if runs.is_empty() => {
                        suite.case(
                            &case.point.to_string(),
                            Duration::ZERO,
                            Verdict::Skipped("built, and not run"),
                        );
                    }
                    Tested::Built(runs) => {
                        for ran in runs {
                            let name = match case.random {
                                true => format!("{} seed {}", case.point, ran.seed),
                                false => case.point.to_string(),
                            };
                            let verdict = match &ran.failed {
                                Some((why, output)) => Verdict::Failed(why, output),
                                None => Verdict::Passed,
                            };
                            suite.case(&name, ran.took, verdict);
                        }
                    }
                }
            }
            if package.built.is_none() {
                for point in &package.points {
                    suite.case(
                        &point.to_string(),
                        Duration::ZERO,
                        Verdict::Error("its package's check failed"),
                    );
                }
            }
            suites.push(suite);
        }
        let text = junit(&suites);
        std::fs::write(path, text).map_err(|err| Error::io(path, err))
    }
}

/// `count` seeds, each different, drawn at random up to `max`, the largest
/// the simulator takes, and never 0.
fn random_seeds(count: NonZeroU32, max: u32) -> Vec<u32> {
    // Keyed at random for each run, and so a source of random numbers
    // without a dependency for them.
    let state = RandomState::new();
    let mut seeds = Vec::new();
    let mut taken = HashSet::new();
    for at in 0_u64.. {
        if seeds.len() == count.get() as usize {
            break;
        }
        let seed = ((state.hash_one(at) as u32) & max).max(1);
        if taken.insert(seed) {
            seeds.push(seed);
        }
    }
    seeds
}

/// How many runs `cases` make, called tests where each point runs once.
fn counted(cases: &[Case]) -> String {
    let runs = cases.iter().map(Case::runs).sum();
    match runs == cases.len() {
        true => plural(runs, "test"),
        false => plural(runs, "run"),
    }
}

/// `text` as a shell reads it back as one word: in single quotes unless it
/// holds only what no shell treats as special. A point's name holds `[`,
/// which zsh takes for a glob, and zsh takes a word that starts with `=`
/// for a command's path.
fn quoted(text: &str) -> String {
    let plain = |c: char| c.is_ascii_alphanumeric() || "_-./=,:+".contains(c);
    match !text.is_empty() && !text.starts_with('=') && text.chars().all(plain) {
        true => text.to_string(),
        false => format!("'{}'", text.replace('\'', r"'\''")),
    }
}

/// Builds each of `cases`, and reports why one does not, which is then also
/// what it gives for it.
fn built(cases: &[Case], pool: &Jobs, run: &Run) -> Vec<std::result::Result<Simulation, String>> {
    // The last build to finish would otherwise be a long one that
    // started late, on a machine the rest left idle.
    let mut order: Vec<usize> = (0..cases.len()).collect();
    let estimates: Vec<_> = (cases.iter())
        .map(|case| case.builder.estimate(case.listed))
        .collect();
    order.sort_by(|a, b| estimates[*b].cmp(&estimates[*a]));
    let built = parallel(&order, pool.count().min(cases.len()), |at| {
        let case = &cases[*at];
        case.builder
            .build(case.listed, case.named, pool, run)
            .map_err(|err| {
                let mut problem = err.problem();
                let why = mark::plain(&problem.message);
                problem.message = format!("{}: {}", case.shown, problem.message);
                problem.report(run);
                why
            })
    });
    let mut built: Vec<_> = order.into_iter().zip(built).collect();
    built.sort_by_key(|(at, _)| *at);
    built.into_iter().map(|(_, built)| built).collect()
}

/// Warns of what the simulator does not run of each test.
fn warn(cases: &[Case], built: &[std::result::Result<Simulation, String>], run: &Run) {
    let mut warned = HashSet::new();
    for (case, built) in cases.iter().zip(built) {
        // The points of a test lack the same.
        let test = match case.named {
            Some(package) => format!("{package} {}", case.point.test),
            None => case.point.test.clone(),
        };
        if let Ok(simulation) = built
            && !warned.contains(&test)
        {
            simulation.warn(&test, run);
            warned.insert(test);
        }
    }
}

/// `work` on each of `items` on `workers` threads, each taking the next
/// item as it finishes one, and what it gave for each, in order.
fn parallel<T: Sync, R: Send>(
    items: &[T],
    workers: usize,
    work: impl Fn(&T) -> R + Sync,
) -> Vec<R> {
    let next = AtomicUsize::new(0);
    let done: Mutex<Vec<Option<R>>> = Mutex::new((0..items.len()).map(|_| None).collect());
    std::thread::scope(|scope| {
        for _ in 0..workers.max(1) {
            scope.spawn(|| {
                loop {
                    let at = next.fetch_add(1, Ordering::Relaxed);
                    let Some(item) = items.get(at) else {
                        break;
                    };
                    let result = work(item);
                    done.lock().unwrap_or_else(|it| it.into_inner())[at] = Some(result);
                }
            });
        }
    });
    (done
        .into_inner()
        .unwrap_or_else(|it| it.into_inner())
        .into_iter())
    .map(|it| it.expect("every item is worked on"))
    .collect()
}
