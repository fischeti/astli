//! What is declared and never used: signals, parameters, types,
//! subroutines, genvars, imports.
//!
//! Only in a module, interface or program, but for the arguments and
//! variables of a subroutine, which are its own wherever it stands: what a
//! package declares is for whatever imports it. A name the rule's `ignore` patterns match, by
//! default one containing `unused`, says it is meant not to be, as the
//! `unused_` signals that silence other tools do. A declaration a macro
//! wrote can be changed only in the macro, so it is not reported.

use astli_sema::{
    Design, Hir, Member, Resolution, ScopeId, ScopeKind, SymbolKind, SymbolRef, TypeKind,
};
use astli_syntax::SyntaxKind::{
    self, INPUT_KW, INTERFACE_KW, MODULE_KW, PACKAGE_KW, PROGRAM_KW, TASK_KW,
};
use rustc_hash::FxHashSet;

use crate::rule::DesignCx;

/// A net, variable or input port that nothing reads.
pub(crate) fn unused_signal(cx: &mut DesignCx) {
    let read = read(cx);
    let hir = cx.hir();
    let within = |id| {
        // A package's, or one outside any definition.
        let outside = match definition(hir, id) {
            Some(keyword) => keyword == PACKAGE_KW,
            None => hir.enclosing(id, ScopeKind::Definition).is_none(),
        };
        in_design(hir, id) || (outside && hir.enclosing(id, ScopeKind::Subroutine).is_some())
    };
    for symbol in declared_within(cx, within, |kind| match kind {
        SymbolKind::Net(_) | SymbolKind::Variable(_) => true,
        SymbolKind::Port(port) => port.direction == Some(INPUT_KW),
        _ => false,
    }) {
        let name = &cx.design().symbol(symbol).name;
        if !read.contains(&symbol) && !cx.linter.remote(symbol).0 && !excused(cx, symbol) {
            let what = match cx.design().symbol(symbol).kind {
                SymbolKind::Port(_) => "input",
                _ => "signal",
            };
            cx.report(cx.diagnostic(name.span, format!("{what} `{}` is never read", name.text)));
        }
    }
}

/// A parameter that nothing reads.
pub(crate) fn unused_parameter(cx: &mut DesignCx) {
    let read = read(cx);
    for symbol in declared(cx, |kind| matches!(kind, SymbolKind::Parameter(_))) {
        let name = &cx.hir()[symbol.symbol].name;
        if !read.contains(&symbol) && !cx.linter.remote(symbol).0 && !excused(cx, symbol) {
            let message = format!("parameter `{}` is never used", name.text);
            cx.report(cx.diagnostic(name.span, message));
        }
    }
}

/// A typedef, or an enum, struct or union type one declares, that no name
/// uses. An enum is used by its members as well: a type written once to name
/// constants is no leftover.
///
/// A type an included file declares is not reported: a header of types is
/// shared by its includers, and one that does not use all of it is no
/// leftover.
pub(crate) fn unused_type(cx: &mut DesignCx) {
    let named = named(cx);
    let hir = cx.hir();
    for symbol in declared(cx, |kind| matches!(kind, SymbolKind::Typedef(_))) {
        let SymbolKind::Typedef(ty) = &hir[symbol.symbol].kind else {
            continue;
        };
        let members = match ty.kind {
            TypeKind::Enum(id) => hir[id].members.as_slice(),
            _ => &[],
        };
        let used = |symbol| named.contains(&symbol) || cx.linter.named_elsewhere(symbol);
        let mut members = members.iter().map(|&member| SymbolRef {
            file: cx.file,
            symbol: member,
        });
        if used(symbol) || members.any(used) || in_header(cx, symbol) || excused(cx, symbol) {
            continue;
        }
        let name = &hir[symbol.symbol].name;
        let message = format!("type `{}` is never used", name.text);
        cx.report(cx.diagnostic(name.span, message));
    }
}

/// A function or task that nothing calls, names, or exports through a
/// modport or DPI.
///
/// One an included file declares is not reported: a header of helpers is
/// shared by its includers, and one that does not call all of them is no
/// leftover.
pub(crate) fn unused_subroutine(cx: &mut DesignCx) {
    let named = named(cx);
    let hir = cx.hir();
    // A DPI `export` declares the name again, without a body, in the scope
    // of the subroutine it exports.
    let exported: FxHashSet<(ScopeId, &str)> = (hir.symbols())
        .filter(|(_, symbol)| {
            matches!(
                symbol.kind,
                SymbolKind::Subroutine {
                    prototype: true,
                    ..
                }
            )
        })
        .map(|(_, symbol)| (symbol.scope, &*symbol.name.text))
        .collect();
    let wanted = |kind: &SymbolKind| {
        matches!(
            kind,
            SymbolKind::Subroutine {
                prototype: false,
                ..
            }
        )
    };
    for symbol in declared(cx, wanted) {
        let SymbolKind::Subroutine { keyword, .. } = hir[symbol.symbol].kind else {
            continue;
        };
        let name = &hir[symbol.symbol].name;
        if named.contains(&symbol)
            || cx.linter.named_elsewhere(symbol)
            || exported.contains(&(hir[symbol.symbol].scope, &*name.text))
            || in_header(cx, symbol)
            || excused(cx, symbol)
        {
            continue;
        }
        let what = match keyword {
            TASK_KW => "task",
            _ => "function",
        };
        let message = format!("{what} `{}` is never called", name.text);
        cx.report(cx.diagnostic(name.span, message));
    }
}

