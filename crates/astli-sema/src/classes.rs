//! What a class declares against the rules for classes: an abstract one's
//! `pure` members, a body an `extern` announces, the built-in methods, and
//! where a `randc` variable may stand; and the names of types no scope
//! defines, or that lack the parameters their class has.

use astli_syntax::SyntaxKind::{self, *};
use astli_text::Diagnostic;
use rustc_hash::FxHashSet;

use crate::built::{Built, Fate};
use crate::design::{Design, FileId, SymbolRef};
use crate::diagnostics;
use crate::hir::*;
use crate::resolve::Resolution;

/// The methods every class has and none may declare.
const BUILT_IN: &[&str] = &["randomize", "rand_mode", "constraint_mode"];

/// The errors in what `file` declares of classes, and in what it asks of
/// them by name.
pub(crate) fn classes(design: &Design, file: FileId, built: Option<&Built>) -> Vec<Diagnostic> {
    let hir = &design[file];
    let mut found = Vec::new();
    for (id, symbol) in hir.symbols() {
        let at = SymbolRef { file, symbol: id };
        let mut problems = Vec::new();
        match &symbol.kind {
            SymbolKind::Class(class) => {
                members(design, at, class, &mut problems);
                if class.qualifier.is_none() {
                    left_pure(design, at, class, &mut problems);
                }
            }
            // A name's table keeps a forward typedef only while nothing
            // defines it.
            SymbolKind::Forward
                if design.declared(file, symbol.scope, &symbol.name.text) == Some(id)
                    && !elsewhere(design, file, symbol.scope, &symbol.name.text) =>
            {
                problems.push(diagnostics::undefined_type(&symbol.name));
            }
            _ => {}
        }
        if problems.is_empty() {
            continue;
        }
        let fate = Fate::of(design, file, symbol.scope, built);
        if fate != Fate::Never {
            found.extend(problems.into_iter().map(|it| fate.told(it)));
        }
    }

    for (_, stmt) in hir.stmts() {
        if let StmtKind::Constraint { keyword, exprs } = &stmt.kind
            && matches!(keyword, SOFT_KW | SOLVE_KW)
        {
            for &expr in exprs {
                randc(design, file, expr, &mut found);
            }
        }
    }
    for (_, expr) in hir.exprs() {
        match &expr.kind {
            ExprKind::Dist { expr, .. } => randc(design, file, *expr, &mut found),
            ExprKind::Scoped { base, name } => {
                let names = design.names(file);
                if let Some(Resolution::Declared(at)) = names.expr(*base)
                    && let SymbolKind::Class(class) = &design.symbol(at).kind
                    && !class.parameters.is_empty()
                    && !names.is_own_class(*base)
                {
                    let class = &design.symbol(at).name.text;
                    let at = hir[*base].span;
                    found.push(diagnostics::unspecialized_class(class, &name.text, at));
                }
            }
            _ => {}
        }
    }
    found
}

/// What the members `class` declares itself get wrong.
fn members(design: &Design, at: SymbolRef, class: &Class, found: &mut Vec<Diagnostic>) {
    let hir = &design[at.file];
    let name = &hir[at.symbol].name.text;
    let scope = &hir[class.scope];
    // Those with a body, in the class or outside it.
    let mut defined: FxHashSet<&str> = FxHashSet::default();
    for member in &scope.members {
        let Member::Declare(id) = member else {
            continue;
        };
        let member = &hir[*id];
        match member.kind {
            SymbolKind::Subroutine { prototype, .. } => {
                if !prototype {
                    defined.insert(&member.name.text);
                }
                let first = design.declared(at.file, class.scope, &member.name.text);
                if BUILT_IN.contains(&&*member.name.text) && first == Some(*id) {
                    found.push(diagnostics::built_in_method(&member.name));
                }
            }
            SymbolKind::Constraint(Some(_)) => {
                defined.insert(&member.name.text);
            }
            _ => {}
        }
    }
    for &(id, keyword) in &class.qualifiers {
        let member = &hir[id];
        match keyword {
            PURE_KW if class.qualifier.is_none() => {
                found.push(diagnostics::pure_in_concrete(name, &member.name));
            }
            EXTERN_KW
                if !defined.contains(&*member.name.text)
                    && !scope.opaque
                    && !elsewhere(design, at.file, hir[at.symbol].scope, &member.name.text) =>
            {
                found.push(diagnostics::missing_body(name, &member.name));
            }
            _ => {}
        }
    }
}

/// Whether what declares or defines `name` for `scope` may be where sema
/// does not see it there, or in another file of the compilation unit.
fn elsewhere(design: &Design, file: FileId, scope: ScopeId, name: &str) -> bool {
    let hir = &design[file];
    let unit = || design.unit_declares(file, name, true).is_some() || design.spelled_opaque(name);
    hir[scope].opaque || (scope == hir.root() && unit())
}

/// What `class`, which is not abstract, inherits `pure` and leaves so.
/// Nothing is said of what a class it extends may define where sema does
/// not see it.
fn left_pure(design: &Design, at: SymbolRef, class: &Class, found: &mut Vec<Diagnostic>) {
    let mut told = FxHashSet::default();
    // Those `class` extends and implements, the nearest first.
    let mut bases = design.bases(at);
    let mut next = 0;
    while let Some(&base) = bases.get(next) {
        next += 1;
        for further in design.bases(base) {
            if !bases.contains(&further) {
                bases.push(further);
            }
        }
        let symbol = design.symbol(base);
        let SymbolKind::Class(from) = &symbol.kind else {
            continue;
        };
        let pure = (from.qualifiers.iter()).filter(|(_, keyword)| *keyword == PURE_KW);
        for (member, _) in pure {
            let name = &design[base.file][*member].name.text;
            let left = match design.class_member(at, name) {
                Resolution::Undeclared(_) => true,
                Resolution::Declared(nearest) => is_written(design, nearest, PURE_KW),
                _ => false,
            };
            // Its own is told as such.
            let own = design.declared(at.file, class.scope, name).is_some();
            if left && !own && told.insert(name) {
                let class = &design.symbol(at).name;
                found.push(diagnostics::left_pure(class, name, &symbol.name.text));
            }
        }
    }
}

/// Tells each `randc` variable `expr` names.
fn randc(design: &Design, file: FileId, expr: ExprId, found: &mut Vec<Diagnostic>) {
    let hir = &design[file];
    if let Some(Resolution::Declared(at)) = design.names(file).expr(expr)
        && is_written(design, at, RANDC_KW)
    {
        let name = &design.symbol(at).name.text;
        found.push(diagnostics::invalid_randc(name, hir[expr].span));
    }
    hir.expr_children(expr, |child| {
        if let Node::Expr(child) = child {
            randc(design, file, child, found);
        }
    });
}

/// Whether `at` is a member of a class, with `keyword` written before it.
fn is_written(design: &Design, at: SymbolRef, keyword: SyntaxKind) -> bool {
    let hir = &design[at.file];
    let class = hir[hir[at.symbol].scope]
        .owner
        .map(|owner| &hir[owner].kind);
    matches!(class, Some(SymbolKind::Class(class)) if class.is_written(at.symbol, keyword))
}
