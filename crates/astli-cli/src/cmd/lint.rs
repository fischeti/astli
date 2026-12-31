//! `astli lint` subcommand.
//!
//! The rules that read a tree read each file on its own, as written, as
//! `fmt` formats it: no include path or `+define+` reaches them. The rules
//! that read a design run only when one is on: then every file is also
//! expanded with the build and lowered, and those rules run over the design
//! all of them make. Levels come from `astli.toml`, then the file's patterns
//! in `astli.toml`, then the flags, so a run can override the project.
//!
//! What the grammar did not cover is an error with a design, as `check`
//! reports it, since expanded it is what a compiler reads. Without one it
//! is a warning: as written, a conditional that splits a construct or a
//! macro standing for syntax keeps valid code from parsing too.
//!
//! With no file named, the files are the package the current directory is
//! in: every file it holds is read on its own, and its dependencies join
//! the design, unreported. `-p` lints another package of the workspace,
//! and `--workspace` every one of them, each with its own `[lint]`.
//!
//! With `--top`, the design rules report only the files the tops reach,
//! as `check` does; the tree rules still read every file. Without it, a
//! package's `[top.NAME]` tables are its tops, and with `--tests` every
//! point of each of its tests too, as `check` takes them: the design rules
//! run once for each set of defines they give, and a finding several of
//! them meet is told once.
//!
//! With `--fix`, the files reported are first rewritten with the fixes the
//! tree rules' findings carry, and what remains is reported.
//!
//! `unused-waiver` is told here, once both passes have run over a file,
//! since a waiver of a rule waives nothing until the rule has run. With
//! `--fix`, the names it finds are removed from the file at the end, and
//! what else was found in it is moved to where it now is.

use std::collections::HashMap;
use std::io::Write;
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use astli_lint::{Config, Layer, Level, Linter, OptionKind, RULES, RuleOption, Waivers, lint};
use astli_package::mark;
use astli_parse::{NOT_PARSED, SyntaxTree};
use astli_sema::Built;
use astli_text::{Diagnostic, Edit, Origins, Reader, SourceId, apply};
use rayon::prelude::*;
use usage_rs::{Args, RunWith};

use crate::analysis::{self, Analysis, Designs};
use crate::cli::{BuildArgs, FeatureArgs, Members, Sources, UnitArgs};
use crate::cmd::{self, Ctx};
use crate::config::{Levels, LintConfig};
use crate::discovery::{Plan, Whose};
use crate::error::{Error, Result};

use crate::points;
use crate::render::{self, Report};
use crate::run::Run;
use crate::target::Target;
use crate::term;

/// Lint SystemVerilog source files for syntax issues, coding style, and common bugs
#[derive(Args)]
pub struct Lint {
    #[usage(flatten)]
    pub sources: Sources,
    #[usage(flatten)]
    pub unit: UnitArgs,
    #[usage(flatten)]
    pub members: Members,
    #[usage(flatten)]
    pub features: FeatureArgs,
    #[usage(flatten)]
    pub levels: Levels,
    /// Path to a custom configuration file instead of searching for astli.toml
    #[usage(long, value_name = "FILE")]
    pub config: Option<PathBuf>,
    /// List all available lint rules with their rule group and default severity level, and the options each takes with their defaults
    #[usage(long)]
    pub list: bool,
    /// Automatically apply safe fixes for supported lint findings in place
    #[usage(long)]
    pub fix: bool,
    /// Elaborate from the specified root module, package or [top.NAME] table for hierarchical lint rules (can be repeated)
    #[usage(long)]
    pub top: Vec<String>,
    /// Also elaborate every point of every test the package marks, for hierarchical lint rules
    #[usage(long)]
    pub tests: bool,
    /// Set a parameter as NAME=VALUE in each top that declares it, over what its [top.NAME] table sets (can be repeated)
    #[usage(short = 'G', long = "param")]
    pub param: Vec<String>,
    /// The build the rules that read a design expand each file with.
    #[usage(flatten)]
    pub build: BuildArgs,
}

impl RunWith<Ctx<'_>> for Lint {
    type Output = Result;

    fn run_with(self, ctx: Ctx<'_>) -> Result {
        let Ctx { out, run } = ctx;
        if self.list {
            return list(out);
        }
        points::asked(self.tests, self.sources.named())?;
        self.unit.one(&self.sources)?;
        cmd::members(
            run,
            &self.members,
            self.sources.named(),
            out,
            |out, target| self.once(out, target, run),
        )
    }
}

