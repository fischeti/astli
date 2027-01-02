//! `astli diff` subcommand.
//!
//! Elaborates two versions of a design and tells what differs in the
//! hardware that they describe, module by module. A version is a directory
//! or a revision of the git repository the current directory is in, and is
//! read as `astli elab` reads it when run there.

use std::collections::{BTreeMap, HashMap};
use std::fmt::Write as _;
use std::io::Write as _;
use std::path::{Path, PathBuf};

use astli_ir::{Change, Compared, Kind, Modules, Source, Version, diff};
use astli_sema::{Built, FileId};
use astli_text::Origins;
use usage_rs::{Args, RunWith};

use crate::analysis::{self, Analysis};
use crate::cli::{BuildArgs, FeatureArgs, PackageArg, Sources, UnitArgs};
use crate::cmd::{self, Ctx};
use crate::discovery::{Plan, Whose};
use crate::error::{Error, Result};
use crate::git::git;
use crate::render::{self, Out, Report, any_index, plural};
use crate::run::Run;
use crate::term;
use crate::tops::{Chosen, Flags};

const PREVIEW: &str = "`astli diff` is a preview: what it writes may change in any release";

/// How many notes of one line are written.
const NOTES: usize = 3;

/// Show what differs in the hardware that two versions of a design describe (preview)
#[derive(Args)]
#[usage(after_help = "A preview: what it writes may change in any release.")]
pub struct Diff {
    /// The old version: a git revision, or a directory
    #[usage(arg, value_name = "OLD")]
    pub old: String,
    /// The new version [default: the current directory]
    #[usage(arg, value_name = "NEW")]
    pub new: Option<String>,
    /// Filelist (.f) with paths relative to where the version is
    #[usage(short = 'f', long = "filelist")]
    pub filelist: Vec<PathBuf>,
    /// Filelist (.f) with paths relative to the filelist itself
    #[usage(short = 'F', long = "filelist-relative", value_name = "FILELIST")]
    pub relative: Vec<PathBuf>,
    #[usage(flatten)]
    pub unit: UnitArgs,
    #[usage(flatten)]
    pub package: PackageArg,
    #[usage(flatten)]
    pub features: FeatureArgs,
    /// Elaborate from the specified root module, package or [top.NAME] table (can be repeated)
    #[usage(long)]
    pub top: Vec<String>,
    /// Set a parameter as NAME=VALUE in each top that declares it, over what its [top.NAME] table sets (can be repeated)
    #[usage(short = 'G', long = "param")]
    pub param: Vec<String>,
    #[usage(flatten)]
    pub build: BuildArgs,
}

impl RunWith<Ctx<'_>> for Diff {
    type Output = Result;

    fn run_with(self, ctx: Ctx<'_>) -> Result {
        let Ctx { out, run } = ctx;
        term::note(PREVIEW).report(run);
        let here = std::env::current_dir().map_err(|err| Error::io(".", err))?;
        let checkouts = [
            Checkout::new(&here, &self.old, "old")?,
            Checkout::new(&here, self.new.as_deref().unwrap_or("."), "new")?,
        ];
        let mut read = |at: &Checkout| {
            std::env::set_current_dir(&at.dir).map_err(|err| Error::io(&at.dir, err))?;
            let analysis = self.analysis(out, run);
            std::env::set_current_dir(&here).map_err(|err| Error::io(&here, err))?;
            analysis
        };
        let (old, new) = (read(&checkouts[0])?, read(&checkouts[1])?);
        let built = [&old, &new].map(|it| Built::new(&it.elaboration, &it.bodies()));
        let modules = [
            Modules::new(&old.elaboration, &built[0]),
            Modules::new(&new.elaboration, &built[1]),
        ];
        let places = [
            Places::new(&old, &checkouts[0].dir),
            Places::new(&new, &checkouts[1].dir),
        ];
        let text = |at: usize| {
            let places = &places[at];
            move |it: &Source| places.text(it)
        };
        let text = [text(0), text(1)];
        let tops = modules[0].tops().into_iter().zip(modules[1].tops());
        let compared = diff(
            &Version::new(&modules[0], &text[0]),
            &Version::new(&modules[1], &text[1]),
            tops.collect(),
        );
        out.write_all(written(&compared, &modules, &places).as_bytes())
            .map_err(Error::Output)?;
        match compared.iter().all(|it| it.changes.is_empty()) {
            true => Ok(()),
            false => Err(Error::Silent),
        }
    }
}

