//! Waivers: `(* astli_allow = "rule, group" *)` on the construct they cover.
//!
//! An attribute, rather than a comment, because it is part of the construct:
//! it covers exactly that node, however many lines it spans, and moves with
//! it when the formatter moves lines. Tools that do not know an attribute
//! ignore it.

use astli_parse::SyntaxTree;
use astli_syntax::SyntaxKind::{ATTRIBUTE_SPEC, IDENT, STRING_LITERAL, WHITESPACE};
use astli_syntax::{SyntaxNode, significant_child_tokens, significant_range, significant_tokens};
use std::ops::Range;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};

use astli_text::{Code, Diagnostic, Origins, Severity, Span};
use rowan::{TextRange, TextSize};

use crate::rule::Check;
use crate::{Config, Group, Level, RULES, Rule};

/// The attribute that waives.
pub(crate) const ALLOW: &str = "astli_allow";

/// Code for a waiver that is not a string of names, or names something that
/// is neither a rule nor a group.
pub const INVALID_WAIVER: Code = Code("invalid-waiver");

/// Every waiver in a file as written: the range of the node it stands on,
/// and the rule or group names it lists.
///
/// It holds no tree, so it outlives the one it was read from: the rules that
/// read a design run after every file's tree is gone, and are waived by what
/// the file as written says.
///
/// It also records what the rules that ran over the file made of it, as
/// they run: which ran, and which names waived one of their findings. Once
/// every pass has, [`Waivers::unused`] reports the names that waived none.
#[derive(Debug)]
pub struct Waivers {
    path: PathBuf,
    waivers: Vec<Waiver>,
    /// Whether each rule, in the order of [`RULES`], ran over the file.
    ran: Box<[AtomicBool]>,
}

/// One `astli_allow`.
#[derive(Debug)]
struct Waiver {
    /// The node it covers.
    covered: TextRange,
    names: Vec<Name>,
    /// What removing it deletes: the attribute, its comma, and the `(* *)`
    /// around it with the blank after if it holds nothing else.
    whole: Span,
}

/// A name a waiver lists, where its string spells it, and whether it has
/// waived a finding.
#[derive(Debug)]
struct Name {
    text: String,
    at: Span,
    used: AtomicBool,
}

impl Waivers {
    /// The waivers in `tree`, and a diagnostic for each that is malformed or
    /// names something that does not exist.
    pub fn read(tree: &SyntaxTree) -> (Waivers, Vec<Diagnostic>) {
        let mut found = Vec::new();
        let specs = (tree.root().descendants()).filter(|node| node.kind() == ATTRIBUTE_SPEC);
        // Each covered node, the spec that waives it, and the waiver.
        let mut waivers: Vec<(SyntaxNode, TextRange, Waiver)> = Vec::new();
        let specs = specs.filter(|spec| is_named(spec, ALLOW));
        for spec in specs {
            let Some(covered) = spec.ancestors().nth(2) else {
                continue;
            };
            // Of two on one construct the later counts, as for any attribute.
            // The earlier is reported, since the string can list every name.
            if let Some(at) = waivers.iter().position(|(node, ..)| *node == covered) {
                let (_, earlier, _) = waivers.remove(at);
                let message = format!(
                    "a later `{ALLOW}` on the same construct replaces this one; \
                     list every name in one string"
                );
                found.push(Diagnostic::warning(
                    INVALID_WAIVER,
                    tree.span(earlier),
                    message,
                ));
            }
            let whole = tree.span(removed(&spec));
            let names = match value(&spec) {
                Some(value) => value,
                None => {
                    let at = tree.span(spec.text_range());
                    let message = format!("`{ALLOW}` takes a string of rule or group names");
                    found.push(Diagnostic::warning(INVALID_WAIVER, at, message));
                    // Still one, so that an earlier one is reported as replaced.
                    let waiver = Waiver {
                        covered: covered.text_range(),
                        names: Vec::new(),
                        whole,
                    };
                    waivers.push((covered, spec.text_range(), waiver));
                    continue;
                }
            };
            for (name, range) in &names {
                if Group::named(name).is_none() && !RULES.iter().any(|it| it.name == name) {
                    let message = format!("no lint rule or group is called `{name}`");
                    found.push(Diagnostic::warning(
                        INVALID_WAIVER,
                        tree.span(*range),
                        message,
                    ));
                }
            }
            let names = (names.into_iter())
                .map(|(text, range)| Name {
                    text,
                    at: tree.span(range),
                    used: AtomicBool::new(false),
                })
                .collect();
            let waiver = Waiver {
                covered: covered.text_range(),
                names,
                whole,
            };
            waivers.push((covered, spec.text_range(), waiver));
        }
        let waivers = Waivers {
            path: tree.path().to_path_buf(),
            waivers: waivers.into_iter().map(|(.., waiver)| waiver).collect(),
            ran: RULES.iter().map(|_| AtomicBool::new(false)).collect(),
        };
        (waivers, found)
    }

