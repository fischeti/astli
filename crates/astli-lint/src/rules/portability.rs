//! Legal SystemVerilog that a named front end rejects, each with the
//! rewrite every tool accepts.

use astli_syntax::SyntaxKind::{ESCAPED_IDENT, IDENT, L_PAREN, R_PAREN};
use astli_syntax::ast::{AssignmentPattern, AstNode, CastExpr, Expr, FieldExpr, ParenExpr};
use astli_syntax::{SyntaxElement, SyntaxToken};
use rowan::TextRange;

use crate::rule::Cx;

/// Verilator 5.054 rejects an untyped assignment pattern as a cast's
/// operand, `s_t'('{f: 4'h1})`, under `--lint-only` too: "Unsupported/Illegal:
/// Assignment pattern member not underneath a supported construct: CAST".
/// Reproduced, as `assign s = s_t'('{f: 4'h1, h: 4'h2});` for a packed
/// struct `s_t`; slang and Verible accept it. The typed pattern,
/// `s_t'{f: 4'h1}`, means the same: a cast gives its operand the value a
/// variable of its type would hold after being assigned it, and a typed
/// pattern the value such a variable would hold initialised with it. Only
/// a cast to a type is reported, as its name, a package's or a class's,
/// since that is what a typed pattern may be prefixed with; a size cast of
/// a pattern has no type for the pattern to take. A macro's body and its
/// arguments are text the tree never parses, so neither is reported.
pub(crate) fn assignment_pattern_cast(cx: &mut Cx) {
    for cast in cx.nodes::<CastExpr>() {
        let (Some(ty), Some(operand)) = (cast.ty(), cast.operand()) else {
            continue;
        };
        if !names_type(&ty) {
            continue;
        }
        let Some(pattern) = pattern(&operand) else {
            continue;
        };
        let Some(apostrophe) = cast.apostrophe_token() else {
            continue;
        };
        let ty_text = &cx.tree.source()[Cx::range(ty.syntax())];
        let pattern_range = Cx::range(pattern.syntax());
        let operand_range = Cx::range(operand.syntax());
        let before = TextRange::new(apostrophe.text_range().start(), pattern_range.start());
        let after = TextRange::new(pattern_range.end(), operand_range.end());
        let mut diagnostic = cx
            .diagnostic(
                Cx::range(cast.syntax()),
                format!("a cast to `{ty_text}` of an assignment pattern"),
            )
            .pointing(format!("write the typed pattern, `{ty_text}'{{...}}`"))
            .note("Verilator 5.054 rejects an assignment pattern under a cast");
        // What the fix deletes is the cast's apostrophe and parentheses; a
        // comment among them is kept by offering no fix.
        if only_punctuation(cx, before) && only_punctuation(cx, after) {
            diagnostic = (diagnostic.fix(cx.span(before), "")).fix(cx.span(after), "");
        }
        cx.report(diagnostic);
    }
}

/// A member selected from a parenthesized expression, `(s).f`, was seen
/// rejected by Synopsys VCS or RTL Architect, version unknown, and not
/// reproduced; Verible's parser rejects it too, at the `.`, as reproduced
/// with a build of 2026-06-09. Verilator 5.054 and slang 12.2 accept it.
/// Whether `f` is a struct's field, a method or an interface's member is
/// not in the tree, so a `.name` after parentheses is reported whatever it
/// names; the rewrite every tool accepts assigns the expression to a signal
/// and selects from that. Where the parentheses hold only a name, or a
/// select of one, they change nothing and the fix deletes them. A macro's
/// body and its arguments are text the tree never parses, so neither is
/// reported.
pub(crate) fn parenthesized_member_select(cx: &mut Cx) {
    for field in cx.nodes::<FieldExpr>() {
        let Some(Expr::ParenExpr(paren)) = field.expr() else {
            continue;
        };
        let member = match (field.field(), field.macro_call()) {
            (Some(name), _) => name.text_range(),
            (None, Some(call)) => Cx::range(call.syntax()),
            (None, None) => continue,
        };
        let member = &cx.tree.source()[member];
        let range = Cx::range(field.syntax());
        let paren_range = Cx::range(paren.syntax());
        let redundant = innermost(&paren).filter(is_name).map(|inner| {
            let inner = Cx::range(inner.syntax());
            (
                TextRange::new(paren_range.start(), inner.start()),
                TextRange::new(inner.end(), paren_range.end()),
            )
        });
        let mut diagnostic = cx.diagnostic(
            range,
            format!("`.{member}` selected from a parenthesized expression"),
        );
        // What the fix deletes is the parentheses; a comment among them is
        // kept by offering no fix.
        match redundant {
            Some((before, after))
                if only_punctuation(cx, before) && only_punctuation(cx, after) =>
            {
                diagnostic = (diagnostic
                    .pointing("the parentheses hold a name, and select the same without them"))
                .fix(cx.span(before), "")
                .fix(cx.span(after), "");
            }
            _ => {
                diagnostic = diagnostic.pointing(format!(
                    "assign the expression to a signal and select `.{member}` from that"
                ));
            }
        }
        cx.report(diagnostic.note(
            "reported rejected by Synopsys VCS or RTL Architect, and rejected by Verible's parser",
        ));
    }
}

