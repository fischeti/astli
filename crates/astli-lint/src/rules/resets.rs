//! Resets, none of them known by its name.
//!
//! Judged on the word IR of what the tops build, where a reset is what a
//! register takes as its asynchronous one, followed through copies,
//! inverters and ports.

use crate::hardware::ResetKind;
use crate::rule::DesignCx;

/// A reset is for the reset of registers alone. Logic on its way to one
/// glitches it, and data made from one changes when reset ends, which no
/// clock times.
pub(crate) fn reset_in_logic(cx: &mut DesignCx) {
    for reset in &cx.hardware.resets {
        let (message, pointing) = match &reset.kind {
            ResetKind::Synchronous { .. }
            | ResetKind::Asynchronous { .. }
            | ResetKind::Missing { .. } => {
                continue;
            }
            ResetKind::Read { reset } => (
                format!("reset `{reset}` read by logic"),
                "read it only where it resets a register",
            ),
            ResetKind::Driven => (
                "reset driven by logic".to_string(),
                "drive it from a register or a port",
            ),
            ResetKind::Enables { reset, register } => (
                format!("reset `{reset}` enables `{register}`, which it does not reset"),
                "reset it too, or load it in a process of its own",
            ),
        };
        let diagnostic = (cx.diagnostic(reset.at, message))
            .pointing(pointing)
            .note(format!("as built in `{}`", reset.path));
        cx.report(diagnostic);
    }
}

/// Resets of both kinds in one design release at different times, and a
/// project picks one. Under the clock alone, `if (!rst_ni) q <= '0;` may as
/// well be an enable that loads a constant, so a synchronous reset is known
/// only by a signal that resets another register asynchronously. A project
/// that leaves no register without a reset needs no such sign: with
/// `all-async`, each that does not reset asynchronously is reported.
pub(crate) fn reset_kind(cx: &mut DesignCx) {
    let Some(wanted) = cx.options.choice("kind") else {
        return;
    };
    for found in &cx.hardware.resets {
        let (message, pointing) = match (&found.kind, wanted) {
            (ResetKind::Synchronous { reset }, "async" | "all-async") => (
                format!("synchronous reset by `{reset}`"),
                "reset asynchronously: wait for the reset's edge too",
            ),
            (
                ResetKind::Missing {
                    register: Some(register),
                },
                "all-async",
            ) => (
                format!("`{register}` has no asynchronous reset"),
                "reset it too, by the reset its process waits for",
            ),
            (ResetKind::Missing { register: None }, "all-async") => (
                "register without an asynchronous reset".to_string(),
                "wait for a reset's edge too, and reset it",
            ),
            (ResetKind::Asynchronous { reset }, "sync") => (
                format!("asynchronous reset by `{reset}`"),
                "reset synchronously: wait for the clock alone",
            ),
            _ => continue,
        };
        let diagnostic = (cx.diagnostic(found.at, message))
            .pointing(pointing)
            .note(format!("as built in `{}`", found.path));
        cx.report(diagnostic);
    }
}