    /// Whether the file has no waiver.
    pub fn is_empty(&self) -> bool {
        self.waivers.is_empty()
    }

    /// Whether a finding of `rule` at `at`, a span `origins` resolves, is
    /// waived: where it is reported, in this file, stands inside a node that
    /// waives the rule or its group. Each name that waives it is recorded as
    /// used.
    pub(crate) fn cover(&self, rule: &Rule, origins: &Origins, at: Span) -> bool {
        let at = origins.spelled(origins.reported_at(at));
        if origins.path(at.src_id) != Some(self.path.as_path()) {
            return false;
        }
        let mut covered = false;
        for name in self.covering(rule, at.start..at.end) {
            name.used.store(true, Ordering::Relaxed);
            covered = true;
        }
        covered
    }

    /// Whether a finding of `rule` reported at `at`, bytes of this file as
    /// written, is waived: it stands inside a node that waives the rule or
    /// its group. An editor asks it of a waiver it is about to write.
    pub fn covers(&self, rule: &Rule, at: Range<u32>) -> bool {
        self.covering(rule, at).next().is_some()
    }

    /// Each name that waives a finding of `rule` at `at`, bytes of this file.
    fn covering(&self, rule: &Rule, at: Range<u32>) -> impl Iterator<Item = &Name> {
        let range = TextRange::new(at.start.into(), at.end.into());
        (self.waivers.iter())
            .filter(move |waiver| waiver.covered.contains_range(range))
            .flat_map(|waiver| &waiver.names)
            .filter(|name| name.text == rule.name || name.text == rule.group.name())
    }

    /// Records that the rule at `at` in [`RULES`] ran over the file.
    pub(crate) fn ran(&self, at: usize) {
        self.ran[at].store(true, Ordering::Relaxed);
    }

    /// What `unused-waiver` finds at the level `config` gives it: each name
    /// under which no finding was waived, of a rule that ran over the file
    /// since it was read, or of a group one of whose rules did. A name of
    /// neither, or of a rule that did not run, is not judged: what the
    /// rule would find is not known.
    ///
    /// Its own findings are no use of a waiver, so a name of it is never
    /// judged. A name covering one waives it as any finding, unless that
    /// name waived nothing itself: else a waiver of `suspicious`, whose
    /// finding stands inside what it covers, would waive its own. Each
    /// finding's fix removes the name from its string, and the whole
    /// attribute with the last.
    ///
    /// Asked once every pass the file is linted with has run over it:
    /// before, a rule yet to run has waived nothing.
    pub fn unused(&self, config: &Config) -> Vec<Diagnostic> {
        let at = (RULES.iter())
            .position(|rule| matches!(rule.check, Check::Waivers))
            .expect("`unused-waiver` is a rule");
        let (rule, ran) = (&RULES[at], |at: usize| self.ran[at].load(Ordering::Relaxed));
        let severity = match config.levels()[at] {
            Level::Allow => return Vec::new(),
            Level::Warn => Severity::Warning,
            Level::Deny => Severity::Error,
        };
        let judged = |name: &str| match RULES.iter().position(|rule| rule.name == name) {
            Some(at) => ran(at),
            None => Group::named(name).is_some_and(|group| {
                (RULES.iter().enumerate()).any(|(at, rule)| rule.group == group && ran(at))
            }),
        };
        let stale: Vec<Vec<bool>> = (self.waivers.iter())
            .map(|waiver| {
                (waiver.names.iter())
                    .map(|name| judged(&name.text) && !name.used.load(Ordering::Relaxed))
                    .collect()
            })
            .collect();
        let waived = |at: Span| {
            let range = TextRange::new(at.start.into(), at.end.into());
            (self.waivers.iter().zip(&stale))
                .filter(|(waiver, _)| waiver.covered.contains_range(range))
                .flat_map(|(waiver, stale)| waiver.names.iter().zip(stale))
                .any(|(name, &stale)| {
                    !stale && (name.text == rule.name || name.text == rule.group.name())
                })
        };
        let mut found = Vec::new();
        for (waiver, stale) in self.waivers.iter().zip(&stale) {
            let names = &waiver.names;
            let every = stale.iter().all(|&it| it);
            for (at, name) in names.iter().enumerate().filter(|&(at, _)| stale[at]) {
                if waived(name.at) {
                    continue;
                }
                // The separators go with the name: those after it if a name
                // that stays follows, else those before it. Either way two
                // such edits of one string only touch.
                let removed = match every {
                    true => waiver.whole,
                    false if stale[at + 1..].contains(&false) => {
                        Span::new(name.at.src_id, name.at.start, names[at + 1].at.start)
                    }
                    false => Span::new(name.at.src_id, names[at - 1].at.end, name.at.end),
                };
                let message = format!("`{}` waives nothing here", name.text);
                found.push(
                    Diagnostic::new(severity, Code(rule.name), name.at, message).fix(removed, ""),
                );
            }
        }
        found
    }
}

