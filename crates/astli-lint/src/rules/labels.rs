//! The label after a construct's closing keyword, `endmodule : name`.

use astli_syntax::SyntaxKind::{
    self, CHECKER_DECL, CLASS_DECL, COLON, CONFIG_DECL, ENDCHECKER_KW, ENDCLASS_KW, ENDCONFIG_KW,
    ENDFUNCTION_KW, ENDINTERFACE_KW, ENDMODULE_KW, ENDPACKAGE_KW, ENDPRIMITIVE_KW, ENDPROGRAM_KW,
    ENDTASK_KW, ESCAPED_IDENT, FUNCTION_DECL, IDENT, INTERFACE_DECL, MACRO_ARG, MACRO_BODY,
    MACRO_CALL, MODULE_DECL, NEW_KW, PACKAGE_DECL, PROGRAM_DECL, SEMICOLON, TASK_DECL, TICK_IDENT,
    UDP_DECL,
};
use astli_syntax::{SyntaxElement, SyntaxNode, SyntaxToken};
use rowan::TextRange;

use crate::rule::Cx;

/// Each construct the rule asks a label of, with its closing keyword.
const CLOSED: &[(SyntaxKind, SyntaxKind)] = &[
    (MODULE_DECL, ENDMODULE_KW),
    (INTERFACE_DECL, ENDINTERFACE_KW),
    (PROGRAM_DECL, ENDPROGRAM_KW),
    (PACKAGE_DECL, ENDPACKAGE_KW),
    (CLASS_DECL, ENDCLASS_KW),
    (FUNCTION_DECL, ENDFUNCTION_KW),
    (TASK_DECL, ENDTASK_KW),
    (CHECKER_DECL, ENDCHECKER_KW),
    (UDP_DECL, ENDPRIMITIVE_KW),
    (CONFIG_DECL, ENDCONFIG_KW),
];

/// A closing keyword far from its construct's header says nothing of which
/// construct it closes; a label naming it does, and the parser holds the
/// label to the name.
pub(crate) fn end_label(cx: &mut Cx) {
    let kinds: Vec<SyntaxKind> = CLOSED.iter().map(|(kind, _)| *kind).collect();
    for decl in cx.kinds(&kinds) {
        // A macro may paste its argument into the name, and the tree does not
        // say whether it does.
        if (decl.ancestors()).any(|it| matches!(it.kind(), MACRO_ARG | MACRO_BODY)) {
            continue;
        }
        let Some(&(_, closer)) = CLOSED.iter().find(|(kind, _)| *kind == decl.kind()) else {
            continue;
        };
        // A prototype has no closing keyword, nor has a module a vendor
        // encrypted through its `endmodule`.
        let mut tokens = (decl.children_with_tokens())
            .filter_map(SyntaxElement::into_token)
            .filter(|token| !token.kind().is_trivia())
            .skip_while(|token| token.kind() != closer);
        let Some(end) = tokens.next() else {
            continue;
        };
        if tokens.next().is_some_and(|it| it.kind() == COLON) {
            continue;
        }
        let keyword = end.text();
        let name = name(&decl);
        let diagnostic = match &name {
            Some(name) => cx
                .diagnostic(end.text_range(), format!("`{keyword}` without its label"))
                .pointing(format!("write `{keyword} : {name}`")),
            None => cx.diagnostic(end.text_range(), format!("`{keyword}` without its label")),
        };
        // An escaped name ends at a blank, which the label would have to
        // keep; one a macro expands to is the macro's to spell.
        let diagnostic = match name.filter(|it| matches!(it.kind(), IDENT | NEW_KW)) {
            Some(name) => {
                let at = TextRange::empty(end.text_range().end());
                diagnostic.fix(cx.span(at), format!(" : {}", name.text()))
            }
            None => diagnostic,
        };
        cx.report(diagnostic);
    }
}

/// The name `decl`'s header gives, the last of a qualified one, as
/// `C::name`: none where a macro stands for it.
fn name(decl: &SyntaxNode) -> Option<SyntaxToken> {
    let mut name = None;
    for element in decl.children_with_tokens() {
        match element {
            SyntaxElement::Token(token) => match token.kind() {
                SEMICOLON => break,
                TICK_IDENT => name = None,
                IDENT | ESCAPED_IDENT | NEW_KW => name = Some(token),
                _ => {}
            },
            SyntaxElement::Node(node) if node.kind() == MACRO_CALL => name = None,
            SyntaxElement::Node(_) => {}
        }
    }
    name
}