impl Lint {
    /// Lints the files named, or those of the package `target` chose.
    fn once(&self, out: &mut render::Out, target: &Target, run: &Run) -> Result {
        // Every feature's files, which the tree rules read as written, each
        // design then enabling those its tops do.
        let mut plan = Plan::new(target, &self.sources, &self.features, &self.build, run)?
            .every_feature(run)?;
        plan.one_unit = self.unit.single_unit;
        let config = LintConfig::load(run, target, self.config.as_deref(), &self.levels, &plan)?;
        // Each file's levels, which its patterns make.
        let levels: Vec<Config> = (plan.own.iter())
            .map(|path| config.for_file(path))
            .collect();
        let at: HashMap<&Path, usize> = (plan.own.iter().enumerate())
            .map(|(at, path)| (path.as_path(), at))
            .collect();
        let design = levels.iter().any(|it| it.needs(Layer::Design));
        // Only a design rule reads what the tests elaborate.
        let tests = design && self.tests;
        let mut designs = Designs::of(out, &plan, &self.top, tests, &self.param, run)?;
        // Told once every file's waivers have been judged too.
        let fixed = match self.fix {
            true => fix(&plan.own, &levels)?,
            false => vec![0; plan.own.len()],
        };

        // Without a design nothing joins what a file's tree says, so it is
        // told as soon as the file is read; with one, it waits for the
        // design's findings.
        let trees = cmd::each(out, &plan.own, run, None, |sink, path| {
            let mut read = Read::of(path, &levels[at[path]], !self.fix, design, run.reader())?;
            read.fixed = fixed[at[path]];
            if !design {
                read.unused(self.fix)?;
                for (origins, found) in std::mem::take(&mut read.found) {
                    sink.report.render(&origins, &found)?;
                }
            }
            Ok(read)
        })?;
        if !design {
            tell_fixed(trees.values.iter().map(|it| it.fixed));
            return trees.finish();
        }
        // A file that could not be read is reported once, and the design
        // is linted without it.
        plan.unread(&trees.failed_of(&plan.own));
        let unread = trees.failed;
        let mut trees = trees.values;
        let own = plan.own.clone();
        // The design is every unit, a dependency's too, each expanded with
        // its own package's build. Each file's findings are reported once,
        // what every design found in it together.
        let mut unread_units = 0;
        designs.each(out, plan, run, false, true, |_, plan, analysis, flags| {
            flags.check(analysis)?;
            self.design(&plan, &own, run, analysis, &mut trees)?;
            unread_units = analysis.unread;
            Ok(())
        })?;
        designs.flags.undeclared("no top")?;
        for read in &mut trees {
            read.unused(self.fix)?;
        }
        tell_fixed(trees.iter().map(|it| it.fixed));
        let rendered = render::reports(trees, Read::report)?;
        analysis::write(out, rendered)?.finish_with(unread + unread_units)
    }

    /// Lints `analysis`, the design `plan` holds, adding what its rules
    /// find in each file read on its own to what `trees` already found in
    /// it, each the tree of the file at its place in `own`.
    fn design(
        &self,
        plan: &Plan,
        own: &[PathBuf],
        run: &Run,
        analysis: &Analysis,
        trees: &mut [Read],
    ) -> Result {
        let tops = analysis.top_names();
        // What a compiler would not read is an error once expanded, where
        // the file as written only warns of it. The rest the expansion and
        // the parser say, the tree read on its own says too.
        let mut unparsed: Vec<Vec<Diagnostic>> = (analysis.parsed.iter())
            .map(|found| {
                (found.iter())
                    .filter(|it| it.code == NOT_PARSED)
                    .cloned()
                    .collect()
            })
            .collect();
        // With tops, the design rules judge only the files they reach: one
        // no top builds is judged at its defaults, which a root's modules
        // rarely build at. The tree rules read every file all the same.
        let reached = match &analysis.index {
            Some(index) if !tops.is_empty() => {
                Some((index.reachable(&tops)).map_err(|err| Error::failed(err.to_string()))?)
            }
            _ => None,
        };
        let elaboration = &analysis.elaboration;
        let (files, origins) = (&analysis.files, &analysis.origins);
        // Each reported unit, and where it is among the files read on their
        // own.
        let at: HashMap<&Path, usize> = (own.iter().enumerate())
            .map(|(at, path)| (path.as_path(), at))
            .collect();
        let reported: Vec<(usize, usize)> = (plan.shown(reached.as_deref(), Whose::Own))
            .into_iter()
            .filter_map(|unit| Some((unit, *at.get(plan.units[unit].path.as_path())?)))
            .collect();
        let built = (reported.iter()).any(|&(_, own)| trees[own].levels.needs(Layer::Built))
            && !tops.is_empty();
        let built = built.then(|| Built::new(elaboration, &analysis.bodies()));
        let levels = reported.iter().map(|&(_, own)| trees[own].levels);
        let linter = Linter::new(
            elaboration,
            built.as_ref(),
            &analysis.synthesized(),
            &analysis.clocks(),
            levels,
        );
        if let Some(signal) = linter.unknown_clocks().first() {
            return Err(Error::failed(format!(
                "{} names {}, which is no signal of the top",
                mark::code("[top.NAME.clocks]"),
                mark::code(signal)
            )));
        }
        let mut found: Vec<Vec<Diagnostic>> = (reported.par_iter())
            .map(|&(unit, own)| {
                let tree = &trees[own];
                linter.lint(files[unit], &origins[unit], &tree.waivers, tree.levels)
            })
            .collect();
        for (&(unit, _), found) in reported.iter().zip(&mut found) {
            found.splice(0..0, std::mem::take(&mut unparsed[unit]));
        }

        // Of a file several designs read, each tells only what none before
        // it told.
        if run.tells_once() {
            for (&(unit, _), found) in reported.iter().zip(&mut found) {
                let path = &plan.units[unit].path;
                found.retain(|diagnostic| run.first_found(path, diagnostic));
            }
        }
        for (&(unit, own), found) in reported.iter().zip(found) {
            if !found.is_empty() {
                trees[own].found.push((Arc::clone(&origins[unit]), found));
            }
        }
        Ok(())
    }
}

