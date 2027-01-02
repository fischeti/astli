//! `astli build` subcommand.
//!
//! Checks the package's design from one top, as `check --top` does, and
//! stops at an error. Then the simulator builds the top into the package's
//! `.astli/build`, or its workspace root's, from the files it needs in the
//! order `files` writes them, under the profile the run chooses. A build
//! made from what the last one was, by its fingerprint, is not made again.
//!
//! A caller building several tops checks once for each set of defines they
//! give, and then makes each top's list, fingerprint and build of its own.

use std::collections::HashSet;
use std::ffi::OsString;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use astli_index::{Index, Summary};

use usage_rs::{Args, RunWith};

use astli_package::{LOCAL, Package, Profile, mark};

use crate::analysis::{Analysis, Designs, Elaborated};
use crate::cli::{FeatureArgs, PackageArg, SimArgs, Sources};
use crate::cmd::check::{Found, Unsupported};
use crate::cmd::{self, Ctx, check};
use crate::discovery::Plan;
use crate::error::{Error, Result};
use crate::json;
use crate::listing::Listing;
use crate::render::Out;
use crate::run::Run;
use crate::sim::{Backend, Jobs, Simulation};
use crate::term::{self, status};
use crate::tops::{Chosen, Flags, point_of};

/// Build a top of the package with a simulator
#[derive(Args)]
pub struct Build {
    #[usage(flatten)]
    pub package: PackageArg,
    #[usage(flatten)]
    pub features: FeatureArgs,
    /// Build the specified top module, package or [top.NAME] table
    #[usage(long)]
    pub top: Option<String>,
    #[usage(flatten)]
    pub sim: SimArgs,
    /// Set a parameter of each top as NAME=VALUE, over what its [top.NAME] table sets (can be repeated)
    #[usage(short = 'G', long = "param")]
    pub param: Vec<String>,
}

impl RunWith<Ctx<'_>> for Build {
    type Output = Result;

    fn run_with(self, ctx: Ctx<'_>) -> Result {
        self.built(ctx).map(drop)
    }
}

impl Build {
    /// Builds the top, unless it is fresh, and hands back how it is run, and
    /// what the profile gives every run of it.
    pub(crate) fn built(self, ctx: Ctx<'_>) -> Result<(Simulation, Vec<OsString>)> {
        let Ctx { out, run } = ctx;
        let target = cmd::choose(self.package.package.as_deref(), false)?;
        let asked: Vec<String> = self.top.into_iter().collect();
        let build = self.sim.build_args()?;
        let plan = Plan::new(&target, &Sources::default(), &self.features, &build, run)?;
        let tops = Chosen::of(&plan, &asked)?;
        let flags = Flags::new(&self.param, std::slice::from_ref(&tops), true)?;
        if tops.tops.len() != 1 {
            return Err(term::error("no top to build")
                .help(format!(
                    "name one with {}, or add a {} table to {}",
                    mark::code("--top"),
                    mark::code("[top.NAME]"),
                    mark::path("astli.toml")
                ))
                .into());
        }
        // Found before the check, so that a missing simulator fails at once.
        let builder = Builder::new(&plan, &self.sim, &mut None, run)?;
        let mut designs = Designs {
            chosen: vec![tops],
            flags,
        };
        let checked = |_: &Plan, analysis: &mut Analysis, flags: &mut Flags| {
            flags.check(analysis).map(|()| true)
        };
        let listed = listed_tops(out, plan, &mut designs, run, checked)?;
        let listed = listed.first().expect("the top is listed");
        let simulation = builder.build(listed, None, &Jobs::new(run.args.jobs)?, run)?;
        simulation.warn(&listed.elaborated.top.name, run);
        Ok((simulation, builder.run_args().collect()))
    }
}

