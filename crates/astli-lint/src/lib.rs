//! SystemVerilog lint rules over one file's syntax tree.
//!
//! [`lint`] runs every rule a [`Config`] leaves on over a [`SyntaxTree`],
//! skipping what the file's [`Waivers`] cover, and returns what they found
//! as diagnostics, each coded with its rule's name:
//!
//! ```
//! use astli_lint::{Config, Waivers, lint};
//! use astli_parse::SyntaxTree;
//!
//! let source = "module top;\n  always_ff @(posedge clk_i) q = d;\nendmodule\n";
//! let tree = SyntaxTree::parse("top.sv", source.to_string());
//! let (waivers, _) = Waivers::read(&tree);
//!
//! let [found] = lint(&tree, &waivers, &Config::default()).try_into().unwrap();
//! assert_eq!(found.code.as_str(), "always-ff-non-blocking");
//! ```
//!
//! # One file, as written
//!
//! A rule reads the file as written, as the formatter does: macro calls
//! unexpanded, every branch of an `` `ifdef `` present, no `` `include ``
//! followed. What a macro call might write is not looked into, so a rule
//! says nothing about it.
//!
//! # Rules and groups
//!
//! Every rule belongs to one [`Group`], which sets whether it is on by
//! default. [`Config::set`] takes a rule's name or a group's, so a project can
//! turn a group on and one of its rules off again. [`RULES`] lists them.
//! Where verible has the same rule, it has the same name.
//!
//! A rule may take options beyond its level, each a [`RuleOption`] it
//! declares with its default: a naming rule, the cases and [`Pattern`]s a
//! name may be in; an unused rule, the patterns of the names it never
//! reports. [`Config::set_option`] sets one as configuration spells
//! it, so that `port-name-suffix` takes `i_*` where lowRISC writes `*_i`.
//!
//! # Waivers
//!
//! `(* astli_allow = "rule, group" *)` on a construct turns those rules off
//! inside it: on a statement, a procedural block, a declaration, an
//! instance, a module. A name that is neither a rule's nor a group's, a
//! value that is not a string, or a waiver a later one on the same construct
//! replaces, is reported as [`INVALID_WAIVER`] by [`Waivers::read`]. A file's
//! waivers are read once, and waive both its tree rules and, read off the
//! file as written, the design rules' findings in it.
//!
//! The waivers record which rules ran over the file and which of their
//! names waived a finding, so that once both passes have run,
//! [`Waivers::unused`] reports as `unused-waiver` each name that waived
//! nothing. Neither pass runs that rule, since until both have, a name of
//! a rule yet to run has waived nothing.
//!
//! ```
//! use astli_lint::{Config, Waivers, lint};
//! use astli_parse::SyntaxTree;
//!
//! let source = r#"module top;
//!   (* astli_allow = "always-ff-non-blocking" *)
//!   always_ff @(posedge clk_i) q = d;
//! endmodule
//! "#;
//! let tree = SyntaxTree::parse("top.sv", source.to_string());
//! let (waivers, invalid) = Waivers::read(&tree);
//! assert!(invalid.is_empty());
//! assert!(lint(&tree, &waivers, &Config::default()).is_empty());
//! ```

mod config;
mod nodes;
mod operations;
mod options;
mod rule;
mod rules;
mod waiver;
mod widths;

pub use config::{Config, Level, UnknownRule};
pub use options::{Case, OptionError, OptionKind, Pattern, RuleOption};
pub use rule::{Group, Layer, RULES, Rule};
pub use waiver::{INVALID_WAIVER, Waivers};

use astli_parse::SyntaxTree;
use astli_sema::typed::TypedBody;
use astli_sema::{
    Access, BodyId, Built, Elaboration, FileId, Resolution, ScopeId, SymbolRef, accesses,
};
use astli_text::{Diagnostic, Edit, Origins, Severity, apply};
use rayon::prelude::*;
use rustc_hash::{FxHashMap, FxHashSet};

use nodes::Nodes;
use operations::Operations;
use options::Options;
use rule::{Check, Cx, DesignCx};
use widths::BuiltFindings;

