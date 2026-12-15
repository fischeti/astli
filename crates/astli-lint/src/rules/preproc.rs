//! Directives and macro calls, as written.

use std::collections::HashSet;

use astli_syntax::SyntaxKind::{
    BLOCK_COMMENT, CONDITIONAL_BRANCH, CONDITIONAL_REGION, EXPR_STMT, IDENT, L_PAREN, LINE_COMMENT,
    R_PAREN, SEMICOLON, TICK_IDENT, WHITESPACE,
};
use astli_syntax::ast::{AstNode, MacroCall};
use astli_syntax::{SyntaxNode, SyntaxToken};
use rowan::TextRange;

use crate::rule::Cx;

/// Each macro a conditional tests is a build configuration someone has to
/// compile and test, so a project keeps the set to what it lists in
/// `allow`. One the file defines itself, as an include guard, is its own
/// business; one an included header defines is still reported, since the
/// rule reads one file.
///
/// A conditional in a macro body or argument is a run of tokens, not a
/// branch, and its name may be pasted from the macro's arguments, so it is
/// left alone.
pub(crate) fn conditional_macro(cx: &mut Cx) {
    let allow = cx.options.patterns("allow");
    let defined: HashSet<String> = (cx.tokens(TICK_IDENT))
        .filter(|token| token.text() == "`define")
        .filter_map(|token| next_significant(&token))
        .filter(|name| name.kind() == IDENT)
        .map(|name| name.text().to_string())
        .collect();
    for branch in cx.kinds(&[CONDITIONAL_BRANCH]) {
        for name in tested(&branch) {
            let text = name.text();
            if defined.contains(text) || allow.iter().any(|it| it.matches(text)) {
                continue;
            }
            let diagnostic = cx
                .diagnostic(
                    name.text_range(),
                    format!("conditional on `{text}`, which is not in `allow`"),
                )
                .pointing(
                    "add it to `[lint.rules.conditional-macro] allow`, or define it in this file",
                );
            cx.report(diagnostic);
        }
    }
}

/// The macros an `` `ifdef ``, `` `ifndef `` or `` `elsif `` branch tests:
/// its one name, or each name in its parenthesised expression.
fn tested(branch: &SyntaxNode) -> Vec<SyntaxToken> {
    let mut tokens = (branch.children_with_tokens())
        .filter_map(|element| element.into_token())
        .filter(|token| !token.kind().is_trivia());
    let Some(directive) = tokens.next() else {
        return Vec::new();
    };
    if !matches!(directive.text(), "`ifdef" | "`ifndef" | "`elsif") {
        return Vec::new();
    }
    match tokens.next() {
        Some(name) if name.kind() == IDENT => vec![name],
        Some(open) if open.kind() == L_PAREN => {
            let mut depth = 1;
            let mut names = Vec::new();
            for token in tokens {
                match token.kind() {
                    L_PAREN => depth += 1,
                    R_PAREN => depth -= 1,
                    IDENT => names.push(token),
                    _ => {}
                }
                if depth == 0 {
                    break;
                }
            }
            names
        }
        _ => Vec::new(),
    }
}

/// The token after `token`, past trivia.
fn next_significant(token: &SyntaxToken) -> Option<SyntaxToken> {
    let mut next = token.next_token();
    while let Some(token) = next {
        if !token.kind().is_trivia() {
            return Some(token);
        }
        next = token.next_token();
    }
    None
}

/// An `` `endif `` far from its `` `ifdef `` says nothing of which one it
/// closes; a comment naming the macro does.
pub(crate) fn endif_comment(cx: &mut Cx) {
    for region in cx.kinds(&[CONDITIONAL_REGION]) {
        let Some(name) = opening(&region) else {
            continue;
        };
        let Some(endif) = (region.children_with_tokens())
            .filter_map(|element| element.into_token())
            .find(|token| token.kind() == TICK_IDENT)
        else {
            continue;
        };
        if trailing_comment(&endif).is_some_and(|comment| names(&comment, name.text())) {
            continue;
        }
        let message = format!("`endif without a comment naming `{}`", name.text());
        let mut diagnostic = cx
            .diagnostic(endif.text_range(), message)
            .pointing(format!("add `// {}`", name.text()));
        // A comment added before anything else on the line would hide it, and
        // one there already is the author's.
        if ends_line(&endif) {
            let at = TextRange::empty(endif.text_range().end());
            diagnostic = diagnostic.fix(cx.span(at), format!(" // {}", name.text()));
        }
        cx.report(diagnostic);
    }
}

/// UVM's macros that expand to statements end in their own `;`, so one
/// written after the call is an empty statement, and is an error after a
/// macro that declares.
pub(crate) fn uvm_macro_semicolon(cx: &mut Cx) {
    for call in cx.nodes::<MacroCall>() {
        let Some(name) = (call.syntax().children_with_tokens())
            .filter_map(|element| element.into_token())
            .find(|token| token.kind() == TICK_IDENT)
        else {
            continue;
        };
        if !name.text().starts_with("`uvm_") {
            continue;
        }
        let empty = call.syntax().next_sibling().filter(|next| {
            next.kind() == EXPR_STMT
                && next.children().next().is_none()
                && (next.children_with_tokens())
                    .filter_map(|element| element.into_token())
                    .filter(|token| !token.kind().is_trivia())
                    .all(|token| token.kind() == SEMICOLON)
        });
        let Some(semicolon) = empty.and_then(|it| it.last_token()) else {
            continue;
        };
        let message = format!("`;` after {}", name.text());
        let deleted = cx.deletion(semicolon.text_range());
        let diagnostic = cx
            .diagnostic(semicolon.text_range(), message)
            .pointing("the macro ends its statement itself")
            .fix(cx.span(deleted), "");
        cx.report(diagnostic);
    }
}

/// The macro an `` `ifdef `` or `` `ifndef `` region opens on.
fn opening(region: &SyntaxNode) -> Option<SyntaxToken> {
    let branch = region
        .children()
        .find(|it| it.kind() == CONDITIONAL_BRANCH)?;
    let mut tokens = (branch.children_with_tokens())
        .filter_map(|element| element.into_token())
        .filter(|token| !token.kind().is_trivia());
    let directive = tokens.next()?;
    matches!(directive.text(), "`ifdef" | "`ifndef").then_some(())?;
    tokens.next().filter(|token| token.kind() == IDENT)
}

/// The comment on the same line after `token`, if there is one.
fn trailing_comment(token: &SyntaxToken) -> Option<SyntaxToken> {
    let mut next = token.next_token();
    while let Some(token) = next {
        match token.kind() {
            WHITESPACE if !token.text().contains('\n') => next = token.next_token(),
            LINE_COMMENT | BLOCK_COMMENT => return Some(token),
            _ => return None,
        }
    }
    None
}

/// Whether nothing but blanks follows `token` on its line.
fn ends_line(token: &SyntaxToken) -> bool {
    match token.next_token() {
        None => true,
        Some(next) if next.kind() == WHITESPACE => {
            next.text().contains('\n') || next.next_token().is_none()
        }
        Some(_) => false,
    }
}

/// Whether `comment` is the macro's name alone, as `// FOO` or `/* FOO */`.
fn names(comment: &SyntaxToken, name: &str) -> bool {
    let text = comment.text();
    let inner = (text.strip_prefix("//"))
        .or_else(|| text.strip_prefix("/*").and_then(|it| it.strip_suffix("*/")));
    inner.is_some_and(|inner| inner.trim() == name)
}