/// What a build of each top of the `designs` of `plan` reads, in order,
/// once every design is checked, a finding several of them meet told once.
/// Fails if any check does. Each design is given to `chosen`, with the plan
/// that defines it and the flags, to keep the tops to check and build, and
/// refuse the parameters they cannot take, before its check: one it leaves
/// no top, or says `false` of, is not checked.
pub(crate) fn listed_tops(
    out: &mut Out,
    plan: Plan,
    designs: &mut Designs,
    run: &Run,
    mut chosen: impl FnMut(&Plan, &mut Analysis, &mut Flags) -> Result<bool>,
) -> Result<Vec<Listed>> {
    let mut found = Found::default();
    let checked = designs.each(out, plan, run, true, false, |_, plan, analysis, flags| {
        if !chosen(&plan, analysis, flags)? || analysis.tops.is_empty() {
            return Ok(None);
        }
        found.add(check::found(run, &plan, analysis, Unsupported::Build)?);
        // What lists the tops, kept past the analysis.
        let index = analysis.index.take().expect("check summarizes every unit");
        Ok(Some((plan, index, std::mem::take(&mut analysis.tops))))
    })?;
    found.report(out)?.finish()?;
    let mut lists = Vec::new();
    for (plan, index, tops) in checked.into_iter().flatten() {
        // A list is what its top's module reaches under the design's
        // defines, so the points of a test read one list, warned of once.
        let mut warned = HashSet::new();
        for elaborated in tops {
            let warn = warned.insert(elaborated.top.module.clone());
            lists.push(Listed::of(run, &plan, &index, elaborated, warn)?);
        }
    }
    Ok(lists)
}

/// What builds a package's tops: the simulator, under the profile the run
/// chooses, into the package's directory of builds.
pub(crate) struct Builder {
    pub(crate) backend: Backend,
    profile_name: &'static str,
    profile: Profile,
    /// Where the workspace's builds are, or the package's outside one.
    root: PathBuf,
    /// The directory the simulator runs in: that of the manifest that wrote
    /// the profile's table for it, or else `root`.
    at: PathBuf,
    /// The files the profile's `args` name, whose bytes the build is made
    /// from as much as the design's.
    named: Vec<PathBuf>,
    /// What names the package's builds among the workspace's.
    package_dir: String,
}

impl Builder {
    /// The builder of the package `plan` discovered, with the profile,
    /// tracing and simulator `sim` asks for, which it finds unless `found`
    /// holds it from another package's builder, and leaves there.
    ///
    /// The profiles are the package's written over the workspace root's: a
    /// package chose its own, where a dependency's would change a design
    /// that never chose it, so only the package built is read.
    pub(crate) fn new(
        plan: &Plan,
        sim: &SimArgs,
        found: &mut Option<Backend>,
        run: &Run,
    ) -> Result<Builder> {
        let (Some((package, _)), Some(shared)) = (plan.packages(), plan.shared()) else {
            return Err(Error::failed("a build is of a package's top"));
        };
        let profiles = package.tables.profiles.over(&shared.tables.profiles);
        let (profile_name, mut profile) = match sim.release {
            true => ("release", profiles.release()),
            false => ("dev", profiles.dev()),
        };
        profile.trace |= sim.trace;
        let root = shared.package.root.clone();
        let simulator = sim.sim.unwrap_or(shared.tables.simulator);
        let at = (profile.dir_for(simulator)).map_or_else(|| root.clone(), Path::to_path_buf);
        let named = named(profile.args_for(simulator), &at);
        let backend = match found.take() {
            Some(backend) if backend.simulator() == simulator => backend,
            _ => Backend::find(simulator, run)?,
        };
        if profile.trace && !backend.traces() {
            term::warning("astli's own simulator writes no waveforms yet").report(run);
        }
        *found = Some(backend.clone());
        Ok(Builder {
            backend,
            profile_name,
            profile,
            root,
            at,
            named,
            package_dir: dir_name(&package.package),
        })
    }

