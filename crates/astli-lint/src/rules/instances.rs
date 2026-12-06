//! How an instance connects its ports and parameters.

use astli_sema::{Port, SymbolKind, SymbolRef};
use astli_syntax::SyntaxKind::{
    INOUT_KW, INPUT_KW, INTERFACE_KW, MACRO_CALL, MODULE_KW, PROGRAM_KW, STAR, VERBATIM,
};
use astli_syntax::ast::{Arg, ArgList, AstNode, Instantiation};

use super::unused::definition;
use crate::rule::{Cx, DesignCx};

/// With more than one port, a connection by position depends on the order
/// the module declares its ports in, and a reordering there silently swaps
/// signals here. A name says which port it is.
pub(crate) fn module_port(cx: &mut Cx) {
    let instances = cx.nodes::<Instantiation>();
    for list in instances
        .flat_map(|it| it.instances())
        .filter_map(|it| it.arg_list())
    {
        positional(
            cx,
            &list,
            "a port connected by position",
            "connect it by name, `.port(signal)`",
        );
    }
}

/// With more than one parameter, a value by position depends on the order
/// the module declares its parameters in. A name says which it sets.
pub(crate) fn module_parameter(cx: &mut Cx) {
    let instances = cx.nodes::<Instantiation>();
    for list in instances.filter_map(|it| it.arg_list()) {
        positional(
            cx,
            &list,
            "a parameter set by position",
            "set it by name, `.Name(value)`",
        );
    }
}

/// `.*` connects every port to a signal of the same name, so the instance
/// no longer says what it connects, and a port added to the module is
/// connected, or left open, without a word here.
pub(crate) fn forbid_wildcard_connection(cx: &mut Cx) {
    let instances = cx.nodes::<Instantiation>();
    let lists = instances
        .flat_map(|it| it.instances())
        .filter_map(|it| it.arg_list());
    for arg in lists.flat_map(|it| it.args()) {
        if arg.dot_token().is_some() && arg.name().is_some_and(|it| it.kind() == STAR) {
            let range = Cx::range(arg.syntax());
            let diagnostic = cx
                .diagnostic(range, "a `.*` connection")
                .pointing("connect each port by name, `.port` or `.port(signal)`");
            cx.report(diagnostic);
        }
    }
}

/// An input or inout of a module, interface or program that an instance
/// gives nothing, not by position, by name nor by `.*`, floats: a net reads
/// `z`, a variable its initial value. A port with a default takes it, and
/// `.b()` or a position left empty says it is left open on purpose; an
/// output is often left unused on purpose. An instance a macro wrote can be
/// changed only in the macro.
pub(crate) fn unconnected_input(cx: &mut DesignCx) {
    let design = cx.design();
    for (id, symbol) in cx.hir().symbols() {
        let SymbolKind::Instance(instance) = &symbol.kind else {
            continue;
        };
        if instance.gate.is_some() || cx.written_by_macro(symbol.name.span) {
            continue;
        }
        let at = SymbolRef {
            file: cx.file,
            symbol: id,
        };
        for (port, written) in cx.elaboration.unconnected(at).unwrap_or_default() {
            let declared = design.symbol(port);
            let SymbolKind::Port(Port {
                direction: Some(direction @ (INPUT_KW | INOUT_KW)),
                default: None,
                ..
            }) = declared.kind
            else {
                continue;
            };
            let owner = definition(&design[port.file], declared.scope);
            if written || !matches!(owner, Some(MODULE_KW | INTERFACE_KW | PROGRAM_KW)) {
                continue;
            }
            let what = match direction {
                INPUT_KW => "input",
                _ => "inout",
            };
            let message = format!(
                "{what} `{}` of `{}` is not connected",
                declared.name.text, instance.definition.text
            );
            let diagnostic = cx
                .diagnostic(symbol.name.span, message)
                .note("it floats: a net reads `z`, and a variable its initial value")
                .help(format!(
                    "connect it, or write `.{}()` to leave it open on purpose",
                    declared.name.text
                ));
            cx.report(diagnostic);
        }
    }
}

/// Reports the first positional entry of `list`, if it has more than one.
/// A macro call or an unparsed run among the entries may write names, so a
/// list holding one is left alone.
fn positional(cx: &mut Cx, list: &ArgList, message: &str, pointing: &str) {
    let hidden = (list.syntax().children()).any(|it| matches!(it.kind(), MACRO_CALL | VERBATIM));
    let args: Vec<Arg> = list.args().collect();
    if hidden || args.len() < 2 {
        return;
    }
    let first = args.iter().find(|arg| {
        arg.dot_token().is_none() && !(arg.syntax().descendants()).any(|it| it.kind() == MACRO_CALL)
    });
    if let Some(first) = first {
        let range = Cx::range(first.syntax());
        cx.report(cx.diagnostic(range, message).pointing(pointing));
    }
}