/// Rewrites each of `files`, at the levels `levels` holds for it, with the
/// fixes its tree rules find, as [`astli_lint::fix`] applies them, and
/// returns how many it applied in each.
fn fix(files: &[PathBuf], levels: &[Config]) -> Result<Vec<usize>> {
    (files.par_iter().zip(levels))
        .map(|(path, config)| {
            let tree = crate::session::tree(path, &astli_text::Disk)?;
            let Some((tree, fixed)) = astli_lint::fix(&tree, config) else {
                return Ok(0);
            };
            std::fs::write(path, tree.source()).map_err(|err| Error::io(path, err))?;
            Ok(fixed)
        })
        .collect()
}

/// Says how many problems `fixed`, a count for each file, holds, and in
/// how many files, if any.
fn tell_fixed(fixed: impl IntoIterator<Item = usize>) {
    let (problems, files) = (fixed.into_iter())
        .filter(|&it| it > 0)
        .fold((0, 0), |(problems, files), it| (problems + it, files + 1));
    if files > 0 {
        term::status!(
            "Fixed",
            "{} in {}",
            render::plural(problems, "problem"),
            render::plural(files, "file")
        );
    }
}

/// One file read on its own: what was found in it, each set with what
/// resolves its spans, the tree's first and then each design's; what it
/// waives for the design's rules; and its levels.
struct Read<'a> {
    path: PathBuf,
    found: Vec<(Arc<Origins>, Vec<Diagnostic>)>,
    waivers: Waivers,
    levels: &'a Config,
    /// What resolves the tree's spans, kept if it found something or has a
    /// waiver.
    origins: Option<Arc<Origins>>,
    /// Whether the parser read the tree whole, which `--fix` asks of a file.
    whole: bool,
    /// How many problems `--fix` fixed in it: what the tree rules found,
    /// then the waivers' names that waived nothing.
    fixed: usize,
}

