//! Clocks made in the design, on the word IR of what the tops build.

use crate::hardware::ClockKind;
use crate::rule::DesignCx;

/// A project keeps its clock gates, muxes and dividers in cells of its
/// library, where synthesis maps them by hand and the rule is waived. Logic
/// on a clock anywhere else glitches it, or adds a clock no constraint
/// knows. An inverted clock is no other clock.
pub(crate) fn forbid_derived_clock(cx: &mut DesignCx) {
    for clock in &cx.hardware.clocks {
        let message = match &clock.kind {
            ClockKind::Logic => "clock made by logic".to_string(),
            ClockKind::Mux => "clock chosen by a mux".to_string(),
            ClockKind::Register { register } => {
                format!("`{register}` is a register used as a clock")
            }
        };
        let pointing = match clock.kind {
            ClockKind::Logic => "gate it in a clock gating cell",
            ClockKind::Mux => "choose it in a clock mux cell",
            ClockKind::Register { .. } => "enable the registers it clocks instead",
        };
        let diagnostic = (cx.diagnostic(clock.at, message))
            .pointing(pointing)
            .note(format!("as built in `{}`", clock.path));
        cx.report(diagnostic);
    }
}
