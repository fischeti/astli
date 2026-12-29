//! Declarations, and what the `=` in one means.

use astli_sema::{Member, SymbolKind};
use astli_syntax::SyntaxKind::{
    ATTRIBUTES, AUTOMATIC_KW, BLOCK, CHECKER_DECL, CLASS_DECL, COLON_COLON, CONST_KW,
    FUNCTION_DECL, FUNCTION_KW, GENVAR_KW, INTERFACE_DECL, MODULE_DECL, PACKAGE_DECL,
    PROCEDURAL_BLOCK, PROGRAM_DECL, STATIC_KW, TASK_DECL, TASK_KW, VAR_KW,
};
use astli_syntax::ast::{AstNode, VarDecl};
use astli_syntax::{SyntaxNode, significant_tokens};
use rowan::{NodeOrToken, TextRange};

use crate::rule::{Cx, DesignCx};
use crate::rules::generate::scope;
use crate::rules::unused::declared;

/// A name nothing declares, connected to a port or assigned continuously,
/// declares a one-bit net: legal, and almost always a misspelling or a
/// declaration forgotten. Reported where it declares the net, its first
/// use, unless a macro wrote it, which its user can change only in the
/// macro. Nor where `check` reports the name already: under
/// `` `default_nettype none ``, where it declares nothing, and where a
/// declaration below in the same scope declares it a second time.
pub(crate) fn implicit_net(cx: &mut DesignCx) {
    let design = cx.design();
    let hir = cx.hir();
    let nets = declared(cx, |kind| matches!(kind, SymbolKind::Net(_)));
    for symbol in nets.into_iter().filter(|&it| design.is_implicit(it)) {
        let net = design.symbol(symbol);
        let name = &net.name;
        let redeclared = (hir[net.scope].members.iter())
            .any(|member| matches!(member, Member::Declare(it) if hir[*it].name.text == name.text));
        if redeclared || cx.written_by_macro(name.span) {
            continue;
        }
        let message = format!("`{}` is declared implicitly, as a one-bit net", name.text);
        cx.report(cx.diagnostic(name.span, message));
    }
}

/// A variable's `=` in a design element sets its value once, before time
/// starts, and nothing drives it after: simulation keeps the value, and
/// synthesis for silicon, which has no time zero, drops it. A net's `=`
/// looks the same and is a continuous assignment. A `const` is left out:
/// nothing else may set it, so tools take it for the constant it is.
///
/// A name that is a user-defined `nettype` is taken for a variable's type:
/// telling them apart needs the name resolved.
pub(crate) fn variable_initializer(cx: &mut Cx) {
    for decl in cx.nodes::<VarDecl>() {
        // A `genvar`'s `=` is its loop's start, and no variable's either.
        let other = decl
            .syntax()
            .children_with_tokens()
            .filter_map(|element| element.into_token())
            .any(|token| {
                token.kind().is_net_type() || matches!(token.kind(), GENVAR_KW | CONST_KW)
            });
        let design = scope(decl.syntax())
            .is_some_and(|it| matches!(it.kind(), MODULE_DECL | INTERFACE_DECL));
        if other || !design {
            continue;
        }
        for declarator in decl.declarators() {
            let (Some(name), Some(_)) = (declarator.name(), declarator.init()) else {
                continue;
            };
            let message = format!(
                "`{}` has an initial value, which synthesis ignores",
                name.text()
            );
            let diagnostic = cx
                .diagnostic(Cx::range(declarator.syntax()), message)
                .pointing("make it a `localparam`, or drive it with `assign`");
            cx.report(diagnostic);
        }
    }
}

/// A variable declared in a procedural block or a routine is static unless
/// it, the routine or the design element holding them says otherwise, so
/// its `=` sets it once, before time starts, rather than each time the block
/// is entered. It reads as the second, so the standard asks for `static` to
/// say the first was meant.
pub(crate) fn explicit_static(cx: &mut Cx) {
    for decl in cx.nodes::<VarDecl>() {
        let node = decl.syntax();
        // Declared in a block or a routine's body, and not, say, a `for`
        // loop's header, whose variable is automatic.
        let procedural = (node.parent())
            .is_some_and(|it| matches!(it.kind(), BLOCK | FUNCTION_DECL | TASK_DECL));
        let lifetime =
            (node.children_with_tokens()).any(|it| matches!(it.kind(), STATIC_KW | AUTOMATIC_KW));
        if !procedural || lifetime || !static_by_default(node) {
            continue;
        }
        // The lifetime goes after `const` and `var`, and before the type.
        let at = (node.children_with_tokens())
            .filter(|it| !it.kind().is_trivia())
            .find(|it| !matches!(it.kind(), ATTRIBUTES | CONST_KW | VAR_KW))
            .and_then(|it| match it {
                NodeOrToken::Token(token) => Some(token),
                NodeOrToken::Node(node) => significant_tokens(&node).next(),
            })
            .map(|token| TextRange::empty(token.text_range().start()));
        let mut fix = at;
        for declarator in decl.declarators() {
            let (Some(name), Some(_)) = (declarator.name(), declarator.init()) else {
                continue;
            };
            let message = format!(
                "`{}` is static, so it is given its value once, not on each entry",
                name.text()
            );
            let mut diagnostic = cx
                .diagnostic(Cx::range(declarator.syntax()), message)
                .pointing("write `static` to say so, or `automatic` to set it on each entry");
            // One `static` covers every variable the declaration names.
            if let Some(at) = fix.take() {
                diagnostic = diagnostic.fix(cx.span(at), "static ");
            }
            cx.report(diagnostic);
        }
    }
}

/// Whether a variable declared in the block or routine `node` is in is
/// static unless it says otherwise. A routine's lifetime is its own, if it
/// says one, and a method's is automatic; otherwise the design element's
/// that holds the block or routine, which is static unless it says
/// `automatic`.
fn static_by_default(node: &SyntaxNode) -> bool {
    let Some(scope) = (node.ancestors())
        .find(|it| matches!(it.kind(), PROCEDURAL_BLOCK | FUNCTION_DECL | TASK_DECL))
    else {
        return false;
    };
    if scope.kind() != PROCEDURAL_BLOCK {
        // A `static` before the keyword is a method's qualifier; the
        // lifetime follows the keyword.
        let lifetime = (significant_tokens(&scope)
            .filter(|it| it.parent().as_ref() == Some(&scope)))
        .skip_while(|it| !matches!(it.kind(), FUNCTION_KW | TASK_KW))
        .nth(1);
        match lifetime.map(|it| it.kind()) {
            Some(AUTOMATIC_KW) => return false,
            Some(STATIC_KW) => return true,
            _ => {}
        }
        // A method defined out of its class, as `C::f`.
        if (scope.children_with_tokens()).any(|it| it.kind() == COLON_COLON) {
            return false;
        }
    }
    let unit = (scope.ancestors()).find(|it| {
        matches!(
            it.kind(),
            CLASS_DECL | MODULE_DECL | INTERFACE_DECL | PROGRAM_DECL | PACKAGE_DECL | CHECKER_DECL
        )
    });
    match unit {
        Some(unit) if unit.kind() == CLASS_DECL => false,
        Some(unit) => !(unit.children_with_tokens()).any(|it| it.kind() == AUTOMATIC_KW),
        None => true,
    }
}
