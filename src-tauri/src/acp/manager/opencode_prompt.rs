//! OpenCode prompt in the driver.

use super::*;

/// Whether a steer for `session_id` goes to OpenCode although no prompt
/// turn is open: the agent works on its own there.
pub(super) fn steers_unprompted(state: &mut DriverState, session_id: &str) -> bool {
    let steers = state.opencode_steers_unprompted(session_id);
    if steers {
        log::info!(
            "[acp-opencode] session {}: steer into work outside a prompt turn",
            crate::logging::redact_session_id(session_id)
        );
    }
    steers
}

