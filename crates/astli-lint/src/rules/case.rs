//! The items of a `case` statement: as written, and the values of its
//! selector each matches.

use astli_sema::{BodyId, CaseValue, Member, Node, ScopeKind, StmtId, StmtKind, SymbolKind};
use astli_syntax::SyntaxKind::{
    self, CONDITIONAL_BRANCH, CONDITIONAL_REGION, DEFAULT_KW, MACRO_CALL, PRIORITY_KW, RANDCASE_KW,
    STRING_LITERAL, UNIQUE_KW, UNIQUE0_KW, VERBATIM,
};
use astli_syntax::ast::{AstNode, CaseItem, CaseStmt};
use astli_syntax::{SyntaxNode, SyntaxToken, significant_tokens};
use rowan::TextRange;
use rustc_hash::FxHashMap;

use crate::rule::{Cx, DesignCx};

/// A value no item matches leaves every variable the `case` assigns as it
/// was, which in combinational logic is a latch. A `unique` or `unique0`
/// case says no other value occurs, so it needs no `default`.
pub(crate) fn case_missing_default(cx: &mut Cx) {
    for case in cx.nodes::<CaseStmt>() {
        let qualified =
            (case.qualifier()).is_some_and(|it| matches!(it.kind(), UNIQUE_KW | UNIQUE0_KW));
        let random = case.keyword().is_some_and(|it| it.kind() == RANDCASE_KW);
        let (Some(keyword), false, false) = (case.keyword(), qualified, random) else {
            continue;
        };
        let arms = arms(case.syntax());
        // A macro call among the items, or items left unparsed, may be the
        // `default`.
        if arms.hidden || arms.items.iter().any(|(item, _)| default(item).is_some()) {
            continue;
        }
        let diagnostic = cx
            .diagnostic(keyword.text_range(), "`case` without a `default` item")
            .pointing("add `default:`, or make it `unique case` if no other value occurs")
            .note("a value no item matches leaves what the `case` assigns unchanged, which in combinational logic is a latch");
        cx.report(diagnostic);
    }
}

/// Two items with the same label: the second is never taken. Labels are
/// compared as written, spacing aside, so `1` and `'d1` are not found to be
/// the same.
pub(crate) fn duplicate_case_item(cx: &mut Cx) {
    for case in cx.nodes::<CaseStmt>() {
        // A `randcase`'s labels are weights, which may repeat.
        if case.keyword().is_some_and(|it| it.kind() == RANDCASE_KW) {
            continue;
        }
        let arms = arms(case.syntax());
        let mut seen: FxHashMap<String, Vec<(TextRange, &[SyntaxNode])>> = FxHashMap::default();
        for (item, branches) in &arms.items {
            for label in item.exprs() {
                let range = Cx::range(label.syntax());
                let earlier = seen.entry(spelled(label.syntax())).or_default();
                let first = earlier
                    .iter()
                    .find(|(_, before)| !exclusive(before, branches))
                    .map(|(first, _)| *first);
                if let Some(first) = first {
                    let text = &cx.tree.source()[range];
                    let diagnostic = cx
                        .diagnostic(range, format!("`{text}` is already an item of this `case`"))
                        .pointing("never matched here")
                        .label(cx.tree.span(first), "matched here first");
                    cx.report(diagnostic);
                }
                earlier.push((range, branches));
            }
        }
    }
}

/// A `case`'s items, including those inside `` `ifdef `` branches, each with
/// the branches it stands in, outermost first.
struct Arms {
    items: Vec<(CaseItem, Vec<SyntaxNode>)>,
    /// Whether a macro call or an unparsed run stands among them.
    hidden: bool,
}

fn arms(case: &SyntaxNode) -> Arms {
    fn walk(node: &SyntaxNode, branches: &mut Vec<SyntaxNode>, arms: &mut Arms) {
        for child in node.children() {
            match child.kind() {
                CONDITIONAL_REGION => walk(&child, branches, arms),
                CONDITIONAL_BRANCH => {
                    branches.push(child.clone());
                    walk(&child, branches, arms);
                    branches.pop();
                }
                MACRO_CALL | VERBATIM => arms.hidden = true,
                _ => {
                    if let Some(item) = CaseItem::cast(child) {
                        arms.items.push((item, branches.clone()));
                    }
                }
            }
        }
    }
    let mut arms = Arms {
        items: Vec::new(),
        hidden: false,
    };
    walk(case, &mut Vec::new(), &mut arms);
    arms
}

