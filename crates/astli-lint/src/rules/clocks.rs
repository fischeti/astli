//! Clocks made in the design, on the word IR of what the tops build.

use astli_ir::Hazard;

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

/// A register that loads while its data changes may settle late, or to
/// either value, and each bit on its own. One flop more gives a bit the time
/// to settle; anything wider needs a handshake or a Gray code, which a
/// project keeps in a few modules and names in `safe`.
pub(crate) fn clock_crossing(cx: &mut DesignCx) {
    for crossing in &cx.hardware.crossings {
        let (does, here, too) = match crossing.hazard {
            Hazard::Resets => ("is reset by", "reset here", "reset by it"),
            _ => ("reads", "read here", "reading it"),
        };
        let message = format!(
            "`{}` on clock {} {does} `{}` from clock {} without a synchronizer",
            crossing.into, crossing.to, crossing.register, crossing.from
        );
        let pointing = match crossing.hazard {
            Hazard::Enables => "synchronize it before it enables a register",
            Hazard::Several => {
                "bits that change together may arrive apart: use a handshake or a FIFO"
            }
            Hazard::Alone => "take it through two flops, with nothing else reading the first",
            Hazard::Resets => "release it at an edge of that clock, through a reset synchronizer",
        };
        let mut diagnostic = cx.diagnostic(crossing.at, message).pointing(pointing);
        if let Some(read) = crossing.read {
            diagnostic = diagnostic.label(read, here);
        }
        let others = match crossing.others {
            0 => None,
            1 => Some("is 1 other register".to_string()),
            others => Some(format!("are {others} other registers")),
        };
        if let Some(others) = others {
            diagnostic = diagnostic.note(format!("there {others} on clock {} {too}", crossing.to));
        }
        cx.report(diagnostic);
    }
}
