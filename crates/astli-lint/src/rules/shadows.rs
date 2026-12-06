//! A declaration that hides one of the same name around it.

use astli_sema::{ScopeKind, SymbolKind};

use super::unused::{declared, package_of};
use crate::rule::DesignCx;

/// A net, variable, parameter or genvar named as one a scope around it, in
/// the same definition, declares above it, or as one a wildcard import
/// brings in: a use of the name inside means the inner declaration, and a
/// write meant for the outer one goes there. The standard lets a local
/// declaration win over an import, so the hiding is silent.
///
/// A subroutine's formal is reported only with the `formals` option: naming
/// one as a signal of the module is common, and mostly harmless. A module's
/// own ports are not, since a port named as a package's member is the
/// package's to avoid.
pub(crate) fn shadowed_declaration(cx: &mut DesignCx) {
    let formals = cx.options.flag("formals");
    let (design, hir) = (cx.design(), cx.hir());
    let signal = |kind: &SymbolKind| {
        matches!(
            kind,
            SymbolKind::Net(_)
                | SymbolKind::Variable(_)
                | SymbolKind::Parameter(_)
                | SymbolKind::Genvar(_)
                | SymbolKind::Port(_)
        )
    };
    for symbol in declared(cx, signal) {
        // A net a name declares by its use is there because nothing else
        // of its name is.
        if design.is_implicit(symbol) {
            continue;
        }
        let own = &hir[symbol.symbol];
        if matches!(own.kind, SymbolKind::Port(_))
            && !(formals && hir[own.scope].kind == ScopeKind::Subroutine)
        {
            continue;
        }
        let Some(hidden) = design.hidden_by(symbol) else {
            continue;
        };
        let around = design.symbol(hidden);
        if !signal(&around.kind) || cx.written_by_macro(own.name.span) {
            continue;
        }
        let definition = |scope| hir.enclosing(scope, ScopeKind::Definition);
        let name = &own.name.text;
        let said = match package_of(design, hidden) {
            Some(package) => format!("`{name}` hides the one `{package}` brings in"),
            None => {
                let same = hidden.file == cx.file
                    && definition(around.scope).is_some()
                    && definition(around.scope) == definition(own.scope);
                // What is declared below is not yet there to hide.
                let below = around.name.span.src_id == own.name.span.src_id
                    && around.name.span.start > own.name.span.start;
                if !same || below {
                    continue;
                }
                format!("`{name}` hides the declaration of `{name}` around it")
            }
        };
        let mut diagnostic = cx.diagnostic(own.name.span, said).note(
            "a use of the name inside means the inner declaration, so a write meant for the outer one goes to the inner",
        );
        // A label is drawn over the text of the file the diagnostic is in.
        if hidden.file == cx.file && around.name.span.src_id == own.name.span.src_id {
            diagnostic = diagnostic.label(around.name.span, "declared here, and hidden");
        }
        cx.report(diagnostic);
    }
}
