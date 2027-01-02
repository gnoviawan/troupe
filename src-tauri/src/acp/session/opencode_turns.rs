//! What the driver keeps of OpenCode turns.

use std::collections::HashSet;

use super::DriverState;

#[derive(Default)]
pub(crate) struct Turns {
    /// Sessions whose work goes on after the turn that is ending.
    handover: HashSet<String>,
}

impl DriverState {
    /// The adapter says OpenCode works in `session` outside a prompt. With
    /// `handover`, that work starts when the open turn ends. Returns true
    /// when the session starts working now.
    pub(crate) fn opencode_works(&mut self, session: &str, handover: bool) -> bool {
        if self.session_root(session).is_none() || self.in_replay_window(session) {
            return false;
        }
        if self.is_turn_active(session) {
            if handover {
                self.opencode.turns.handover.insert(session.to_string());
            }
            return false;
        }
        self.unprompted.hold(session, tokio::time::Instant::now())
    }

    /// The work of `session` ended before its turn did.
    pub(crate) fn opencode_rests(&mut self, session: &str) {
        self.opencode.turns.handover.remove(session);
    }

    /// A turn of `session` ended. Returns true when work goes on after it.
    pub(crate) fn opencode_handed_over(&mut self, session: &str) -> bool {
        self.opencode.turns.handover.remove(session) && self.opencode_works(session, false)
    }
}
