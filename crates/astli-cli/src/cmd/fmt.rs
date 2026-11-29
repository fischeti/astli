//! `astli fmt` subcommand.
//!
//! Formats each file on its own and writes it back, unless `--check` or
//! `--diff` only asks; stdin goes to stdout. No include path or `+define+` reaches the
//! formatter, so the output is the same wherever it runs, and a filelist only
//! names the files. What a project sets of the layout comes from `astli.toml`
//! alone, with no flag to override it, so that every run in the project
//! writes the same.
//!
//! With no file named, it formats every SystemVerilog file the package the
//! current directory is in holds, as its walk finds them, and every one
//! below its include directories and its features': a header of another
//! extension is formatted only when named. A file `[fmt] exclude`
//! names is left alone whether it was named or found, so that a hook
//! passing every changed file honours it too. `-p` formats another package
//! of the workspace, and `--workspace` every one of them, each with its own
//! `[fmt]`.

use std::io::{self, Write};
use std::path::{Path, PathBuf};

use astli_fmt::{Options, format};
use astli_parse::SyntaxTree;
use usage_rs::{Args, RunWith};

use crate::cli::{Members, Sources};
use crate::cmd::{self, Ctx};
use crate::config;
use crate::discovery;
use crate::error::{Error, Result};
use crate::render::{self, Report};
use crate::run::Run;
use crate::target::Target;
use crate::term;

/// The name `-` gives the text it reads, in messages and diff headers.
const STDIN: &str = "<stdin>";

/// Format SystemVerilog source files in place (use `-` to format stdin to stdout)
#[derive(Args)]
pub struct Fmt {
    #[usage(flatten)]
    pub sources: Sources,
    #[usage(flatten)]
    pub members: Members,
    /// Check formatting and exit with an error if any files require changes, without modifying them
    #[usage(long)]
    pub check: bool,
    /// Display formatting diffs without modifying files on disk
    #[usage(long, conflicts("--check"))]
    pub diff: bool,
    /// Path to a custom configuration file instead of searching for astli.toml
    #[usage(long, value_name = "FILE")]
    pub config: Option<PathBuf>,
}

/// What `fmt` does with each file; the flags that select one conflict.
#[derive(Clone, Copy)]
enum Mode {
    /// To stdout, which is what writing stdin back means.
    Print,
    Check,
    Diff,
    Write,
}

impl RunWith<Ctx<'_>> for Fmt {
    type Output = Result;

    fn run_with(self, ctx: Ctx<'_>) -> Result {
        let Ctx { out, run } = ctx;
        cmd::members(
            run,
            &self.members,
            self.sources.named(),
            out,
            |out, target| self.once(out, target, run),
        )
    }
}

impl Fmt {
    /// Formats the files named, or those of the package `target` chose.
    fn once(&self, out: &mut render::Out, target: &Target, run: &Run) -> Result {
        let mode = match (self.check, self.diff) {
            (true, _) => Mode::Check,
            (_, true) => Mode::Diff,
            _ => Mode::Write,
        };

        let config = config::FmtConfig::load(target, self.config.as_deref())?;
        let options = &config.options;
        let stdin = Path::new("-");
        if self.sources.files.iter().any(|path| path == stdin) {
            let mode = match mode {
                Mode::Write => Mode::Print,
                mode => mode,
            };
            return from_stdin(out, &self.sources, options, mode, run.args.quiet);
        }
        let mut files = discovery::own_files(run, target, &self.sources)?;
        files.retain(|file| !config.excludes(file));
        // No file is printed: a diff names its own.
        let outcome = cmd::each(out, &files, run, None, |sink, path| {
            let tree = crate::session::tree(path, run.reader())?;
            report(
                sink.out,
                &mut sink.report,
                path,
                &tree,
                options,
                mode,
                run.args.quiet,
            )
        })?;

        outcome.finish()?;
        let changed = outcome.values.iter().filter(|&&changed| changed).count();
        match matches!(mode, Mode::Check | Mode::Diff) && changed > 0 {
            true => Err(Error::failed(format!(
                "{changed} of {} {} not formatted",
                outcome.files(),
                if changed == 1 { "is" } else { "are" },
            ))),
            false => Ok(()),
        }
    }
}

/// Formats the text on stdin, which has no file behind it to write back to.
fn from_stdin(
    out: &mut dyn Write,
    sources: &Sources,
    options: &Options,
    mode: Mode,
    quiet: bool,
) -> Result {
    let alone =
        sources.files.len() == 1 && sources.filelist.is_empty() && sources.relative.is_empty();
    if !alone {
        return Err(Error::failed(
            "-: stdin is formatted on its own, without other files",
        ));
    }

    let text = io::read_to_string(io::stdin()).map_err(|err| Error::io(STDIN, err))?;
    let tree = SyntaxTree::parse(STDIN, text);
    let mut said = Report::default();
    let reported = report(
        out,
        &mut said,
        Path::new(STDIN),
        &tree,
        options,
        mode,
        quiet,
    );
    out.flush()?;
    said.tell().map_err(Error::Output)?;
    match reported? {
        true if !matches!(mode, Mode::Print) => {
            Err(Error::failed(format!("{STDIN} is not formatted")))
        }
        _ => Ok(()),
    }
}

/// Formats `tree`, read from `path`, and does with it what `mode` asks.
/// Returns whether formatting changed it.
///
/// A refusal writes nothing, so an editor piping a buffer through keeps it.
///
/// What the parser found malformed goes to `said`, without failing the run:
/// the file was formatted as far as it was understood. What it merely kept as
/// written is not reported. That is often all raw mode can do, as across the
/// branches of an `` `ifdef ``, and the user could not act on it.
fn report(
    out: &mut dyn Write,
    said: &mut Report,
    path: &Path,
    tree: &SyntaxTree,
    options: &Options,
    mode: Mode,
    quiet: bool,
) -> Result<bool> {
    let mut found = Report::of(tree.origins(), tree.diagnostics())?;
    found.errors = 0;
    said.add(found);

    let formatted = format(tree, options).map_err(|refusal| {
        let at = tree.line_col(refusal.offset);
        term::error(format!("{}:{at}: {refusal}", path.display()))
            .note("the file is left as it is, and this is a formatter bug")
    })?;

    let changed = formatted != tree.source();
    match mode {
        Mode::Print if !quiet => out.write_all(formatted.as_bytes())?,
        Mode::Check if changed => writeln!(out, "{}", path.display())?,
        Mode::Diff if changed => render::diff(out, path, tree.source(), &formatted)?,
        Mode::Write if changed => {
            std::fs::write(path, &formatted).map_err(|err| Error::io(path, err))?
        }
        _ => {}
    }
    Ok(changed)
}
