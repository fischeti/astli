//! Widths that differ where the standard extends or truncates without a
//! word, in what the tops build: an assignment's sides, a port and its
//! connection, a comparison's operands. Verilator's `WIDTHEXPAND` and
//! `WIDTHTRUNC`. And a real rounded where it is given to an integral
//! target, Verilator's `REALCVT`; a comparison or a shift whose widths
//! decide its result, its `CMPCONST` and `UNSIGNED`.

use crate::rule::DesignCx;
use crate::widths::{Change, Decided, DecidedKind, Streamed, Width, WidthKind};

/// A comparison whose operands' widths decide its result.
pub(crate) fn constant_comparison(cx: &mut DesignCx) {
    decided(cx, false);
}

/// A shift that moves out every bit its operand is computed at.
pub(crate) fn shift_overflow(cx: &mut DesignCx) {
    decided(cx, true);
}

fn decided(cx: &mut DesignCx, shifts: bool) {
    for decided in &cx.built.decided {
        if decided.kind.is_shift() != shifts || cx.origins.placed_by(decided.at.src_id).is_some() {
            continue;
        }
        let message = decided_message(cx, decided);
        let path = &decided.path;
        let diagnostic = (cx.diagnostic(decided.at, message)).note(format!("as built in `{path}`"));
        cx.report(diagnostic);
    }
}

fn decided_message(cx: &DesignCx, decided: &Decided) -> String {
    let text = |span| quoted(cx.origins.slice(span));
    let at = text(decided.at);
    let always = |always: bool| if always { "true" } else { "false" };
    match &decided.kind {
        DecidedKind::Unsigned { always: result } => {
            format!(
                "{at} is always {}, as it compares unsigned",
                always(*result)
            )
        }
        DecidedKind::Outside {
            operand,
            constant,
            width,
            signed,
            always: result,
        } => {
            let signing = if *signed { "signed" } else { "unsigned" };
            format!(
                "{at} is always {}: {} is outside what the {width} {signing} bits of {} hold",
                always(*result),
                text(*constant),
                text(*operand)
            )
        }
        DecidedKind::Same { operand } => format!("{at} compares {} with itself", text(*operand)),
        DecidedKind::Shift { width } => {
            format!("{at} is computed at {width} bits, and shifts all of them out")
        }
    }
}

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
    for width in &cx.built.widths {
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
        // A stream's bits stand at the left of what it is given to or
        // unpacks. A stream wider than its target, or a value narrower than
        // the stream it is unpacked into, is an error by the standard.
        Change::Resized { source, target } => match (width.streamed, source > target) {
            (Some(Streamed::Source), false) => format!(
                "{subject} is {source} bits wide, and is padded with zeros on the right to the {target} of {object}"
            ),
            (Some(Streamed::Target), true) => format!(
                "{subject} is {source} bits wide, and {object} takes only its leftmost {target}"
            ),
            (Some(Streamed::Source), true) => {
                format!("{subject} is {source} bits wide, more than the {target} of {object}")
            }
            (Some(Streamed::Target), false) => {
                format!("{subject} is {source} bits wide, fewer than the {target} {object} unpacks")
            }
            (None, true) => {
                format!(
                    "{subject} is {source} bits wide, and is truncated to the {target} of {object}"
                )
            }
            (None, false) => {
                format!(
                    "{subject} is {source} bits wide, and is extended to the {target} of {object}"
                )
            }
        },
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
pub(crate) fn quoted(text: &str) -> String {
    if text.len() > 40 || text.contains('\n') {
        return "the expression".to_string();
    }
    format!("`{text}`")
}