/// The expression inside any number of parentheses around it.
fn innermost(paren: &ParenExpr) -> Option<Expr> {
    match sole(paren)? {
        Expr::ParenExpr(it) => innermost(&it),
        it => Some(it),
    }
}

/// Whether `expr` is a name, a hierarchical or package-scoped one, or a
/// select of one: what reads the same with parentheses around it as
/// without, before a `.`.
fn is_name(expr: &Expr) -> bool {
    let ident = |token: Option<SyntaxToken>| {
        token.is_some_and(|name| matches!(name.kind(), IDENT | ESCAPED_IDENT))
    };
    match expr {
        Expr::NameRef(it) => ident(it.name()),
        Expr::FieldExpr(it) => ident(it.field()) && it.expr().is_some_and(|it| is_name(&it)),
        Expr::ScopeExpr(it) => ident(it.member()) && it.expr().is_some_and(|it| is_name(&it)),
        Expr::IndexExpr(it) => it.base().is_some_and(|it| is_name(&it)),
        _ => false,
    }
}

/// Whether a cast to `ty` is to a type a typed pattern may name: a name,
/// or one scoped by a package or a class, which may be parameterised. A
/// keyword, as `signed` or `int`, and a size, as `8` or `(W)`, are not.
fn names_type(ty: &Expr) -> bool {
    match ty {
        Expr::NameRef(it) => it
            .name()
            .is_some_and(|name| matches!(name.kind(), IDENT | ESCAPED_IDENT)),
        Expr::ScopeExpr(it) => it
            .member()
            .is_some_and(|name| matches!(name.kind(), IDENT | ESCAPED_IDENT)),
        _ => false,
    }
}

/// The untyped assignment pattern `operand` holds, inside any number of
/// parentheses around it.
fn pattern(operand: &ParenExpr) -> Option<AssignmentPattern> {
    let inner = sole(operand)?;
    match inner {
        Expr::ParenExpr(it) => pattern(&it),
        Expr::AssignmentPattern(it) if it.expr().is_none() => Some(it),
        _ => None,
    }
}

/// The one expression `paren` holds, and nothing else but its parentheses.
fn sole(paren: &ParenExpr) -> Option<Expr> {
    let mut inner = None;
    for element in paren.syntax().children_with_tokens() {
        match element {
            SyntaxElement::Token(token) if token.kind().is_trivia() => {}
            SyntaxElement::Token(token) if matches!(token.kind(), L_PAREN | R_PAREN) => {}
            SyntaxElement::Node(node) if inner.is_none() => inner = Some(Expr::cast(node)?),
            _ => return None,
        }
    }
    inner
}

/// Whether `range` holds nothing but parentheses, an apostrophe and
/// whitespace.
fn only_punctuation(cx: &Cx, range: TextRange) -> bool {
    cx.tree.source()[range]
        .chars()
        .all(|c| matches!(c, '(' | ')' | '\'') || c.is_whitespace())
}