/// What the built rules read of each file in what `built` builds, and in
/// each package: what the width rules do if `widths`, and what the others
/// do of its operations if `operations`. Typing a body is most of what
/// either costs, so one walk of each serves both.
fn walk(
    elaboration: &Elaboration,
    built: &Built,
    widths: bool,
    operations: bool,
) -> (Option<Vec<BuiltFindings>>, Option<Vec<Operations>>) {
    if !widths && !operations {
        return (None, None);
    }
    let counters = operations.then(|| operations::counters(elaboration));
    // A package has one value whatever reaches it, so what it declares is
    // walked whether or not a top uses it.
    let packages = Built::packages(elaboration);
    let frames: Vec<(&Built, usize)> = [built, &packages]
        .into_iter()
        .flat_map(|built| (0..built.frames().len()).map(move |at| (built, at)))
        .collect();
    // Each frame is walked on its own, so they are walked apart.
    let (found, operated): (Vec<_>, Vec<_>) = (frames.par_iter())
        .map(|&(built, at)| {
            let frame = &built.frames()[at];
            let walked = elaboration.walk(frame.body);
            let mut widths = widths.then(|| widths::Walk::new(elaboration, &walked));
            let mut operations = (counters.as_ref())
                .map(|counters| operations::Walk::new(elaboration, frame, &walked, counters));
            elaboration.conversions(frame, &walked, |conversion| {
                if let Some(walk) = &mut operations {
                    walk.conversion(conversion.clone());
                }
                if let Some(walk) = &mut widths {
                    walk.conversion(frame, conversion);
                }
            });
            if let Some(walk) = &mut operations {
                walk.operations(&TypedBody::new(&walked, built, at));
            }
            (
                widths.map(widths::Walk::finish),
                operations.map(operations::Walk::finish),
            )
        })
        .unzip();
    let files = elaboration.design().files().count();
    (
        widths.then(|| widths::by_file(elaboration, found.into_iter().flatten())),
        operations.then(|| operations::by_file(files, operated.into_iter().flatten())),
    )
}

/// What the rules `config` leaves on find in `tree` that its `waivers` do
/// not cover, in the order of the file.
///
/// A rule at [`Level::Warn`] reports a warning and one at [`Level::Deny`] an
/// error. What the parser found malformed is not repeated: that is
/// [`SyntaxTree::diagnostics`]; nor is a malformed waiver, which
/// [`Waivers::read`] reports.
pub fn lint(tree: &SyntaxTree, waivers: &Waivers, config: &Config) -> Vec<Diagnostic> {
    let mut found = Vec::new();
    let nodes = Nodes::new(tree.root());
    run(
        config,
        tree.origins(),
        waivers,
        &mut found,
        |options, severity, found| {
            let Check::Tree(check) = options.rule.check else {
                return false;
            };
            check(&mut Cx {
                tree,
                nodes: &nodes,
                options,
                severity,
                found,
            });
            true
        },
    );
    found
}

/// How many times [`fix`] lints a tree at most: a fix that overlaps another
/// waits for the next pass, and a file that still has one after this many
/// is left with it rather than run on.
const PASSES: usize = 8;

/// `tree` with the fixes of what [`lint`] finds in it at `config` applied,
/// pass after pass until none is left, and how many were; `None` if none
/// was.
///
/// Each pass reads the waivers of the tree it lints, and applies its fixes
/// with [`apply`], one overlapping a fix before it left for the next pass.
/// A tree the parser did not read whole is not fixed, since a fix is only
/// known safe in a tree that says what each token is; a pass whose result
/// would not parse whole is dropped, and ends the passes.
pub fn fix(tree: &SyntaxTree, config: &Config) -> Option<(SyntaxTree, usize)> {
    if !tree.diagnostics().is_empty() {
        return None;
    }
    let (mut fixed, mut applied) = (None::<SyntaxTree>, 0);
    for _ in 0..PASSES {
        let current = fixed.as_ref().unwrap_or(tree);
        let (waivers, _) = Waivers::read(current);
        let found = lint(current, &waivers, config);
        let fixes: Vec<&[Edit]> = (found.iter())
            .map(|it| it.fix.as_slice())
            .filter(|it| !it.is_empty())
            .collect();
        if fixes.is_empty() {
            break;
        }
        let (text, count) = apply(current.source(), &fixes);
        let next = SyntaxTree::parse(current.path(), text);
        if !next.diagnostics().is_empty() {
            break;
        }
        applied += count;
        fixed = Some(next);
    }
    fixed.map(|it| (it, applied))
}

