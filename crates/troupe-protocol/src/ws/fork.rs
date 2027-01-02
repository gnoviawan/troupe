//! Forking a chat, and the refusals of a reopen that Codex explains.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// `fork_session` request payload. The agent must advertise
/// `capabilities._meta.troupeSessions.fork`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ForkSessionPayload {
    /// A live agent of the chat's kind.
    pub agent_id: String,
    pub session_id: String,
    /// Keep the history up to and including the turn this user message
    /// opened (`turn:<turnId>` or `user:seq-<seq>`). Absent: the whole chat.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub after_turn: Option<String>,
}

/// `fork_session` reply payload.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct ForkSessionReply {
    /// The new chat.
    pub session_id: String,
    /// Its entry in the chat history index.
    pub session: Value,
    /// The new chat has an account choice of its own, kept from the source.
    pub own_account: bool,
}

/// Error code of a reopen while another Codex client holds the chat.
pub const ACP_THREAD_ACTIVE_WRITER: &str = "ACP_THREAD_ACTIVE_WRITER";
/// Error code of a reopen of a chat made on another model provider. A fork
/// of the chat continues on the current one.
pub const ACP_MODEL_PROVIDER_MISMATCH: &str = "ACP_MODEL_PROVIDER_MISMATCH";
/// Error code of a reopen of a chat whose model provider is not available.
pub const ACP_MODEL_PROVIDER_UNAVAILABLE: &str = "ACP_MODEL_PROVIDER_UNAVAILABLE";
/// `continuedIn` in the reply to a `resume_session` or `load_session` sent
/// with `continueIfMissing: true`: the chat goes on in another session, and
/// the one asked for was not opened.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct ChatContinued {
    pub new_session_id: String,
    pub config_id: String,
}

/// `summaryText` of the agent switch marker that links a chat to the fresh
/// session it goes on in.
pub const FRESH_SESSION_SUMMARY: &str = "Continued in a new session.";