impl<'a> Read<'a> {
    /// What the parser and the tree's rules at `levels` find in `path`, each
    /// finding with a fix saying `--fix` applies it when `offer` asks. A
    /// file the parser did not read whole is not offered it, since `--fix`
    /// leaves that file alone, and neither is a run with `--fix`, whose
    /// findings still holding a fix are those it could not apply.
    ///
    /// What the parser kept as written, which the rules did not read, is a
    /// warning, but with a `design`, whose expansion says it instead. The
    /// file is read through `reader`.
    fn of(
        path: &Path,
        levels: &'a Config,
        offer: bool,
        design: bool,
        reader: &dyn Reader,
    ) -> Result<Read<'a>> {
        let tree = crate::session::tree(path, reader)?;
        let whole = tree.diagnostics().is_empty();
        let offer = offer && whole;
        let mut found = tree.diagnostics().to_vec();
        if !design {
            found.extend(tree.unparsed());
        }
        let (waivers, invalid) = Waivers::read(&tree);
        found.extend(invalid);
        for mut diagnostic in lint(&tree, &waivers, levels) {
            if offer && !diagnostic.fix.is_empty() {
                diagnostic = diagnostic.help("`astli lint --fix` fixes this");
            }
            found.push(diagnostic);
        }
        let origins =
            (!found.is_empty() || !waivers.is_empty()).then(|| Arc::new(tree.into_origins()));
        let found = match (&origins, found.is_empty()) {
            (Some(origins), false) => vec![(Arc::clone(origins), found)],
            _ => Vec::new(),
        };
        Ok(Read {
            path: path.to_path_buf(),
            found,
            waivers,
            levels,
            origins,
            whole,
            fixed: 0,
        })
    }

    /// Adds what `unused-waiver` finds, once every pass has run over the
    /// file; with `fix`, removes those names from the file instead, if the
    /// parser read it whole and still does once they are gone, and moves
    /// what else was found in it to where it now is.
    fn unused(&mut self, fix: bool) -> Result {
        let (Some(origins), found) = (&self.origins, self.waivers.unused(self.levels)) else {
            return Ok(());
        };
        let Some(first) = found.first() else {
            return Ok(());
        };
        if fix && self.whole {
            let fixes: Vec<&[Edit]> = found.iter().map(|it| it.fix.as_slice()).collect();
            let old = origins.text(first.at.src_id).to_string();
            let (text, _) = apply(&old, &fixes);
            if SyntaxTree::parse(&self.path, text.clone())
                .diagnostics()
                .is_empty()
            {
                std::fs::write(&self.path, text).map_err(|err| Error::io(&self.path, err))?;
                self.fixed += found.len();
                // Each fix only deletes, and those of two names of one
                // string touch at most, but a whole attribute's is repeated
                // by each of its names.
                let mut removed: Vec<Range<u32>> = (found.iter())
                    .flat_map(|it| &it.fix)
                    .map(|edit| edit.at.start..edit.at.end)
                    .collect();
                removed.sort_by_key(|it| (it.start, it.end));
                removed.dedup();
                for (origins, found) in &mut self.found {
                    moved(Arc::make_mut(origins), found, &self.path, &old, &removed);
                }
                return Ok(());
            }
        }
        let help = |it: Diagnostic| match !fix && self.whole {
            true => it.help("`astli lint --fix` fixes this"),
            false => it,
        };
        let found = found.into_iter().map(help).collect();
        self.found.push((Arc::clone(origins), found));
        Ok(())
    }

    /// What was found, rendered as one list, whichever layer found it.
    fn report(self) -> Result<Report> {
        let sets: Vec<(&Origins, &[Diagnostic])> = (self.found.iter())
            .map(|(origins, found)| (&**origins, found.as_slice()))
            .collect();
        Report::findings(&self.path, &sets)
    }
}

/// Moves `found`, and the spans `origins` holds, to where they are in the
/// file at `path`, as written `old`, once `removed` is taken from it. A
/// finding that lay inside what was removed is dropped with it.
fn moved(
    origins: &mut Origins,
    found: &mut Vec<Diagnostic>,
    path: &Path,
    old: &str,
    removed: &[Range<u32>],
) {
    let files: Vec<SourceId> = (origins.files())
        .filter(|&file| origins.path(file) == Some(path) && origins.text(file) == old)
        .collect();
    for file in files {
        found.retain_mut(|diagnostic| {
            let at = origins.moved(file, removed, diagnostic.at);
            if at.start == at.end && diagnostic.at.start < diagnostic.at.end {
                return false;
            }
            diagnostic.at = at;
            let spans = (diagnostic.labels.iter_mut().map(|it| &mut it.at))
                .chain(diagnostic.fix.iter_mut().map(|it| &mut it.at));
            for span in spans {
                *span = origins.moved(file, removed, *span);
            }
            true
        });
        origins.remove(file, removed);
    }
}

/// Prints each rule's name, group and default level, and what it finds;
/// under it, each option it takes, set to its default as `astli.toml`
/// writes it, and what the option is.
fn list(out: &mut dyn Write) -> Result {
    let setting = |option: &RuleOption| {
        match option.kind {
            OptionKind::Flag => return format!("{} = {}", option.key, option.default.join("")),
            OptionKind::Marker => return format!("{} = {:?}", option.key, option.default.join("")),
            // Unset, which `astli.toml` has no value for.
            OptionKind::Choice(_) => return option.key.to_string(),
            _ => {}
        }
        let values: Vec<String> = (option.default.iter())
            .map(|value| format!("{value:?}"))
            .collect();
        format!("{} = [{}]", option.key, values.join(", "))
    };
    let wide = RULES.iter().map(|rule| rule.name.len()).max().unwrap_or(0);
    let set_wide = (RULES.iter())
        .flat_map(|rule| rule.options)
        .map(|option| setting(option).len())
        .max()
        .unwrap_or(0);
    for rule in RULES {
        let level = match rule.group.level() {
            Level::Allow => "allow",
            Level::Warn => "warn",
            Level::Deny => "deny",
        };
        writeln!(
            out,
            "{:wide$}  {:11}  {:5}  {}",
            rule.name,
            rule.group.name(),
            level,
            rule.summary
        )?;
        for option in rule.options {
            writeln!(out, "    {:set_wide$}  {}", setting(option), option.summary)?;
        }
    }
    Ok(())
}