/// A `genvar` that no loop header uses. One a loop declares in its header
/// is that loop's.
pub(crate) fn unused_genvar(cx: &mut DesignCx) {
    let accessed: FxHashSet<SymbolRef> = cx.accesses.iter().map(|access| access.symbol).collect();
    let wanted = |kind: &SymbolKind| matches!(kind, SymbolKind::Genvar(None));
    for symbol in declared(cx, wanted) {
        let remote = cx.linter.remote(symbol);
        if accessed.contains(&symbol) || remote.0 || remote.1 || excused(cx, symbol) {
            continue;
        }
        let name = &cx.hir()[symbol.symbol].name;
        let message = format!("genvar `{}` is never used", name.text);
        cx.report(cx.diagnostic(name.span, message));
    }
}

/// An import nothing in the file uses: no name it brings resolves to one of
/// its package's members.
///
/// Whether a use goes through this import or another of the same package is
/// not told apart, so of two imports of one package in a file, one used
/// keeps both quiet.
pub(crate) fn unused_import(cx: &mut DesignCx) {
    let hir = cx.hir();
    let used = brought(cx);
    for (id, scope) in hir.scopes() {
        if !matches!(
            definition(hir, id),
            Some(MODULE_KW | INTERFACE_KW | PROGRAM_KW | PACKAGE_KW)
        ) {
            continue;
        }
        let exported = |package: &str| {
            scope.members.iter().any(|member| {
                matches!(member, Member::Import(it)
                    if it.export && (&*it.package.text == package || &*it.package.text == "*"))
            })
        };
        for member in &scope.members {
            let Member::Import(import) = member else {
                continue;
            };
            let package = &*import.package.text;
            if import.export || exported(package) || !complete(cx, package) {
                continue;
            }
            let at = import.item.as_ref().unwrap_or(&import.package);
            if cx.written_by_macro(at.span) {
                continue;
            }
            match &import.item {
                Some(item) if !used.contains(&(package, &*item.text)) => {
                    let message = format!("`{package}::{}` is imported and never used", item.text);
                    cx.report(cx.diagnostic(item.span, message));
                }
                None if !used.iter().any(|(it, _)| *it == package) => {
                    let message = format!("nothing imported from `{package}` is used");
                    cx.report(cx.diagnostic(import.package.span, message));
                }
                _ => {}
            }
        }
    }
}

/// The symbols a name in the file resolves to, however it is used: a type
/// by a declaration, a subroutine by a call; through generate arms that
/// share a name, in each arm.
fn named(cx: &DesignCx) -> FxHashSet<SymbolRef> {
    let mut named = FxHashSet::default();
    for (id, _) in cx.hir().exprs() {
        if let Some(Resolution::Declared(symbol)) = cx.names.expr(id) {
            named.insert(symbol);
        }
        named.extend(cx.names.arms(id));
    }
    named
}

/// The symbols of the file something reads.
fn read(cx: &DesignCx) -> FxHashSet<SymbolRef> {
    (cx.accesses.iter())
        .filter(|access| access.read)
        .map(|access| access.symbol)
        .collect()
}

/// The symbols of the file's modules, interfaces and programs whose kind
/// `wanted` says, as [`declared_within`] has them.
pub(super) fn declared(cx: &DesignCx, wanted: impl Fn(&SymbolKind) -> bool) -> Vec<SymbolRef> {
    declared_within(cx, |id| in_design(cx.hir(), id), wanted)
}

/// Whether `scope` is in a module, an interface or a program.
fn in_design(hir: &Hir, scope: ScopeId) -> bool {
    matches!(
        definition(hir, scope),
        Some(MODULE_KW | INTERFACE_KW | PROGRAM_KW)
    )
}