/// What differs, each module that does under its name. Those of one definition
/// that differ alike, as for other parameters, are written once.
fn written(compared: &[Compared], modules: &[Modules; 2], places: &[Places; 2]) -> String {
    let mut found: Vec<(String, String, &str, usize)> = Vec::new();
    let mut of_text: HashMap<(String, String), usize> = HashMap::new();
    let (mut changed, mut rewritten) = (0, 0);
    for it in compared.iter().filter(|it| !it.changes.is_empty()) {
        match it.changes.iter().all(|it| it.kind == Kind::Rewritten) {
            true => rewritten += 1,
            false => changed += 1,
        }
        let [was, mut name] = [(&modules[0], it.old), (&modules[1], it.new)].map(|(of, id)| {
            let design = of.elaboration().design();
            design.symbol(of.definition(id)).name.text.to_string()
        });
        if was != name {
            write!(name, ", was {was}").expect("writing to a string");
        }
        let text = lines(&it.changes, places);
        let at = *(of_text.entry((name.clone(), text.clone()))).or_insert(found.len());
        match found.get_mut(at) {
            Some(known) => known.3 += 1,
            None => found.push((name, text, modules[1].path(it.new), 1)),
        }
    }
    let mut written = String::new();
    for (name, text, path, count) in found {
        let more = match count {
            1 => String::new(),
            _ => format!(" and {}", plural(count - 1, "more place")),
        };
        writeln!(written, "{name} at {path}{more}\n{text}").expect("writing to a string");
    }
    let all = plural(compared.len(), "module");
    let last = match (changed, rewritten) {
        (0, 0) => format!("the same hardware in {all}"),
        (_, 0) => format!("{changed} of {all} changed"),
        (_, _) => format!(
            "{changed} of {all} changed, {rewritten} written differently with no difference found"
        ),
    };
    written + &last + "\n"
}

/// A line for each of `changes`, and one for those that differ in an index
/// alone.
fn lines(changes: &[Change], [old, new]: &[Places; 2]) -> String {
    let mut alike: BTreeMap<(usize, String), usize> = BTreeMap::new();
    let mut first: HashMap<String, usize> = HashMap::new();
    for (at, change) in changes.iter().enumerate() {
        let key = any_index(&format!(
            "{:?}",
            (change.kind, change.what, &change.name, &change.notes)
        ));
        let at = *first.entry(key.clone()).or_insert(at);
        *alike.entry((at, key)).or_default() += 1;
    }
    let mut lines = String::new();
    for ((at, _), count) in alike {
        let change = &changes[at];
        let mark = match change.kind {
            Kind::Added => '+',
            Kind::Removed => '-',
            Kind::Changed => '~',
            Kind::Rewritten => '?',
        };
        let name = match count {
            1 => change.name.clone(),
            _ => format!("{} x{count}", any_index(&change.name)),
        };
        let mut notes = change.notes.clone();
        if notes.len() > NOTES {
            let more = notes.split_off(NOTES).len();
            notes.push(format!("{more} more"));
        }
        if change.kind == Kind::Rewritten {
            notes.push("written differently, no difference found".to_string());
        }
        let notes = match notes.is_empty() {
            true => String::new(),
            false => format!(": {}", notes.join("; ")),
        };
        let place = [(old, change.old), (new, change.new)]
            .map(|(places, source)| source.map(|it| places.place(&it)));
        let place = match place {
            [Some(a), Some(b)] if a == b => format!("  [{}:{}]", a.0, a.1),
            [Some(a), Some(b)] if a.0 == b.0 => format!("  [{}:{} -> {}]", a.0, a.1, b.1),
            [Some(a), Some(b)] => format!("  [{}:{} -> {}:{}]", a.0, a.1, b.0, b.1),
            [Some(it), None] | [None, Some(it)] => format!("  [{}:{}]", it.0, it.1),
            [None, None] => String::new(),
        };
        writeln!(lines, "  {mark} {} {name}{notes}{place}", change.what)
            .expect("writing to a string");
    }
    lines
}