/// Runs `check` for each rule `config` leaves on, given the rule with its
/// options and the severity its level gives, and adds to `found` what it
/// reports that `waivers` do not cover where `origins` places it; then sorts
/// `found` by place. `check` runs the rule only if it reads what the caller
/// has, and says whether it did, which `waivers` records with what each of
/// their names waived.
fn run(
    config: &Config,
    origins: &Origins,
    waivers: &Waivers,
    found: &mut Vec<Diagnostic>,
    mut check: impl FnMut(Options<'_>, Severity, &mut Vec<Diagnostic>) -> bool,
) {
    let rules = RULES.iter().zip(config.levels()).zip(config.options());
    for (at, ((rule, level), values)) in rules.enumerate() {
        let severity = match level {
            Level::Allow => continue,
            Level::Warn => Severity::Warning,
            Level::Deny => Severity::Error,
        };
        let mut hits = Vec::new();
        if check(Options { rule, values }, severity, &mut hits) {
            waivers.ran(at);
        }
        hits.retain(|hit| !waivers.cover(rule, origins, hit.at));
        found.extend(hits);
    }
    found.sort_by_key(|diagnostic| (diagnostic.at.src_id, diagnostic.at.start, diagnostic.code));
}

/// The rules that read a design, and what its tops build, over each of its
/// files.
///
/// Made once per design, over its elaboration, since every file is
/// resolved once and what each spells gathered, and what is built walked
/// once: a name another file reaches through a hierarchical path is a use
/// of the signal it resolves to, and one it spells in a region sema does
/// not see into, or reaches by a path that does not resolve, may be a use
/// of any signal so named.
pub struct Linter<'d> {
    /// The design, each definition at its parameters' defaults.
    elaboration: &'d Elaboration,
    /// What each file accesses.
    files: Vec<Vec<Access>>,
    /// Each symbol a file other than its own reads or writes, through a
    /// hierarchical name: whether one reads it, and whether one writes it.
    remote: FxHashMap<SymbolRef, (bool, bool)>,
    /// Each name an opaque region spells, and the file that first does, or
    /// `None` once a second one has.
    spelled: FxHashMap<Box<str>, Option<FileId>>,
    /// Each name any file accesses as a member of a path that does not
    /// resolve, `up.name`, which may be one through the instance tree.
    members: FxHashSet<Box<str>>,
    /// Each symbol a name in a file other than its own resolves to.
    named_elsewhere: FxHashSet<SymbolRef>,
    /// Each body the tops build of each file's definitions and generate
    /// blocks, by the definition's or block's scope; `None` without them.
    frames: Option<Vec<Vec<(ScopeId, BodyId)>>>,
    /// What the width rules read of each file, in what the tops build;
    /// `None` without them, or with no such rule on.
    widths: Option<Vec<BuiltFindings>>,
    /// What the other built rules read of each file's operations, in what
    /// the tops build; `None` without them, or with no such rule on.
    operations: Option<Vec<Operations>>,
}