/// The symbols of the file's scopes `within` says whose kind `wanted` says,
/// the nets names declare by their use among them; not the ports of a
/// prototype, a subroutine's or an `extern` definition's, which has no body
/// to use them, nor what a class holds, which any file may reach through a
/// handle and a class extending it may use.
fn declared_within(
    cx: &DesignCx,
    within: impl Fn(ScopeId) -> bool,
    wanted: impl Fn(&SymbolKind) -> bool,
) -> Vec<SymbolRef> {
    let hir = cx.hir();
    let held = |id: ScopeId| {
        let prototype = hir[id].owner.is_some_and(|owner| {
            matches!(
                hir[owner].kind,
                SymbolKind::Subroutine {
                    prototype: true,
                    ..
                } | SymbolKind::Definition {
                    prototype: true,
                    ..
                }
            )
        });
        hir.enclosing(id, ScopeKind::Class).is_none() && !prototype && within(id)
    };
    let mut found = Vec::new();
    for (id, scope) in hir.scopes() {
        if !held(id) {
            continue;
        }
        for member in &scope.members {
            if let Member::Declare(symbol) = member
                && wanted(&hir[*symbol].kind)
            {
                found.push(SymbolRef {
                    file: cx.file,
                    symbol: *symbol,
                });
            }
        }
    }
    for (symbol, net) in cx.names.implicit() {
        if held(net.scope) && wanted(&net.kind) {
            found.push(SymbolRef {
                file: cx.file,
                symbol,
            });
        }
    }
    found
}

/// Whether `symbol` is not to be reported however unused: named as the
/// rule's `ignore` says, or [`unseen`].
fn excused(cx: &DesignCx, symbol: SymbolRef) -> bool {
    let name = &cx.design().symbol(symbol).name;
    (cx.options.patterns("ignore").iter()).any(|it| it.matches_ignoring_case(&name.text))
        || unseen(cx, symbol)
}

/// Whether `symbol`'s name is written in an included file rather than the
/// one linted.
fn in_header(cx: &DesignCx, symbol: SymbolRef) -> bool {
    let at = cx.hir()[symbol.symbol].name.span;
    cx.origins.included_from(at.src_id).is_some()
}

/// Whether `symbol` may be read or written where resolution does not
/// reach, or a macro wrote it, which its user can change only in the macro:
/// either way, what the design shows of its uses is not to be judged.
pub(super) fn unseen(cx: &DesignCx, symbol: SymbolRef) -> bool {
    let name = &cx.design().symbol(symbol).name;
    cx.written_by_macro(name.span) || cx.linter.maybe_used(cx.file, &name.text)
}

/// The keyword of the definition `scope` is in, if any, and if no envelope
/// encrypts it: the plaintext may read, drive or import anything in it.
pub(super) fn definition(hir: &Hir, scope: ScopeId) -> Option<SyntaxKind> {
    let owner = hir[hir.enclosing(scope, ScopeKind::Definition)?].owner?;
    match hir[owner].kind {
        SymbolKind::Definition {
            keyword, encrypted, ..
        } => (!encrypted).then_some(keyword),
        _ => None,
    }
}

/// Each package member a name in the file resolves to, as its package and
/// name: what the file's imports bring in and it uses. A `pkg::name` does
/// not count, since it needs no import.
fn brought<'a>(cx: &DesignCx<'a, '_>) -> FxHashSet<(&'a str, &'a str)> {
    let hir = cx.hir();
    let mut found = FxHashSet::default();
    let mut add = |resolution: Option<Resolution>| {
        if let Some(Resolution::Declared(symbol)) = resolution
            && let Some(package) = package_of(cx.design(), symbol)
        {
            found.insert((package, &*cx.design().symbol(symbol).name.text));
        }
    };
    for (id, expr) in hir.exprs() {
        if let astli_sema::ExprKind::Name(_) | astli_sema::ExprKind::Loose(_) = expr.kind {
            add(cx.names.expr(id));
        }
    }
    found
}

/// The package `symbol` is declared in, if it is a package's member.
pub(super) fn package_of(design: &Design, symbol: SymbolRef) -> Option<&str> {
    let hir = &design[symbol.file];
    let package = hir[design.symbol(symbol).scope].owner?;
    match hir[package].kind {
        SymbolKind::Definition {
            keyword: PACKAGE_KW,
            ..
        } => Some(&hir[package].name.text),
        _ => None,
    }
}

/// Whether sema sees all of `package`: one file declares it, and nothing of
/// it is opaque. Of one it does not, a name nothing resolves to may still
/// come from it.
fn complete(cx: &DesignCx, package: &str) -> bool {
    let design = cx.design();
    let Some(at) = design.package(package) else {
        return false;
    };
    let SymbolKind::Definition { scope, .. } = &design.symbol(at).kind else {
        return false;
    };
    !design.is_ambiguous(package) && !design[at.file][*scope].opaque
}