    /// What the profile gives every run of a top this builds, before the
    /// run's own arguments.
    pub(crate) fn run_args(&self) -> impl Iterator<Item = OsString> + '_ {
        (self.profile.run_args_for(self.backend.simulator()).iter()).map(OsString::from)
    }

    /// Whether the immediate assertions are run.
    pub(crate) fn asserts(&self) -> bool {
        self.profile.assert
    }

    /// Where the top `listed` lists is built.
    fn dir(&self, listed: &Listed) -> PathBuf {
        builds_dir(&self.root)
            .join(self.backend.simulator().name())
            .join(self.profile_name)
            .join(&self.package_dir)
            .join(&listed.dir)
    }

    /// How long a build of the top `listed` lists is expected to take, to
    /// start the longest first: as long as its last one, where it was
    /// built before.
    pub(crate) fn estimate(&self, listed: &Listed) -> Estimate {
        let took = std::fs::read_to_string(self.dir(listed).join(TOOK));
        match took.ok().and_then(|it| it.trim().parse::<f64>().ok()) {
            Some(secs) => Estimate::Took(Duration::from_secs_f64(secs.max(0.0))),
            None => Estimate::Sources(
                (listed.read.iter())
                    .filter_map(|path| std::fs::metadata(path).ok())
                    .map(|it| it.len())
                    .sum(),
            ),
        }
    }

    /// Builds the top `listed` lists, unless it is fresh, on a job of
    /// `jobs` and as many more as it can take, and hands back how it is
    /// run. The top is shown after `package`, the name of its package, where
    /// a run builds the tops of several, which may each hold one of a name.
    pub(crate) fn build(
        &self,
        listed: &Listed,
        package: Option<&str>,
        jobs: &Jobs,
        run: &Run,
    ) -> Result<Simulation> {
        let Builder {
            backend,
            profile_name,
            ..
        } = self;
        let top = &listed.elaborated.top;
        astli_package::local(&self.root)?;
        let dir = self.dir(listed);
        std::fs::create_dir_all(&dir).map_err(|err| Error::io(&dir, err))?;
        let args = backend.args(listed, &dir, &self.profile);
        let fingerprint = fingerprint(backend, &args, &self.at, &self.inputs(listed), listed)?;
        let stamp = dir.join("fingerprint");
        let built = std::fs::read_to_string(&stamp).is_ok_and(|it| it == fingerprint);
        let shown = match package {
            Some(package) => mark::name(format!("{package} {}", top.name)),
            None => mark::name(&top.name),
        };
        // A build with nothing to do says nothing, as it changes nothing.
        let simulation = backend.built(dir.clone(), &top.module, args.clone())?;
        if built && simulation.is_there() {
            return Ok(simulation);
        }
        // Gone until the build succeeds, so that one stopped halfway is
        // never taken for current.
        match std::fs::remove_file(&stamp) {
            Err(err) if err.kind() != ErrorKind::NotFound => return Err(Error::io(&stamp, err)),
            _ => {}
        }
        let how = format!(
            "with {} {}, {profile_name} profile",
            backend.name(),
            mark::version(backend.version())
        );
        // Taken before it says it is building, as it may wait for one.
        let _job = jobs.take()?;
        let spinner = term::spin("Building", &format!("{shown} {how}"));
        // A log says what it waits on before the build, which may be long.
        if !spinner.drawn() {
            status!("Building", "{shown} {how}");
        }
        let started = Instant::now();
        backend.build(listed, &dir, &args, &self.at, jobs, run)?;
        drop(spinner);
        let took = started.elapsed().as_secs_f64();
        let took_file = dir.join(TOOK);
        std::fs::write(&took_file, format!("{took:.1}\n"))
            .map_err(|err| Error::io(&took_file, err))?;
        std::fs::write(&stamp, &fingerprint).map_err(|err| Error::io(&stamp, err))?;
        status!("Built", "{shown} in {took:.1}s {how}");
        backend.built(dir, &top.module, args)
    }

    /// Every file a build of the top `listed` lists reads, whose bytes it
    /// is made from as much as from its arguments: the design's files and
    /// the headers they include, then the files the profile's `args` name.
    fn inputs<'a>(&'a self, listed: &'a Listed) -> Vec<&'a Path> {
        (listed.read.iter().chain(&self.named))
            .map(PathBuf::as_path)
            .collect()
    }
}

/// The file in a build's directory that says how long its last build took,
/// in seconds.
const TOOK: &str = "took";

/// How long a build is expected to take, ordered from the shortest.
#[derive(PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Estimate {
    /// As long as its last build took.
    Took(Duration),
    /// Never built, as large as the files it reads, in bytes. A build that
    /// took long before may be fresh, or recompile little of its C++, where
    /// one never built compiles all of it, so it is taken for longer.
    Sources(u64),
}

/// Where the builds of the package rooted at `root` are, every
/// simulator's and every profile's, and in a workspace every member's.
pub(crate) fn builds_dir(root: &Path) -> PathBuf {
    root.join(LOCAL).join("build")
}

