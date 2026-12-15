//! A file named for what it declares, and routines with their lifetime
//! written out.

use std::path::Path;

use astli_syntax::SyntaxKind::{
    AUTOMATIC_KW, CLASS_DECL, EXPORT_KW, FUNCTION_DECL, IMPORT_KW, STATIC_KW, TASK_DECL,
};
use astli_syntax::ast::{InterfaceDecl, ModuleDecl, PackageDecl};
use astli_syntax::{SyntaxKind, significant_child_tokens};

use crate::rule::Cx;

/// A module is found by its file's name, so one of the modules a file
/// declares is named as the file is, up to its first dot.
pub(crate) fn module_filename(cx: &mut Cx) {
    let stem = stem(cx.tree.path());
    let mut names = cx.nodes::<ModuleDecl>().filter_map(|it| it.name());
    let Some(first) = names.next() else {
        return;
    };
    if first.text() == stem || names.any(|name| name.text() == stem) {
        return;
    }
    let message = format!("no module is named `{stem}`, as the file is");
    cx.report(
        cx.diagnostic(first.text_range(), message)
            .pointing("rename the file or the module"),
    );
}

/// An interface is found by its file's name, so one of the interfaces a file
/// declares is named as the file is, up to its first dot. A file named for a
/// module it declares is found by that module's name instead: a testbench
/// declaring the interface its top module drives beside that module needs no
/// file of its own for the interface.
pub(crate) fn interface_filename(cx: &mut Cx) {
    let stem = stem(cx.tree.path());
    let mut names = cx.nodes::<InterfaceDecl>().filter_map(|it| it.name());
    let Some(first) = names.next() else {
        return;
    };
    if first.text() == stem || names.any(|name| name.text() == stem) {
        return;
    }
    let mut modules = cx.nodes::<ModuleDecl>().filter_map(|it| it.name());
    if modules.any(|name| name.text() == stem) {
        return;
    }
    let message = format!("no interface is named `{stem}`, as the file is");
    cx.report(
        cx.diagnostic(first.text_range(), message)
            .pointing("rename the file or the interface"),
    );
}

/// A package is found by its file's name, so it is named as the file is, up
/// to its first dot.
pub(crate) fn package_filename(cx: &mut Cx) {
    let stem = stem(cx.tree.path());
    let names = cx.nodes::<PackageDecl>().filter_map(|it| it.name());
    for name in names.filter(|name| name.text() != stem) {
        let message = format!("package `{name}` is not named `{stem}`, as the file is");
        cx.report(
            cx.diagnostic(name.text_range(), message)
                .pointing("rename the file or the package"),
        );
    }
}

/// A function or task outside a class is `static` unless it says otherwise,
/// so a call that recurses, or two that overlap in time, share one set of
/// variables. Writing the lifetime out says which was meant. A DPI import or
/// export has no lifetime to write: its declaration takes none.
fn explicit_lifetime(cx: &mut Cx, routine: SyntaxKind, what: &str) {
    let routines = cx.kinds(&[routine]);
    for node in routines.filter(|it| !it.ancestors().any(|it| it.kind() == CLASS_DECL)) {
        let mut tokens = significant_child_tokens(&node);
        let Some(keyword) = tokens.next() else {
            continue;
        };
        if matches!(keyword.kind(), IMPORT_KW | EXPORT_KW) {
            continue;
        }
        if tokens
            .next()
            .is_some_and(|it| matches!(it.kind(), AUTOMATIC_KW | STATIC_KW))
        {
            continue;
        }
        let message = format!("a {what} without `automatic` or `static`");
        cx.report(
            cx.diagnostic(keyword.text_range(), message)
                .pointing(format!("write `{what} automatic`")),
        );
    }
}

pub(crate) fn explicit_function_lifetime(cx: &mut Cx) {
    explicit_lifetime(cx, FUNCTION_DECL, "function");
}

pub(crate) fn explicit_task_lifetime(cx: &mut Cx) {
    explicit_lifetime(cx, TASK_DECL, "task");
}

/// The file's name up to its first dot, as `foo` for `foo.sv` or `foo.pkg.sv`.
fn stem(path: &Path) -> String {
    let name = path
        .file_name()
        .map(|it| it.to_string_lossy().into_owned())
        .unwrap_or_default();
    name.split('.').next().unwrap_or_default().to_string()
}
