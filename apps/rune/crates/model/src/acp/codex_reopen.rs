//! What the host offers for Codex chats (`capabilities._meta.troupeSessions`): going on in a
//! fresh session when the agent stored nothing of the chat, and the reasons a reopen is
//! refused. Every path here starts from an input only such a host sends, so other agents
//! behave as before.

use std::collections::BTreeMap;

use serde_json::{Value, json};
use troupe_protocol::ws::{
    ACP_MODEL_PROVIDER_MISMATCH, ACP_MODEL_PROVIDER_UNAVAILABLE, ACP_THREAD_ACTIVE_WRITER, ChatContinued, FRESH_SESSION_SUMMARY,
};

use super::history::OpenId;
use super::history_install::project_transcript;
use super::host_error::HostError;
use super::session::RESUME_FAILED_PREFIX;
use super::splice::with_switch_marker;
use super::types::SessionStatus;
use super::{Effect, State};

const SOURCE: &str = "acp.codexReopen";

#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct ReopenBook {
    /// Chats whose reopen met another model provider, with the error they show for it.
    mismatched: BTreeMap<String, String>,
}

fn offered(capabilities: &Value, what: &str) -> bool {
    capabilities.pointer("/_meta/troupeSessions").and_then(|o| o.get(what)) == Some(&Value::Bool(true))
}

/// Whether the host explained why the chat cannot reopen. A `session/load` would fail alike.
pub(super) fn is_explained(error: &HostError) -> bool {
    matches!(
        error.code.as_deref(),
        Some(ACP_THREAD_ACTIVE_WRITER | ACP_MODEL_PROVIDER_MISMATCH | ACP_MODEL_PROVIDER_UNAVAILABLE)
    )
}

/// Whether an agent switch marker links a chat to the fresh session it went on in.
#[must_use]
pub fn is_fresh_start(marker: &Value) -> bool {
    marker.get("summaryText").and_then(Value::as_str) == Some(FRESH_SESSION_SUMMARY)
        && marker.get("fromConfigId") == marker.get("toConfigId")
}

impl State {
    fn offers(&self, agent_id: &str, what: &str) -> bool {
        self.agents.get(agent_id).and_then(|agent| agent.get("capabilities")).is_some_and(|caps| offered(caps, what))
    }

    /// Whether a reopen on `agent_id` may continue the chat in a fresh session.
    #[must_use]
    pub fn may_continue_fresh(&self, agent_id: &str) -> bool {
        self.offers(agent_id, "codex")
    }

    /// Whether `agent_id` can keep a one-shot session out of its history.
    #[must_use]
    pub fn keeps_one_shots_out(&self, agent_id: &str) -> bool {
        self.offers(agent_id, "ephemeral")
    }

    /// Why the stopped chat cannot go on where it is, when a fork would continue it.
    #[must_use]
    pub fn provider_mismatch(&self, session_id: &str) -> Option<&str> {
        let shown = self.book.codex_reopen.mismatched.get(session_id)?;
        let session = self.sessions.get(session_id)?;
        let current = session.last_error.as_ref().and_then(Option::as_deref);
        (session.status == SessionStatus::Closed && current == Some(shown.as_str()))
            .then(|| shown.strip_prefix(RESUME_FAILED_PREFIX).unwrap_or(shown))
    }

    /// A reopen failed for a reason the host explained.
    pub(super) fn note_explained_refusal(&mut self, session_id: &str, error: &HostError) {
        let shown = format!("{RESUME_FAILED_PREFIX}{}", error.message);
        if let Some(session) = self.sessions.get_mut(session_id) {
            session.last_error = Some(Some(shown.clone()));
        }
        if error.code.as_deref() == Some(ACP_MODEL_PROVIDER_MISMATCH) {
            self.book.codex_reopen.mismatched.insert(session_id.to_owned(), shown);
        } else {
            self.book.codex_reopen.mismatched.remove(session_id);
        }
    }

    /// The host answered a reopen with the session the chat goes on in. The open follows it as
    /// it follows an agent switch. False when the reply is an ordinary one.
    pub(super) fn follow_continuation(&mut self, open: OpenId, reply: &Value, fx: &mut Vec<Effect>) -> bool {
        let Some(next) = reply.get("continuedIn").and_then(|v| serde_json::from_value::<ChatContinued>(v.clone()).ok())
        else {
            return false;
        };
        let Some((session_id, payload)) = self.open_of(open).map(|o| (o.session_id.clone(), o.payload.clone())) else {
            return false;
        };
        let ChatContinued { new_session_id: target, config_id } = next;
        if target == session_id {
            return false;
        }
        fx.push(Effect::info(SOURCE, "The agent stored nothing of this chat; it goes on in a fresh session".into()));
        if let Some(session) = self.sessions.get_mut(&session_id) {
            session.replaying = Some(None);
        }
        if self.book.own_account_chats.contains(&session_id) {
            self.book.own_account_chats.insert(target.clone());
        }
        self.stamp_switch_continuation(&target, &session_id);
        let marker = json!({
            "fromConfigId": config_id, "toConfigId": config_id, "newSessionId": target, "summaryText": FRESH_SESSION_SUMMARY,
        });
        let band = project_transcript(self, &payload).unwrap_or_default();
        let (band, _) = with_switch_marker(band, &marker);
        self.redirect_continued(open, band, target, fx);
        true
    }

    /// The session the chat goes on in did not open. The next open tries again.
    pub(super) fn continuation_failed(&mut self, open: OpenId, error: &HostError, fx: &mut Vec<Effect>) {
        fx.push(Effect::warn(SOURCE, format!("The fresh session of a chat did not open: {}", error.message)));
        self.fail_open(open, error, fx);
    }
}
