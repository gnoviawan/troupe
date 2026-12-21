//! `WriteGate` (`components/ui/write-gate.tsx`): wraps a write control that a read-only server
//! disables, so the reason still reaches the user. The wrapper is a tab stop whose help text
//! and description carry [`READ_ONLY_SERVER_REASON`]; an ungated control passes through.

use rune::{El, row};
use theme::Tokens;

/// `lib/write-gate.ts`.
pub const READ_ONLY_SERVER_REASON: &str = "This server is read-only for remote clients.";

pub fn write_gate(t: &Tokens, gated: bool, control: El) -> El {
    write_gate_with(t, gated, true, control)
}

/// [`write_gate`] with `focusable` (React's `focusable`, default true). A menu row passes false:
/// the row owns focus and carries the reason itself (`WriteGateReason`), so the wrapper is no
/// tab stop, draws no ring and adds no description; the hover help still explains it.
pub fn write_gate_with(t: &Tokens, gated: bool, focusable: bool, control: El) -> El {
    if !gated {
        return control;
    }
    let gate = row().role("group").radius(4.0).help(READ_ONLY_SERVER_REASON);
    let gate = if focusable {
        gate.focusable(true)
            .focus_ring(2.0, 0.0, t.colors.focus_ring)
            .description(READ_ONLY_SERVER_REASON)
    } else {
        gate
    };
    gate.child(control.inert())
}
