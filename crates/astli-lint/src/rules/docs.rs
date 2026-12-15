//! The doc comments a project asks of what it declares.

use astli_syntax::SyntaxKind::{
    ATTRIBUTES, CONDITIONAL_BRANCH, CONDITIONAL_REGION, ESCAPED_IDENT, IDENT, LINE_COMMENT,
    LOCALPARAM_KW, MACRO_ARG, MACRO_BODY, MACRO_CALL, PARAM_DECL, PARAM_PORT_LIST, PARAMETER_KW,
    PORT_LIST, SEMICOLON, SPECPARAM_KW,
};
use astli_syntax::ast::{self, AstNode};
use astli_syntax::{
    SyntaxElement, SyntaxKind, SyntaxNode, SyntaxToken, comment_after, comments_above,
    first_significant, last_significant,
};
use rowan::TextRange;

use crate::rule::Cx;

/// A module, and each parameter whoever instantiates it can set, is its
/// interface, which the reader of an instance looks up; a doc comment is
/// what a documentation generator and the language server's hover show of
/// it.
pub(crate) fn missing_doc_comment(cx: &mut Cx) {
    let items = cx.options.choices("items");
    let marker = cx.options.marker("marker").to_string();
    let (modules, parameters) = (items.contains(&"module"), items.contains(&"parameter"));
    for module in cx.nodes::<ast::ModuleDecl>() {
        let module = module.syntax();
        // A macro may paste its argument into what it declares, and the
        // comments of its body are not the expansion's.
        if (module.ancestors()).any(|it| matches!(it.kind(), MACRO_ARG | MACRO_BODY)) {
            continue;
        }
        if modules {
            let trailing = (module.children_with_tokens())
                .filter_map(SyntaxElement::into_token)
                .find(|it| it.kind() == SEMICOLON);
            if !documented(module, trailing.as_ref(), &marker)
                && let Some((at, name)) = module_name(module)
            {
                let message = match name {
                    Some(name) => format!("module `{name}` without a doc comment"),
                    None => "a module without a doc comment".to_string(),
                };
                let diagnostic = cx.diagnostic(at, message);
                cx.report(diagnostic.pointing(format!("write a `{marker}` comment above it")));
            }
        }
        if parameters {
            for (decl, declarator) in overridable(module) {
                let Some(name) = declarator.name() else {
                    continue;
                };
                let last = last_significant(declarator.syntax());
                if documented(&decl, last.as_ref(), &marker) {
                    continue;
                }
                let diagnostic = cx.diagnostic(
                    name.text_range(),
                    format!("parameter `{}` without a doc comment", name.text()),
                );
                cx.report(diagnostic.pointing(format!("write a `{marker}` comment above it")));
            }
        }
    }
}

/// Whether `node` has a doc comment directly above it, or after `last` on
/// its line. Above is above its attributes, or between them and the rest.
fn documented(node: &SyntaxNode, last: Option<&SyntaxToken>, marker: &str) -> bool {
    let doc = |it: &SyntaxToken| it.kind() == LINE_COMMENT && doc_comment(it.text(), marker);
    let past_attributes = (node.children_with_tokens())
        .filter(|it| !it.kind().is_trivia() && it.kind() != ATTRIBUTES)
        .find_map(|it| match it {
            SyntaxElement::Token(token) => Some(token),
            SyntaxElement::Node(node) => first_significant(&node),
        });
    let starts = [first_significant(node), past_attributes];
    starts
        .iter()
        .flatten()
        .any(|it| comments_above(it).iter().any(doc))
        || last.and_then(comment_after).is_some_and(|it| doc(&it))
}

/// Whether the line comment `text` is a doc comment: it starts with
/// `marker`, and a marker of slashes is not followed by another, since a
/// banner of `////` rules off a section rather than documenting what is
/// below it.
fn doc_comment(text: &str, marker: &str) -> bool {
    text.strip_prefix(marker)
        .is_some_and(|rest| !(marker.ends_with('/') && rest.starts_with('/')))
}

/// Where a finding on `module` points: its name, with its text, or the
/// macro call that spells it.
fn module_name(module: &SyntaxNode) -> Option<(TextRange, Option<String>)> {
    let keyword = ast::ModuleDecl::cast(module.clone())?.keyword()?;
    for element in keyword.siblings_with_tokens(rowan::Direction::Next).skip(1) {
        match element.kind() {
            IDENT | ESCAPED_IDENT => {
                let name = element.as_token()?.text().to_string();
                return Some((element.text_range(), Some(name)));
            }
            MACRO_CALL => {
                return Some((Cx::range(element.as_node()?), None));
            }
            PARAM_PORT_LIST | PORT_LIST | SEMICOLON => return None,
            _ => {}
        }
    }
    None
}

/// The parameters of `module` whoever instantiates it can set, each with
/// the declaration it is in: each of its parameter port list but a
/// `localparam`, or without one, each `parameter` of its body.
fn overridable(module: &SyntaxNode) -> Vec<(SyntaxNode, ast::Declarator)> {
    let mut decls = Vec::new();
    match (module.children()).find(|it| it.kind() == PARAM_PORT_LIST) {
        Some(list) => {
            // An element without a keyword is of the kind the one before it
            // is.
            let mut kind = PARAMETER_KW;
            for decl in param_decls(&list) {
                kind = keyword(&decl).unwrap_or(kind);
                if kind == PARAMETER_KW {
                    decls.push(decl);
                }
            }
        }
        None => decls.extend(
            param_decls(module)
                .into_iter()
                .filter(|it| keyword(it) == Some(PARAMETER_KW)),
        ),
    }
    let mut found = Vec::new();
    for decl in decls {
        let Some(view) = ast::ParamDecl::cast(decl.clone()) else {
            continue;
        };
        found.extend(view.declarators().map(|it| (decl.clone(), it)));
    }
    found
}

/// The parameter declarations among `node`'s children, and in the branches
/// of a conditional among them.
fn param_decls(node: &SyntaxNode) -> Vec<SyntaxNode> {
    let mut found = Vec::new();
    for child in node.children() {
        match child.kind() {
            PARAM_DECL => found.push(child),
            CONDITIONAL_REGION | CONDITIONAL_BRANCH => found.extend(param_decls(&child)),
            _ => {}
        }
    }
    found
}

/// The keyword `decl` starts with, of a parameter, a `localparam` or a
/// `specparam`.
fn keyword(decl: &SyntaxNode) -> Option<SyntaxKind> {
    let keyword = ast::ParamDecl::cast(decl.clone())?.keyword()?.kind();
    matches!(keyword, PARAMETER_KW | LOCALPARAM_KW | SPECPARAM_KW).then_some(keyword)
}