/// What removing the waiver `spec` deletes: the spec with the comma that
/// parts it from the one before it, or after it if it is the first; or, if
/// it is alone, the `(* *)` around it and the blank after, so that the
/// construct starts where it did.
fn removed(spec: &SyntaxNode) -> TextRange {
    let sig = |node: &SyntaxNode| significant_range(node).unwrap_or(node.text_range());
    let Some(instance) = spec.parent() else {
        return sig(spec);
    };
    let specs: Vec<SyntaxNode> = (instance.children())
        .filter(|it| it.kind() == ATTRIBUTE_SPEC)
        .collect();
    let at = specs.iter().position(|it| it == spec).unwrap_or(0);
    match (specs.len(), at) {
        (1, _) => {
            let start = sig(&instance).start();
            let mut end = instance.text_range().end();
            let mut next = instance.last_token().and_then(|it| it.next_token());
            while let Some(token) = next.filter(|it| it.kind() == WHITESPACE) {
                end = token.text_range().end();
                next = token.next_token();
            }
            TextRange::new(start, end)
        }
        (_, 0) => TextRange::new(sig(spec).start(), sig(&specs[1]).start()),
        (_, at) => TextRange::new(sig(&specs[at - 1]).end(), sig(spec).end()),
    }
}

/// Whether an attribute spec is the one called `name`.
fn is_named(spec: &SyntaxNode, name: &str) -> bool {
    let token = significant_child_tokens(spec).next();
    token.is_some_and(|token| token.kind() == IDENT && token.text() == name)
}

/// The names a spec's string lists, split at commas and spaces, each with
/// its range in the file; `None` if the value is not one string, or names
/// nothing.
///
/// `astli_allow = "a, b"` gives `a` and `b`, and so do `"a b"` and `"a,,b"`.
/// `astli_allow = 1`, a bare `astli_allow` and `astli_allow = ""` give `None`.
fn value(spec: &SyntaxNode) -> Option<Vec<(String, TextRange)>> {
    let literal = spec.children().next()?;
    let mut tokens = significant_tokens(&literal);
    let string = tokens.next().filter(|it| it.kind() == STRING_LITERAL)?;
    if tokens.next().is_some() {
        return None;
    }

    let start = string.text_range().start() + TextSize::from(1);
    let text = string.text();
    let inner = text.get(1..text.len() - 1)?;
    let names: Vec<_> = (inner.split(|c: char| c == ',' || c.is_whitespace()))
        .filter(|word| !word.is_empty())
        .map(|word| {
            // `word` borrows from `inner`, so the distance between them is
            // its offset, whatever the separators before it were.
            let at = word.as_ptr() as usize - inner.as_ptr() as usize;
            let range = TextRange::at(
                start + TextSize::from(at as u32),
                TextSize::from(word.len() as u32),
            );
            (word.to_string(), range)
        })
        .collect();
    (!names.is_empty()).then_some(names)
}
