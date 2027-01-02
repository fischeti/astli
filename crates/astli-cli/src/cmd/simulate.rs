//! `astli simulate` subcommand, which the help leaves out: what `run` and
//! `test` start where they simulate with astli's own simulator.
//!
//! A run is a process of its own as another simulator's is, so that it has
//! a directory and a log, can be stopped after a timeout, and ends with a
//! status. It reads the file list a build wrote, as that simulator would.

use std::cmp::Reverse;
use std::ffi::OsString;
use std::path::{Path, PathBuf};

use astli_ir::{Module, ModuleId, Modules};
use astli_package::mark;
use astli_sema::{Built, FileId};
use astli_sim::{End, LeftOut, Refused, Testbench};
use astli_text::{Code, Diagnostic, Severity};
use usage_rs::{Args, RunWith};

use crate::analysis::Analysis;
use crate::cli::{BuildArgs, FeatureArgs, Sources};
use crate::cmd::{self, Ctx};
use crate::discovery::Plan;
use crate::error::{Error, Result};
use crate::render::{Report, plural};
use crate::run::Run;
use crate::term;
use crate::tops::{Chosen, Flags};

/// What the simulator cannot run, in the source it is written in.
const NOT_SIMULATED: Code = Code("not-simulated");

/// Before the seed a run is given, among the arguments of the simulation.
pub(crate) const SEED: &str = "+astli+seed+";

/// Simulate a top of a file list (internal command)
#[derive(Args)]
pub struct Simulate {
    /// Filelist (.f) with paths relative to the filelist itself
    #[usage(short = 'F', long = "filelist-relative", value_name = "FILELIST")]
    pub filelist: PathBuf,
    /// Module to simulate
    #[usage(long)]
    pub top: String,
    /// Set a parameter of the top as NAME=VALUE (can be repeated)
    #[usage(short = 'G', long = "param")]
    pub param: Vec<String>,
    /// Leave out the immediate assertions
    #[usage(long)]
    pub no_assert: bool,
    /// Arguments of the simulation, such as plusargs, after `--`
    #[usage(arg, value_name = "ARGS")]
    pub args: Vec<OsString>,
}

impl RunWith<Ctx<'_>> for Simulate {
    type Output = Result;

    fn run_with(self, ctx: Ctx<'_>) -> Result {
        let run = ctx.run;
        let (seed, plusargs) = given(&self.args)?;
        let analysis = elaborated(&self.filelist, &self.top, &self.param, run)?;
        let mut bench = lowered(&analysis, |modules, lowered, top| {
            Testbench::new(&analysis.elaboration, modules, lowered, top, seed.into())
        })?;
        bench.plusargs(plusargs);
        if self.no_assert {
            bench.no_assertions();
        }
        let origins = analysis.origins.clone();
        bench.place(move |file, span| {
            let origins = &origins[file.index()];
            let at = origins.reported_at(span);
            let line = origins.line_col(at.src_id, at.start).line;
            match origins.path(at.src_id) {
                Some(path) => format!("{}:{line}", path.display()),
                None => line.to_string(),
            }
        });
        // A line at a time, as a run may be stopped before its end.
        let verdict = bench.run(None, &mut std::io::stdout())?;
        match &verdict.end {
            End::Failed { why, file, span } => {
                let found = Diagnostic::new(Severity::Error, NOT_SIMULATED, *span, why);
                Report::of(&analysis.origins[file.index()], &[found])?.tell()?;
            }
            End::Stopped => term::error(format!("{} ended the run", mark::code("$stop")))
                .help(format!("{} ends one that passes", mark::code("$finish")))
                .report(run),
            _ => {}
        }
        // All memory it took goes with the process.
        let is_good = verdict.is_good();
        analysis.leak();
        match is_good {
            true => Ok(()),
            false => Err(Error::Silent),
        }
    }
}

