//! What the `agent_error` in the log of a Codex chat says about the turn that failed. The end of
//! the turn itself comes with `prompt_complete` and the reply to the prompt.

use super::*;

impl State {
    /// Keeps the code and data of a live `agent_error`, and the limit of a refused turn. Says
    /// whether it kept anything.
    pub fn note_codex_failure(&mut self, event: AgentFailureEvent, seq: f64, now: f64) -> bool {
        let Some(id) = event.session_id.as_deref() else { return false };
        if self.book.folding.as_deref() == Some(id) || self.book.history_covered(id, Some(seq)) {
            return false;
        }
        let Some(session) = self.sessions.get_mut(id) else { return false };
        if session.status != SessionStatus::Active || session.replaying().is_some() || session.agent_id != event.agent_id {
            return false;
        }
        let detail = ErrorDetail::of(&event);
        let message = event.message.as_deref().filter(|m| !m.is_empty());
        if detail.provider == Some("provider_quota_exceeded") || detail.plan_limit(None) {
            let mut limit = rejected_rate_limit(message.unwrap_or_default(), detail.data.as_ref());
            crate::settings::codex_limits::carry_quota_error(&mut limit, detail.code, detail.data.as_ref());
            let usage = self.session_usage.entry(id.to_owned()).or_insert(Usage {
                used: 0.0,
                size: 0.0,
                baseline_used: 0.0,
                cost: None,
                rate_limit: None,
                per_turn: false,
                stale: false,
                updated_at: None,
                source: "reported".into(),
            });
            usage.rate_limit = Some(limit);
            usage.updated_at = Some(now);
        }
        if message.is_some() {
            session.last_error = detail.describe(message);
        }
        session.last_error_code = Some(detail.code);
        session.last_error_data = detail.data.map(Some);
        true
    }
}