/// What a build of one top reads: the file list, and what is in it.
pub(crate) struct Listed {
    pub(crate) elaborated: Elaborated,
    /// Where it builds in the package's directory of builds: in one named
    /// for it, or a point, or a top built with `-D`, in one within that
    /// named for the hash of its values and those defines, since `[`, `=`
    /// and `,` are fragile in a simulator's makefile.
    dir: PathBuf,
    /// The file list: include directories, defines and files, in the order
    /// `files` writes them.
    pub(crate) text: Vec<u8>,
    /// Every file in the list, then every header they include, by path.
    read: Vec<PathBuf>,
}

impl Listed {
    /// What a build of `elaborated`, a top of `plan`, reads, given what
    /// `index` says of each unit, warning of what the list holds if `warn`.
    pub(crate) fn of(
        run: &Run,
        plan: &Plan,
        index: &Index,
        elaborated: Elaborated,
        warn: bool,
    ) -> Result<Listed> {
        let top = &elaborated.top;
        let kept = (index.reachable(std::slice::from_ref(&top.module)))
            .map_err(|err| Error::failed(err.to_string()))?;
        // The list `files` writes for the top, without a note on every
        // build of each stub it leaves out.
        let listing = Listing::of(plan, index, Some(kept), true);
        if warn {
            listing.misfound(run, plan, index);
        }
        let mut text = Vec::new();
        listing.write(&mut text, index)?;
        let summaries: Vec<&Summary> = listing.summaries(index).collect();
        let mut read: Vec<PathBuf> = summaries.iter().map(|it| it.path.clone()).collect();
        let mut headers: Vec<&Path> = (summaries.iter())
            .flat_map(|it| &it.includes)
            .map(|include| include.path.as_path())
            .collect();
        headers.sort();
        headers.dedup();
        read.extend(headers.into_iter().map(Path::to_path_buf));
        let test = point_of(&top.name).unwrap_or(&top.name);
        let values = Some(&top.name[test.len()..]).filter(|it| !it.is_empty());
        let mut apart = (values.into_iter())
            .chain(plan.flagged.iter().map(String::as_str))
            .map(str::as_bytes)
            .peekable();
        let mut dir = PathBuf::from(test);
        if apart.peek().is_some() {
            dir.push(json::hash(apart));
        }
        Ok(Listed {
            elaborated,
            dir,
            text,
            read,
        })
    }
}

/// What names the package's builds among a workspace's: its name, or
/// without one its directory's, since two members may each have a
/// `tb_top`.
fn dir_name(package: &Package) -> String {
    match (&package.manifest.name, package.root.file_name()) {
        (Some(name), _) => name.clone(),
        (None, Some(dir)) => dir.to_string_lossy().into_owned(),
        (None, None) => "root".to_string(),
    }
}

/// The files `args` name relative to `root`, where the simulator runs. Only
/// what exists is taken for a path, since an arg may be a flag's value; a
/// path inside a flag, such as `-CFLAGS -Isrc`, is not found.
fn named(args: &[String], root: &Path) -> Vec<PathBuf> {
    (args.iter())
        .map(|arg| root.join(arg))
        .filter(|path| path.is_file())
        .collect()
}

/// What a build is made from: astli's version and the simulator's, the
/// arguments the simulator is given, the directory `at` it reads their
/// relative paths from, and the file list it reads, and the path and bytes
/// of every file in `inputs`. A build with the fingerprint of the last one
/// has nothing to do.
fn fingerprint(
    backend: &Backend,
    args: &[OsString],
    at: &Path,
    inputs: &[&Path],
    listed: &Listed,
) -> Result<String> {
    let contents = (inputs.iter())
        .map(|path| std::fs::read(path).map_err(|err| Error::io(path, err)))
        .collect::<Result<Vec<_>>>()?;
    let mut parts: Vec<&[u8]> = vec![
        env!("CARGO_PKG_VERSION").as_bytes(),
        backend.version().as_bytes(),
        at.as_os_str().as_encoded_bytes(),
        &listed.text,
    ];
    parts.extend(args.iter().map(|arg| arg.as_encoded_bytes()));
    for (path, content) in inputs.iter().zip(&contents) {
        parts.push(path.as_os_str().as_encoded_bytes());
        parts.push(content);
    }
    Ok(json::hash(parts))
}