impl<'d> Linter<'d> {
    /// The linter of `elaboration`, whose built rules read what `built`
    /// builds of it, and without it run not at all. Of those rules it runs
    /// the ones any of `configs` leaves on, which are to be the levels
    /// [`Linter::lint`] is then given: what a built rule reads is most of
    /// what the linter costs, so it is not read for a rule no file runs.
    pub fn new<'c>(
        elaboration: &'d Elaboration,
        built: Option<&Built>,
        configs: impl IntoIterator<Item = &'c Config>,
    ) -> Linter<'d> {
        let design = elaboration.design();
        let ids: Vec<FileId> = design.files().map(|(file, _)| file).collect();
        let files: Vec<Vec<Access>> = (ids.par_iter())
            .map(|&file| accesses(design, file, design.names(file)))
            .collect();
        let mut remote: FxHashMap<SymbolRef, (bool, bool)> = FxHashMap::default();
        for (&file, accesses) in ids.iter().zip(&files) {
            for access in accesses.iter().filter(|it| it.symbol.file != file) {
                let used = remote.entry(access.symbol).or_default();
                used.0 |= access.read;
                used.1 |= access.write.is_some();
            }
        }
        let mut spelled: FxHashMap<Box<str>, Option<FileId>> = FxHashMap::default();
        let mut members = FxHashSet::default();
        let mut named_elsewhere = FxHashSet::default();
        for (file, hir) in design.files() {
            let names = design.names(file);
            for (id, expr) in hir.exprs() {
                if let Some(Resolution::Declared(symbol)) = names.expr(id)
                    && symbol.file != file
                {
                    named_elsewhere.insert(symbol);
                }
                let arms = names.arms(id).iter().filter(|it| it.file != file);
                named_elsewhere.extend(arms);
                if let astli_sema::ExprKind::Member { name, .. } = &expr.kind
                    && names.expr(id) == Some(Resolution::Unknown)
                {
                    members.insert(name.text.clone());
                }
            }
            for &id in names.loose() {
                if let astli_sema::ExprKind::Loose(name) = &hir[id].kind {
                    let first = spelled.entry(name.clone()).or_insert(Some(file));
                    if *first != Some(file) {
                        *first = None;
                    }
                }
            }
        }
        let (mut widths, mut operations) = (false, false);
        for config in configs {
            widths |= config.any(|rule| matches!(rule.check, Check::Widths(_)));
            operations |= config.any(|rule| matches!(rule.check, Check::Operations(_)));
        }
        let frames = built.map(|built| {
            let mut frames = vec![Vec::new(); ids.len()];
            for frame in built.frames() {
                frames[frame.file.index()].push((frame.scope, frame.body));
            }
            frames
        });
        let (widths, operations) = match built {
            Some(built) => walk(elaboration, built, widths, operations),
            None => (None, None),
        };
        Linter {
            elaboration,
            files,
            remote,
            spelled,
            members,
            named_elsewhere,
            frames,
            widths,
            operations,
        }
    }

    /// Whether a file other than `file` spells `name` where sema cannot
    /// tell what it names, or any file names it as a member of a path that
    /// does not resolve: either may be a use of a symbol of `file` that
    /// resolution does not find.
    pub(crate) fn maybe_used(&self, file: FileId, name: &str) -> bool {
        self.members.contains(name)
            || self
                .spelled
                .get(name)
                .is_some_and(|first| *first != Some(file))
    }

    /// Whether a name in a file other than `symbol`'s resolves to it, as
    /// `bus.name` does to what an interface declares.
    pub(crate) fn named_elsewhere(&self, symbol: SymbolRef) -> bool {
        self.named_elsewhere.contains(&symbol)
    }

    /// Each body the tops build of `file`'s definitions and generate
    /// blocks, with the definition's or block's scope; `None` without them.
    pub(crate) fn frames(&self, file: FileId) -> Option<&[(ScopeId, BodyId)]> {
        self.frames.as_ref().map(|it| &*it[file.index()])
    }

    /// Whether a file other than `symbol`'s reads it, and whether one
    /// writes it, through a hierarchical name.
    pub(crate) fn remote(&self, symbol: SymbolRef) -> (bool, bool) {
        self.remote.get(&symbol).copied().unwrap_or_default()
    }

    /// What the design and built rules `config` leaves on find in `file`,
    /// whose spans `origins` resolves, skipping what `waivers`, read off the
    /// file's tree as written, waive.
    pub fn lint(
        &self,
        file: FileId,
        origins: &Origins,
        waivers: &Waivers,
        config: &Config,
    ) -> Vec<Diagnostic> {
        let names = self.elaboration.design().names(file);
        let accesses = &self.files[file.index()];
        let widths = self.widths.as_ref().map(|it| &it[file.index()]);
        let operations = self.operations.as_ref().map(|it| &it[file.index()]);
        let none = Operations::default();
        let mut found = Vec::new();
        run(
            config,
            origins,
            waivers,
            &mut found,
            |options, severity, found| {
                let check = match options.rule.check {
                    Check::Design(check) => check,
                    Check::Frames(check) if self.frames.is_some() => check,
                    Check::Widths(check) if widths.is_some() => check,
                    Check::Operations(check) if operations.is_some() => check,
                    _ => return false,
                };
                check(&mut DesignCx {
                    linter: self,
                    file,
                    origins,
                    names,
                    accesses,
                    elaboration: self.elaboration,
                    widths: widths.map_or(&[], |it| &it.widths),
                    decided: widths.map_or(&[], |it| &it.decided),
                    operations: operations.unwrap_or(&none),
                    options,
                    severity,
                    found,
                });
                true
            },
        );
        found
    }
}
