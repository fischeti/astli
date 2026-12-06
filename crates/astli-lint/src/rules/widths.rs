//! Widths that differ where the standard extends or truncates without a
//! word, in what the tops build: an assignment's sides, a port and its
//! connection, a comparison's operands. Verilator's `WIDTHEXPAND` and
//! `WIDTHTRUNC`. And a real rounded where it is given to an integral
//! target, Verilator's `REALCVT`.

use crate::rule::DesignCx;
use crate::widths::{Change, Width, WidthKind};

/// A value extended to a wider target, port or operand.
pub(crate) fn width_expand(cx: &mut DesignCx) {
    report(cx, Change::extends);
}

/// A value truncated to a narrower target or port.
pub(crate) fn width_trunc(cx: &mut DesignCx) {
    report(cx, Change::truncates);
}

/// A real rounded to an integral target or port.
pub(crate) fn real_conversion(cx: &mut DesignCx) {
    report(cx, |change| matches!(change, Change::Rounded));
}

fn report(cx: &mut DesignCx, which: fn(Change) -> bool) {
    for width in cx.widths {
        // A macro's user can change it only in the macro.
        if !which(width.change) || cx.origins.placed_by(width.source.src_id).is_some() {
            continue;
        }
        let message = message(cx, width);
        let path = &width.path;
        let diagnostic =
            (cx.diagnostic(width.source, message)).note(format!("as built in `{path}`"));
        cx.report(diagnostic);
    }
}

fn message(cx: &DesignCx, width: &Width) -> String {
    let (subject, object) = sides(cx, width);
    match width.change {
        Change::Resized { source, target } => {
            let done = if source > target {
                "truncated"
            } else {
                "extended"
            };
            format!("{subject} is {source} bits wide, and is {done} to the {target} of {object}")
        }
        Change::Rounded => {
            format!("{subject} is a real, and is rounded to an integer for {object}")
        }
    }
}

/// What is given, and what it is given to, as a message names them.
fn sides(cx: &DesignCx, width: &Width) -> (String, String) {
    let text = |span| quoted(cx.origins.slice(span));
    let source = text(width.source);
    match &width.kind {
        WidthKind::Assign => (source, text(width.target)),
        WidthKind::Compare => (
            source,
            format!("{}, which it is compared with", text(width.target)),
        ),
        WidthKind::Return { function } => (source, format!("what `{function}` returns")),
        WidthKind::Argument { formal, subroutine } => {
            (source, format!("argument `{formal}` of `{subroutine}`"))
        }
        WidthKind::Override {
            parameter,
            definition,
        } => (source, format!("parameter `{parameter}` of `{definition}`")),
        WidthKind::Connection {
            port,
            definition,
            output,
        } => {
            // `.*` connects the name the port has.
            let connected = match cx.origins.slice(width.source).trim_start_matches('.') {
                "*" => format!("`{port}`, connected by `.*`,"),
                text => quoted(text),
            };
            let port = format!("port `{port}` of `{definition}`");
            match output {
                false => (connected, port),
                true => (port, connected),
            }
        }
    }
}

/// `text` in backquotes, or a phrase standing for it if it is long.
fn quoted(text: &str) -> String {
    if text.len() > 40 || text.contains('\n') {
        return "the expression".to_string();
    }
    format!("`{text}`")
}
