//! `astli pickle` subcommand.
//!
//! Writes the files a design needs as one source. Each file is written as it
//! is, its headers inlined, or with `--expand` as a compiler reads it, when
//! the names it declares can also be renamed so that two designs can share a
//! compilation without their names clashing.
//!
//! Either way the files are chosen from their expansions, since only an
//! expansion sees what a macro instantiates.

use std::collections::HashSet;
use std::io::Write;
use std::path::{Path, PathBuf};

use astli_index::{Index, Summary, renamed};
use astli_parse::parse_expanded;
use astli_preproc::{Build, Resolved, Session};
use astli_syntax::SyntaxNode;
use astli_text::{Code, Diagnostic, Disk, Origins, Severity, Span};
use rowan::GreenNode;
use usage_rs::{Args, RunWith};

use crate::cli::{BuildArgs, Sources};
use crate::cmd::{self, Ctx};
use crate::error::Result;
use crate::listing;
use crate::session;
use crate::sources;
use crate::term;

/// Bundle design sources into a single self-contained SystemVerilog file
#[derive(Args)]
pub struct Pickle {
    #[usage(flatten)]
    pub sources: Sources,
    /// Retain only the files required to build the specified top-level module or package (can be repeated)
    #[usage(long)]
    pub top: Vec<String>,
    /// Topologically sort files so dependencies precede their dependents
    #[usage(long)]
    pub order: bool,
    /// Fully expand macros, inline includes, and evaluate conditional compilation branches
    #[usage(long)]
    pub expand: bool,
    /// Prefix all declared modules, interfaces, packages, and classes
    #[usage(long, requires("--expand"))]
    pub prefix: Option<String>,
    /// Suffix all declared modules, interfaces, packages, and classes
    #[usage(long, requires("--expand"))]
    pub suffix: Option<String>,
    /// Prevent renaming of the specified symbol (can be repeated)
    #[usage(long, value_name = "NAME", requires("--expand"))]
    pub exclude_rename: Vec<String>,
    #[usage(flatten)]
    pub build: BuildArgs,
}

impl RunWith<Ctx<'_>> for Pickle {
    type Output = Result;

    fn run_with(self, ctx: Ctx<'_>) -> Result {
        let Ctx { out, run } = ctx;
        let resolved = sources::resolve(run, &self.sources, &self.build)?;
        let build = resolved.build();

        // Nothing is printed per file: the output is all of them together.
        let outcome = cmd::each(out, &resolved.files, run, None, |sink, file| {
            one(sink, file, &build, self.expand)
        })?;
        if outcome.failed > 0 || outcome.wrong > 0 {
            return outcome.finish();
        }
        let (summaries, trees): (Vec<Summary>, Vec<Option<GreenNode>>) =
            outcome.values.into_iter().unzip();
        let index = Index::new(summaries);

        let all: Vec<usize> = (0..index.summaries().len()).collect();
        let mut kept = listing::kept(run, &index, &self.top, &all)?;
        if self.order {
            kept = index.ordered(&kept);
        }

        if self.expand {
            let declared: HashSet<&str> = kept
                .iter()
                .flat_map(|&file| &index.summaries()[file].declarations)
                .map(|declaration| declaration.name.as_str())
                .filter(|name| !self.exclude_rename.iter().any(|excluded| excluded == name))
                .collect();
            let (prefix, suffix) = (
                self.prefix.as_deref().unwrap_or_default(),
                self.suffix.as_deref().unwrap_or_default(),
            );
            let renaming = !(prefix.is_empty() && suffix.is_empty());
            if renaming {
                for &file in &kept {
                    let summary = &index.summaries()[file];
                    if summary.encrypted {
                        term::warning(format!(
                            "{}: encrypted, so a name it uses inside its envelope keeps \
                             its name, and breaks if the name is renamed",
                            summary.path.display()
                        ))
                        .report(run);
                    }
                }
            }
            let rename = |name: &str| {
                (renaming && declared.contains(name)).then(|| format!("{prefix}{name}{suffix}"))
            };

            for &file in &kept {
                let tree = trees[file].clone().expect("kept when expanding");
                let text = renamed(&SyntaxNode::new_root(tree), rename);
                write!(out, "{text}")?;
                if !text.is_empty() && !text.ends_with('\n') {
                    writeln!(out)?;
                }
            }
            return Ok(());
        }

        // Each file starts from the definitions alone, as it would as its own
        // compilation unit.
        let mut defines = String::new();
        for define in &resolved.define {
            let (name, body) = sources::split_define(define);
            defines.push_str(&format!("`define {name} {body}\n"));
        }
        let paths: Vec<&Path> = kept
            .iter()
            .map(|&file| resolved.files[file].as_path())
            .collect();
        let outcome = cmd::each(out, &paths, run, None, |sink, file| {
            write!(sink.out, "{defines}")?;
            let text = inlined(sink, file, &build, &mut vec![file.to_path_buf()])?;
            write!(sink.out, "{text}")?;
            if !text.is_empty() && !text.ends_with('\n') {
                writeln!(sink.out)?;
            }
            writeln!(sink.out, "`undefineall")?;
            Ok(())
        })?;
        outcome.finish()
    }
}