/// The seed and the plusargs that a run is given by `args`, the latter without
/// their `+`.
pub(crate) fn given(args: &[OsString]) -> Result<(u32, Vec<String>)> {
    let mut seed = 0;
    let mut plusargs = Vec::new();
    for arg in args {
        let arg = arg.to_string_lossy();
        if let Some(number) = arg.strip_prefix(SEED) {
            seed = (number.parse())
                .map_err(|_| Error::failed(format!("{} is no seed", mark::code(arg.as_ref()))))?;
        } else if let Some(plusarg) = arg.strip_prefix('+') {
            plusargs.push(plusarg.to_string());
        }
    }
    Ok((seed, plusargs))
}

/// Whether the top `name` of the file list can be simulated, and what of it a
/// run leaves out. An error is reported where the source has what it is for.
pub(crate) fn check(filelist: &Path, name: &str, params: &[String], run: &Run) -> Result<LeftOut> {
    let analysis = elaborated(filelist, name, params, run)?;
    let left_out = lowered(&analysis, |modules, lowered, top| {
        Testbench::check(&analysis.elaboration, modules, lowered, top)
    });
    analysis.leak();
    left_out
}

/// Where the package `std` is, which a build writes beside its file list.
pub(crate) fn std(filelist: &Path) -> PathBuf {
    filelist.with_file_name("std.sv")
}

/// The design below `top`. What its files report is not told: the check
/// before the build has.
pub(crate) fn elaborated(
    filelist: &Path,
    top: &str,
    params: &[String],
    run: &Run,
) -> Result<Analysis> {
    let target = cmd::choose(None, true)?;
    let sources = Sources {
        files: vec![std(filelist)],
        relative: vec![filelist.to_path_buf()],
        ..Sources::default()
    };
    let (features, build) = (FeatureArgs::default(), BuildArgs::default());
    let mut plan = Plan::new(&target, &sources, &features, &build, run)?;
    let tops = Chosen::of(&plan, &[top.to_string()])?;
    let mut flags = Flags::new(params, std::slice::from_ref(&tops), true)?;
    plan.define(&tops);
    let analysis = Analysis::new(&mut std::io::sink(), &mut plan, &tops, &flags, run, false)?;
    flags.check(&analysis)?;
    Ok(analysis)
}

/// What `make` makes of the modules that the top of `analysis` builds.
fn lowered<T>(
    analysis: &Analysis,
    make: impl FnOnce(&Modules, &[Module], ModuleId) -> std::result::Result<T, Vec<Refused>>,
) -> Result<T> {
    let built = Built::new(&analysis.elaboration, &analysis.bodies());
    let modules = Modules::new(&analysis.elaboration, &built);
    let lowered = modules.each(|module| module);
    let top = &analysis.tops[0];
    let Some(id) = modules.of_body(top.body) else {
        return Err(Error::failed(format!(
            "{} is no module",
            mark::name(&top.top.module)
        )));
    };
    make(&modules, &lowered, id).or_else(|refused| {
        let count = refused.len();
        let mut found: Vec<(FileId, Diagnostic)> = Vec::new();
        for refused in refused {
            let said = refused.to_string();
            match refused.source {
                Some(at) => found.push((
                    at.file,
                    Diagnostic::new(Severity::Error, NOT_SIMULATED, at.span, said),
                )),
                None => return Err(Error::failed(said)),
            }
        }
        found.sort_by_key(|(file, it)| {
            (file.index(), it.at.src_id, it.at.start, Reverse(it.at.end))
        });
        for of_file in found.chunk_by(|(a, _), (b, _)| a == b) {
            let file = of_file[0].0.index();
            let of_file: Vec<Diagnostic> = of_file.iter().map(|(_, it)| it.clone()).collect();
            Report::of(&analysis.origins[file], &of_file)?.tell()?;
        }
        Err(Error::failed(format!(
            "astli's simulator cannot run {}: {} of it {} missing there",
            mark::name(&top.top.name),
            plural(count, "construct"),
            if count == 1 { "is" } else { "are" },
        )))
    })
}
