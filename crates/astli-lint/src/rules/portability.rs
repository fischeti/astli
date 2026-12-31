//! Legal SystemVerilog that a named front end rejects, each with the
//! rewrite every tool accepts.

use astli_syntax::SyntaxKind::{
    ARG, ARG_LIST, DECLARATOR, ESCAPED_IDENT, HASH, IDENT, L_PAREN, PAREN_EXPR, R_PAREN,
};
use astli_syntax::ast::{
    AssignmentPattern, AstNode, CastExpr, Expr, FieldExpr, Instantiation, ParamDecl, ParenExpr,
    PatternItem, TypeReference,
};
use astli_syntax::{SyntaxElement, SyntaxToken};
use rowan::TextRange;

use crate::rule::{Cx, DesignCx};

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

/// A key of an assignment pattern that is a scoped name, `'{p::A: 1}`, by
/// a package, `$unit` or a class, or a cast, `'{int'(0): 1}`, was seen
/// rejected by Synopsys VCS or RTL Architect, version unknown, and not
/// reproduced; Verilator 5.054 and slang 12.2 accept it. A key may be a
/// type, a member or an index, so a front end may read a scoped name as a
/// type before it is resolved; that happens in reading the pattern, so a
/// key is reported wherever it is written, a testbench's or an assertion's
/// too. The rewrite every tool accepts keys by the bare name, imported
/// from its package, or writes the items by position. There is no fix: an
/// import changes what names mean around the pattern, and writing by
/// position needs the keys' values. Only the key as written is judged, not
/// one in parentheses, which no report covers. A macro's body and its
/// arguments are text the tree never parses, so neither is reported.
pub(crate) fn assignment_pattern_key(cx: &mut Cx) {
    for item in cx.nodes::<PatternItem>() {
        let Some(key) = item.key() else {
            continue;
        };
        let (message, pointing) = match &key {
            Expr::ScopeExpr(key) => {
                let Some(member) = key.member() else {
                    continue;
                };
                (
                    "a scoped name as an assignment pattern's key",
                    format!(
                        "key by the bare name, `{}`, or write the items by position",
                        member.text()
                    ),
                )
            }
            Expr::CastExpr(_) => (
                "a cast as an assignment pattern's key",
                "key by the value, or write the items by position".to_string(),
            ),
            _ => continue,
        };
        let diagnostic = cx
            .diagnostic(Cx::range(key.syntax()), message)
            .pointing(pointing)
            .note("reported rejected by Synopsys VCS or RTL Architect");
        cx.report(diagnostic);
    }
}

/// `$onehot`, `$onehot0` and `$countones` in logic that synthesis reads were
/// seen rejected by Synopsys VCS or RTL Architect, version unknown, and not
/// reproduced; Verilator 5.054, slang 12.2 and Verible accept them. In an
/// assertion, an `initial` block or a branch synthesis does not take they
/// are fine, so only a call that hardware is built of is reported, below a
/// top the project says is synthesized: no other code is known to be read
/// by a synthesis tool. A call of constants is evaluated before any
/// hardware is, and is not reported. The rewrite every tool accepts is a
/// function or a library's cell that counts the bits. There is no fix, as
/// that is declared elsewhere.
pub(crate) fn bit_counting_function(cx: &mut DesignCx) {
    for count in &cx.hardware.counts {
        let function = &count.function;
        let diagnostic = cx
            .diagnostic(count.at, format!("`{function}` in synthesized logic"))
            .pointing("count the bits in a function of your own, or in a library's cell")
            .note("reported rejected by Synopsys VCS or RTL Architect");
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

/// An untyped assignment pattern connected to a port of an instance, by
/// name or by position, `.cfg_i('{default: '0})`, was seen rejected by
/// Synopsys VCS or RTL Architect, version unknown, and not reproduced;
/// Verilator 5.054 and slang 12.2 accept it. The pattern takes its type
/// from the port, which the tree does not know, so there is no fix: the
/// rewrite every tool accepts writes the port's type before the pattern,
/// or connects a signal of that type. A parameter's value and a
/// subroutine's argument are not ports, and are not reported. A macro's
/// body and its arguments are text the tree never parses, so neither is
/// reported.
pub(crate) fn assignment_pattern_port(cx: &mut Cx) {
    for instantiation in cx.nodes::<Instantiation>() {
        let args = (instantiation.instances())
            .filter_map(|instance| instance.arg_list())
            .flat_map(|list| list.args());
        for arg in args {
            let Some(pattern) = arg.exprs().next().and_then(untyped_pattern) else {
                continue;
            };
            let port = match arg.name() {
                Some(name) => format!("port `{}`", name.text()),
                None => "a port".to_string(),
            };
            let diagnostic = cx
                .diagnostic(
                    Cx::range(pattern.syntax()),
                    format!("an untyped assignment pattern connected to {port}"),
                )
                .pointing(
                    "write a typed pattern of the port's type, `T'{...}`, or connect a signal of that type",
                )
                .note("reported rejected by Synopsys VCS or RTL Architect");
            cx.report(diagnostic);
        }
    }
}

/// `type(...)` anywhere but as a type parameter's value, `var type(a) b;`,
/// was seen rejected by Synopsys VCS or RTL Architect, version unknown,
/// and not reproduced; Verilator 5.054 and slang 12.2 accept it. As a type
/// parameter's value it was not seen rejected: the default a `parameter
/// type` declares, or what a `#(...)` gives a parameter. Anywhere else,
/// declaring, casting, comparing, the rewrite every tool accepts names the
/// type, through a `typedef` or the type the operand was declared with. A
/// macro's body and its arguments are text the tree never parses, so
/// neither is reported.
pub(crate) fn type_operator(cx: &mut Cx) {
    for reference in cx.nodes::<TypeReference>() {
        if type_parameter_value(&reference) {
            continue;
        }
        let diagnostic = cx
            .diagnostic(
                Cx::range(reference.syntax()),
                "`type(...)` outside a type parameter's value",
            )
            .pointing(
                "name the type, through a `typedef` or the type the operand was declared with",
            )
            .note("reported rejected by Synopsys VCS or RTL Architect");
        cx.report(diagnostic);
    }
}

/// Whether `reference` is, inside any parentheses, the value of a type
/// parameter: its default, or what a `#(...)` gives it, by name or by
/// position.
fn type_parameter_value(reference: &TypeReference) -> bool {
    let mut node = reference.syntax().clone();
    while let Some(parent) = node.parent().filter(|it| it.kind() == PAREN_EXPR) {
        node = parent;
    }
    let Some(parent) = node.parent() else {
        return false;
    };
    match parent.kind() {
        DECLARATOR => (parent.parent())
            .and_then(ParamDecl::cast)
            .is_some_and(|decl| decl.type_token().is_some()),
        ARG => (parent.parent())
            .filter(|list| list.kind() == ARG_LIST)
            .and_then(|list| {
                std::iter::successors(list.prev_sibling_or_token(), |it| {
                    it.prev_sibling_or_token()
                })
                .find(|it| !it.kind().is_trivia())
            })
            .is_some_and(|it| it.kind() == HASH),
        _ => false,
    }
}

/// The untyped assignment pattern `expr` is, inside any number of
/// parentheses around it.
fn untyped_pattern(expr: Expr) -> Option<AssignmentPattern> {
    match expr {
        Expr::ParenExpr(it) => pattern(&it),
        Expr::AssignmentPattern(it) if it.expr().is_none() => Some(it),
        _ => None,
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
    untyped_pattern(sole(operand)?)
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