/// Whether two items stand in different branches of one `` `ifdef ``, so no
/// build has both.
fn exclusive(one: &[SyntaxNode], other: &[SyntaxNode]) -> bool {
    one.iter().any(|mine| {
        other
            .iter()
            .any(|theirs| mine != theirs && mine.parent() == theirs.parent())
    })
}

fn default(item: &CaseItem) -> Option<SyntaxToken> {
    (item.syntax().children_with_tokens())
        .filter_map(|element| element.into_token())
        .find(|token| token.kind() == DEFAULT_KW)
}

/// A node's tokens without trivia, run together: the same label whatever
/// its spacing, which a number may have inside it (`2 'd 1`). Only a string
/// keeps its spaces.
fn spelled(node: &SyntaxNode) -> String {
    let mut text = String::new();
    let tokens = significant_tokens(node);
    for token in tokens {
        match token.kind() {
            STRING_LITERAL => text.push_str(token.text()),
            _ => text.extend(token.text().chars().filter(|c| !c.is_whitespace())),
        }
    }
    text
}

/// A value no item matches leaves what the `case` assigns unchanged, a
/// latch in combinational logic, and in a `unique` or `priority` case is a
/// violation at run time. Only an enum's members, and the values of an
/// integral selector of at most 16 bits, are counted, at the definition's
/// defaults; a `case` with an item sema cannot evaluate is not reported.
pub(crate) fn case_incomplete(cx: &mut DesignCx) {
    let hir = cx.hir();
    for (stmt, body) in design_cases(cx) {
        let StmtKind::Case {
            qualifier,
            keyword,
            selector: Some(selector),
            items,
            ..
        } = &hir[stmt].kind
        else {
            continue;
        };
        if items.iter().any(|item| item.labels.is_empty()) {
            continue;
        }
        let Some(coverage) = cx.elaboration.coverage(body, stmt) else {
            continue;
        };
        let Some(value) = coverage.unmatched() else {
            continue;
        };
        let note = match qualifier {
            Some(UNIQUE_KW | PRIORITY_KW) => {
                "a `unique` or `priority` case that matches no item is a violation at run time"
            }
            _ => {
                "a value no item matches leaves what the `case` assigns unchanged, which in combinational logic is a latch"
            }
        };
        let message = format!(
            "no item of this `{}` matches `{}`",
            spelling(*keyword),
            spelled_value(cx, &value)
        );
        let diagnostic = (cx.diagnostic(hir[*selector].span, message))
            .pointing("add an item for it, or `default:`")
            .note(note);
        cx.report(diagnostic);
    }
}

/// Each `case` statement of the file's processes and subroutines, but a
/// class's, with the body at whose defaults it is evaluated, in the order
/// lowered.
fn design_cases(cx: &DesignCx) -> Vec<(StmtId, BodyId)> {
    let hir = cx.hir();
    let mut found = Vec::new();
    for (scope, it) in hir.scopes() {
        if hir.enclosing(scope, ScopeKind::Class).is_some() {
            continue;
        }
        let body = cx.elaboration.body_at(cx.file, scope);
        let mut stack = Vec::new();
        for member in &it.members {
            match member {
                Member::Process(process) => stack.push(process.body),
                Member::Declare(symbol) => {
                    if let SymbolKind::Subroutine { body, .. } = &hir[*symbol].kind {
                        stack.extend(body);
                    }
                }
                _ => {}
            }
        }
        while let Some(stmt) = stack.pop() {
            if let StmtKind::Case { .. } = hir[stmt].kind {
                found.push((stmt, body));
            }
            hir.stmt_children(stmt, |child| {
                if let Node::Stmt(child) = child {
                    stack.push(child);
                }
            });
        }
    }
    found.sort_by_key(|(stmt, _)| *stmt);
    found
}

/// A value as a label would match it: a member by its name, a number in
/// binary, or past 8 bits in hexadecimal.
fn spelled_value(cx: &DesignCx, value: &CaseValue) -> String {
    match value {
        CaseValue::Member(member) => cx.design().symbol(*member).name.text.to_string(),
        CaseValue::Bits(bits) => {
            let width = bits.width() as usize;
            let raw = bits.to_u64().unwrap_or(0);
            match width <= 8 {
                true => format!("{width}'b{raw:0width$b}"),
                false => format!("{width}'h{raw:0digits$x}", digits = width.div_ceil(4)),
            }
        }
    }
}

/// `case`, `casez` or `casex`; or a qualifier.
fn spelling(keyword: SyntaxKind) -> &'static str {
    keyword.keyword_text().unwrap_or("case")
}
