//! Constructs a project writes only one way, forbidden where written any
//! other: an assertion outside the project's own macros, an attribute or a
//! macro it names.

use astli_syntax::SyntaxKind::{MACRO_ARG, MACRO_CALL, TICK_IDENT};
use astli_syntax::ast::{AttributeSpec, ConcurrentAssertion, ImmediateAssertion};

use crate::rule::Cx;

/// A project whose assertions go through its own macros, to name them
/// consistently or compile them out, wants none written bare. A macro's
/// body and its arguments are text the tree never parses, so the project's
/// definitions, and what their uses pass them, are not found here.
pub(crate) fn forbid_assertion(cx: &mut Cx) {
    let immediate = cx
        .nodes::<ImmediateAssertion>()
        .filter_map(|it| it.keyword());
    let concurrent = cx
        .nodes::<ConcurrentAssertion>()
        .filter_map(|it| it.keyword());
    let mut keywords: Vec<_> = immediate.chain(concurrent).collect();
    keywords.sort_by_key(|keyword| keyword.text_range().start());
    for keyword in keywords {
        let message = format!("a bare `{}`", keyword.text());
        let diagnostic = cx
            .diagnostic(keyword.text_range(), message)
            .pointing("write it through the project's assertion macro");
        cx.report(diagnostic);
    }
}

/// An attribute the project keeps elsewhere, or that one tool reads and
/// another ignores. The waiver attribute is never one: forbidding it would
/// forbid waiving this rule.
pub(crate) fn forbid_attribute(cx: &mut Cx) {
    if cx.options.patterns("names").is_empty() {
        return;
    }
    for spec in cx.nodes::<AttributeSpec>() {
        let Some(name) = spec.name() else {
            continue;
        };
        let text = name.text().strip_prefix('\\').unwrap_or(name.text());
        if text == crate::waiver::ALLOW || !forbidden(cx, text) {
            continue;
        }
        let message = format!("the attribute `{text}`");
        cx.report(cx.diagnostic(name.text_range(), message));
    }
}

/// A macro the project replaces with its own, as another library's
/// assertions. Each use is reported where it is written, in a macro's
/// argument too, but not in a macro's body: a definition is where a project
/// builds its own on the one it forbids, and a use of that one is reported
/// where it is used. A `` `define `` and an `` `ifdef `` name the macro
/// without using it.
pub(crate) fn forbid_macro(cx: &mut Cx) {
    if cx.options.patterns("names").is_empty() {
        return;
    }
    for token in cx.tokens(TICK_IDENT) {
        // A call's name, or one in an argument, which the tree keeps as
        // text; a directive's name and a body's text are neither.
        let used = token.parent().is_some_and(|it| it.kind() == MACRO_CALL)
            || token.parent_ancestors().any(|it| it.kind() == MACRO_ARG);
        if !used {
            continue;
        }
        let name = &token.text()[1..];
        if !forbidden(cx, name) {
            continue;
        }
        let message = format!("the macro `{name}`");
        cx.report(cx.diagnostic(token.text_range(), message));
    }
}

/// Whether `name` is one `names` forbids and `allow` does not let through.
fn forbidden(cx: &Cx, name: &str) -> bool {
    let matches = |key| (cx.options.patterns(key).iter()).any(|it| it.matches(name));
    matches("names") && !matches("allow")
}