/// Expands, parses and summarizes one file, printing what the expansion and
/// the parser reported. The tree goes back when it is what gets written, as
/// its green node, which unlike the tree can cross threads.
fn one(
    sink: &mut cmd::Sink,
    path: &Path,
    build: &Build,
    expand: bool,
) -> Result<(Summary, Option<GreenNode>)> {
    let mut opened = session::open(path, build, &Disk)?;
    let expanded = opened.expand();
    let parsed = parse_expanded(&opened.session, &expanded.tokens);
    let origins = opened.session.origins();
    let summary = Summary::new(origins, opened.file, &parsed);
    sink.report.render(origins, opened.diagnostics())?;
    sink.report.render(origins, &parsed.diagnostics)?;
    Ok((summary, expand.then(|| parsed.root.green().to_owned())))
}

/// The text of `path` with each `` `include `` it names replaced by the
/// header's own text, inlined in turn, whichever branch the directive is in.
///
/// A header that cannot be found, that includes itself, or that a macro
/// names is left as a directive.
fn inlined(
    sink: &mut cmd::Sink,
    path: &Path,
    build: &Build,
    open: &mut Vec<PathBuf>,
) -> Result<String> {
    let text = crate::session::read(path, &Disk)?;
    let mut session = Session::new();
    let file = session.add(path, text.clone());
    let tokens = session.tokens(file);
    let input = session.input(file);

    let mut out = String::with_capacity(text.len());
    let mut written = 0;
    for (directive, named) in astli_preproc::scan(&input).includes(&input) {
        let start = tokens[directive.tokens.start as usize].start as usize;
        let Some((name, angle)) = named else {
            left(
                sink,
                session.origins(),
                Span::new(file, start as u32, start as u32),
                "a macro names this header, so it is left as a directive".into(),
                "left-macro-include",
            )?;
            continue;
        };
        // One in a branch the build takes was reported by its expansion, and
        // one in another branch may never be needed.
        let Resolved::Found(header) = build.resolve(name, angle, &Disk) else {
            continue;
        };
        if open.contains(&header) {
            left(
                sink,
                session.origins(),
                Span::new(file, start as u32, start as u32),
                format!("`{name}` includes itself, so it is left as a directive"),
                "left-self-include",
            )?;
            continue;
        }

        open.push(header.clone());
        let header = inlined(sink, &header, build, open)?;
        open.pop();

        let end = (directive.tokens.start..directive.tokens.end)
            .rev()
            .map(|at| tokens[at as usize])
            .find(|token| !token.kind.is_trivia())
            .map_or(start, |token| token.end as usize);
        out.push_str(&text[written..start]);
        out.push_str(&header);
        written = end;
    }
    out.push_str(&text[written..]);
    Ok(out)
}

/// Warns of an `` `include `` at `at` that is left as a directive, with the
/// rest of the file's output, the whole line under it.
fn left(
    sink: &mut cmd::Sink,
    origins: &Origins,
    at: Span,
    message: String,
    code: &'static str,
) -> Result<()> {
    let text = origins.text(at.src_id);
    let start = at.start as usize;
    let line = text[..start].rfind('\n').map_or(0, |at| at + 1);
    let end = text[start..].find('\n').map_or(text.len(), |at| start + at);
    let at = Span::new(at.src_id, line as u32, end as u32);
    let warning = Diagnostic::new(Severity::Warning, Code(code), at, message);
    sink.report.render(origins, &[warning])
}