/// Where a version is, in a directory that is deleted again if it was made
/// for that.
struct Checkout {
    dir: PathBuf,
    made: Option<PathBuf>,
}

impl Checkout {
    fn new(here: &Path, version: &str, which: &str) -> Result<Checkout> {
        let dir = here.join(version);
        if dir.is_dir() {
            return Ok(Checkout { dir, made: None });
        }
        let commit = git(
            here,
            [
                "rev-parse",
                "--verify",
                "--quiet",
                &format!("{version}^{{commit}}"),
            ],
        )
        .map_err(|_| {
            Error::failed(format!(
                "`{version}` is no directory, and no revision of a git repository here"
            ))
        })?;
        let root = git(here, ["rev-parse", "--show-toplevel"])?;
        let within = git(here, ["rev-parse", "--show-prefix"])?;
        let made = std::env::temp_dir().join(format!("astli-diff-{}-{which}", std::process::id()));
        let checkout = Checkout {
            dir: made.join(within),
            made: Some(made.clone()),
        };
        let to = made.display().to_string();
        git(
            here,
            ["clone", "--quiet", "--shared", "--no-checkout", &root, &to],
        )?;
        git(&made, ["checkout", "--quiet", "--detach", &commit])?;
        Ok(checkout)
    }
}

impl Drop for Checkout {
    fn drop(&mut self) {
        if let Some(made) = &self.made {
            let _ = std::fs::remove_dir_all(made);
        }
    }
}

impl Diff {
    fn analysis(&self, out: &mut Out, run: &Run) -> Result<Analysis> {
        let sources = Sources {
            files: Vec::new(),
            filelist: self.filelist.clone(),
            relative: self.relative.clone(),
        };
        let one_unit = self.unit.one(&sources)?;
        let target = cmd::choose(self.package.package.as_deref(), sources.named())?;
        let mut plan = Plan::new(&target, &sources, &self.features, &self.build, run)?;
        plan.one_unit = one_unit;
        let tops = Chosen::of(&plan, &self.top)?;
        if tops.tops.is_empty() {
            return Err(Error::failed("name a top to elaborate from with --top"));
        }
        let mut flags = Flags::new(&self.param, std::slice::from_ref(&tops), true)?;
        plan = plan.for_tops(&tops, run)?;
        plan.define(&tops);
        let mut analysis = Analysis::new(out, &mut plan, &tops, &flags, run, false)?;
        flags.check(&analysis)?;
        // What a file with an error holds may be less than what is written in
        // it, and would differ for that.
        let (origins, parsed) = (&analysis.origins, &mut analysis.parsed);
        let reported = (plan.shown(None, Whose::Own).into_iter())
            .map(|unit| (&*origins[unit], std::mem::take(&mut parsed[unit])))
            .collect();
        let rendered = render::reports(reported, |(origins, found)| Report::of(origins, &found))?;
        analysis::write(out, rendered)?.finish_with(analysis.unread)?;
        Ok(analysis)
    }
}

/// Where the sources of a version are written.
struct Places<'a> {
    origins: HashMap<FileId, &'a Origins>,
    /// Where the version is, as paths may begin.
    dirs: [PathBuf; 2],
}

impl<'a> Places<'a> {
    fn new(analysis: &'a Analysis, dir: &Path) -> Places<'a> {
        let origins = analysis.origins.iter().map(|it| &**it);
        Places {
            origins: analysis.files.iter().copied().zip(origins).collect(),
            dirs: [dir.to_path_buf(), dir.canonicalize().unwrap_or_default()],
        }
    }

    /// The file, from where the version is, and the line of `source`.
    fn place(&self, source: &Source) -> (String, u32) {
        let origins = self.origins[&source.file];
        let at = origins.reported_at(source.span);
        let line = origins.line_col(at.src_id, at.start).line;
        let path = origins.path(at.src_id).unwrap_or(Path::new(""));
        let mut within = self.dirs.iter().filter(|it| it.is_absolute());
        let path = (within.find_map(|it| path.strip_prefix(it).ok())).unwrap_or(path);
        (path.display().to_string(), line)
    }

    fn text(&self, source: &Source) -> String {
        self.origins[&source.file].slice(source.span).to_string()
    }
}
