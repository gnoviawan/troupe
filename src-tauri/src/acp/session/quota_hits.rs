//! Failures an agent reports as plain turn text. Antigravity ends a turn
//! normally after one `agent_message_chunk` that names a used-up quota or
//! another failure; the chunk marks the session here, later output of the
//! agent clears the mark, and the turn's end turns the mark into an error.
//! Only an agent the driver enabled this for is watched.

use std::collections::HashMap;

use agent_client_protocol::v1::schema::{SessionUpdate, StopReason};

use crate::acp::antigravity_accounts::usage::AntigravityTurnFailure;

#[derive(Default)]
pub(crate) struct QuotaHits {
    enabled: bool,
    hits: HashMap<String, AntigravityTurnFailure>,
}

impl QuotaHits {
    /// Watch this agent's text for Antigravity failure messages.
    pub(crate) fn enable(&mut self) {
        self.enabled = true;
    }

    /// Mark `session_id` when `update` is a failure message, and forget its
    /// mark when `update` is more output. Returns what the mark reports, for
    /// the log.
    pub(crate) fn note(
        &mut self,
        session_id: &str,
        update: &SessionUpdate,
    ) -> Option<&'static str> {
        if !self.enabled {
            return None;
        }
        let Some(failure) = crate::acp::client::antigravity_failure_chunk(update) else {
            if !self.hits.is_empty() && crate::acp::client::is_later_agent_output(update) {
                self.hits.remove(session_id);
            }
            return None;
        };
        let what = match failure {
            AntigravityTurnFailure::Quota(_) => "its usage limit",
            AntigravityTurnFailure::AuthRequired => "an expired login",
            AntigravityTurnFailure::Failed(_) => "a failed turn",
        };
        self.hits.insert(session_id.to_string(), failure);
        Some(what)
    }

    /// Forget the mark of `session_id` (a new turn starts).
    pub(crate) fn clear(&mut self, session_id: &str) {
        self.hits.remove(session_id);
    }

    /// Take the mark the turn of `session_id` left. It counts only when the
    /// turn ended normally and nobody asked to cancel it.
    pub(crate) fn take(
        &mut self,
        session_id: &str,
        stop: StopReason,
        cancelled: bool,
    ) -> Option<AntigravityTurnFailure> {
        let failure = self.hits.remove(session_id)?;
        if stop == StopReason::EndTurn && !cancelled {
            return Some(failure);
        }
        log::info!(
            "[acp-antigravity] session {}: ignored the failure message of a turn that ended \
             with {stop:?} (cancel asked: {cancelled})",
            crate::logging::redact_session_id(session_id)
        );
        None
    }
}

#[cfg(test)]
#[path = "quota_hits_tests.rs"]
mod tests;
