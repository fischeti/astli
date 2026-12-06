//! A constant select outside the range of what it selects from, in what
//! the tops build. The standard reads it as `x` or the element's initial
//! value, and writes nothing; it is almost always an off-by-one in a
//! parameterized width. Verilator's `SELRANGE`.

use crate::operations::Select;
use crate::rule::DesignCx;
use crate::rules::widths::quoted;

/// A constant bit-select, part-select or index outside a vector's or an
/// array's range.
pub(crate) fn select_out_of_range(cx: &mut DesignCx) {
    for select in &cx.operations.selects {
        // A macro's user can change it only in the macro.
        if cx.written_by_macro(select.at) {
            continue;
        }
        let message = message(cx, select);
        let path = &select.path;
        let diagnostic = (cx.diagnostic(select.at, message)).note(format!("as built in `{path}`"));
        cx.report(diagnostic);
    }
}

fn message(cx: &DesignCx, select: &Select) -> String {
    let (left, right) = (select.left, select.right);
    let base = quoted(cx.origins.slice(select.base));
    let (one, many) = match select.bits {
        true => ("bit", "bits"),
        false => ("element", "elements"),
    };
    if !select.part {
        let index = select.low;
        return format!("{one} {index} of {base} is outside its range, [{left}:{right}]");
    }
    // The part reached is written in the order the range is.
    let (from, to) = match left <= right {
        true => (select.low, select.high),
        false => (select.high, select.low),
    };
    format!("{many} [{from}:{to}] of {base} reach outside its range, [{left}:{right}]")
}
