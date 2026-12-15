//! A file named for what it declares, and routines with their lifetime
//! written out.

use std::path::Path;

use astli_syntax::SyntaxKind::{
    AUTOMATIC_KW, CHECKER_DECL, CLASS_DECL, CONDITIONAL_BRANCH, CONDITIONAL_REGION, CONFIG_DECL,
    DIRECTIVE, EXPORT_KW, FUNCTION_DECL, IMPORT_KW, INTERFACE_DECL, MODULE_DECL, PACKAGE_DECL,
    PROGRAM_DECL, SOURCE_FILE, STATIC_KW, TASK_DECL, UDP_DECL,
};
use astli_syntax::ast::{InterfaceDecl, ModuleDecl, PackageDecl};
use astli_syntax::{SyntaxKind, SyntaxNode, first_significant, significant_child_tokens};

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

/// What a source file is compiled for: a declaration of its own, which other
/// files find by name.
const DESIGN_ELEMENTS: &[SyntaxKind] = &[
    MODULE_DECL,
    INTERFACE_DECL,
    PROGRAM_DECL,
    PACKAGE_DECL,
    UDP_DECL,
    CONFIG_DECL,
    CHECKER_DECL,
];

/// A source file that declares no design element holds what belongs in the
/// compilation unit of whatever is compiled with it, so what it means
/// depends on the order of a filelist. It is often a header named as a
/// source, or the inside of a package that lost its `package`. A source is
/// a `.sv` or `.v`, as a build tells a unit from a header; one of any other
/// extension is a header, and one of only comments holds nothing to place.
///
/// A `.sv` another file includes is reported too: UVM testbenches keep a
/// class per `.sv` that their package includes, which is why the rule is a
/// project's choice rather than a warning.
///
/// The tree holds every branch of a conditional, so a design element in any
/// branch counts, as a macro's body, which is text, does not.
pub(crate) fn file_without_design_element(cx: &mut Cx) {
    let source = (cx.tree.path().extension()).is_some_and(|it| it == "sv" || it == "v");
    if !source || cx.kinds(DESIGN_ELEMENTS).next().is_some() {
        return;
    }
    // The first item, through the conditionals around it, or the first
    // directive where the file holds nothing else.
    let root = cx.tree.root();
    let in_file = |node: &SyntaxNode| {
        node.parent()
            .is_some_and(|it| matches!(it.kind(), SOURCE_FILE | CONDITIONAL_BRANCH))
    };
    let item = (root.descendants())
        .filter(in_file)
        .find(|it| !matches!(it.kind(), DIRECTIVE | CONDITIONAL_REGION));
    let Some(first) = first_significant(item.as_ref().unwrap_or(root)) else {
        return;
    };
    cx.report(
        cx.diagnostic(
            first.text_range(),
            "a source file that declares no module, package or other design element",
        )
        .pointing("name it as a header, `.svh`, or put what it declares in a package"),
    );
}
