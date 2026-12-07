//! Operands of differing signedness, in what the tops build. An operation
//! is signed only if all its operands are, so a signed operand of an
//! unsigned one is compared or extended as though it were unsigned.

use crate::operations::{Mixed, MixedKind, Target};
use crate::rule::DesignCx;
use crate::rules::widths::quoted;
use astli_text::Span;

/// A binary operator, comparison or `?:` whose operands differ in
/// signedness, and with `conversions`, an unsigned value given to a signed
/// target as wide as it.
pub(crate) fn mixed_signedness(cx: &mut DesignCx) {
    let conversions = cx.options.flag("conversions");
    for mixed in &cx.operations.mixed {
        let given = matches!(mixed.kind, MixedKind::Given { .. });
        // A macro's user can change it only in the macro.
        if given && !conversions || cx.written_by_macro(mixed.at) {
            continue;
        }
        let message = message(cx, mixed);
        let path = &mixed.path;
        let diagnostic = (cx.diagnostic(mixed.at, message)).note(format!("as built in `{path}`"));
        cx.report(diagnostic);
    }
}

fn message(cx: &DesignCx, mixed: &Mixed) -> String {
    let text = |span| quoted(cx.origins.slice(span));
    let target = match &mixed.kind {
        MixedKind::Operands {
            op,
            signed,
            unsigned,
        } => {
            // An operand too long to quote is named by where it stands.
            let first = signed.start < unsigned.start;
            let place = |first| match (*op, first) {
                ("?:", true) => "the first arm".to_string(),
                ("?:", false) => "the second arm".to_string(),
                (_, true) => "the left operand".to_string(),
                (_, false) => "the right operand".to_string(),
            };
            let name = |span: Span, first| match cx.origins.slice(span) {
                text if text.len() > 40 || text.contains('\n') => place(first),
                text => format!("`{text}`"),
            };
            return format!(
                "{} is signed and {} is not, so `{op}` takes both as unsigned",
                name(*signed, first),
                name(*unsigned, !first)
            );
        }
        MixedKind::Given { target } => target,
    };
    let (source, target) = match target {
        Target::Written(at) => (text(mixed.at), text(*at)),
        Target::Port { port, definition } => {
            (text(mixed.at), format!("port `{port}` of `{definition}`"))
        }
        Target::Output { port, definition } => {
            (format!("port `{port}` of `{definition}`"), text(mixed.at))
        }
        Target::Argument { formal, subroutine } => (
            text(mixed.at),
            format!("argument `{formal}` of `{subroutine}`"),
        ),
        Target::Return { function } => (text(mixed.at), format!("what `{function}` returns")),
    };
    format!(
        "unsigned {source} is given to {target}, signed and as wide, so its top bit becomes the sign"
    )
}
