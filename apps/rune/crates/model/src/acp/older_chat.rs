//! An older chat (`noProjectChatKind(...) === 'older'`, `lib/no-project-chat.ts`): a legacy session
//! the host filed under no project and that is neither a quick chat nor a crew member's. The chat opens in the quick view
//! and is read-only there (`AgentChatPanel`'s `olderReadOnly`): its history reads, its composer
//! says so and takes no prompt.

use serde_json::Value;

use super::State;
use super::create::QUICK_CHAT_PROJECT;

/// `AgentChatPanel`'s placeholder for an older chat's disabled composer.
pub const OLDER_READ_ONLY: &str = "This older chat is read-only";

impl State {
    /// Whether `session_id` is an older chat: filed under the unassigned project, with no quick
    /// or crew `kind`. The live record decides first, then the session index's row.
    pub fn is_older_chat(&self, session_id: &str) -> bool {
        let session = self.sessions.get(session_id).map(|session| &session.rest);
        let entry = self
            .session_index
            .iter()
            .find(|entry| entry.get("id").and_then(Value::as_str) == Some(session_id));
        let text = |key: &str, from: Option<&serde_json::Map<String, Value>>| {
            from.and_then(|map| map.get(key)).and_then(Value::as_str).map(str::to_owned)
        };
        // `session?.kind ?? entry?.kind`: a live record's kind, even a non-quick one, wins.
        let kind = session.and_then(|rest| rest.get("kind")).filter(|kind| !kind.is_null());
        let kind = match kind {
            Some(kind) => kind.as_str().map(str::to_owned),
            None => text("kind", entry),
        };
        if matches!(kind.as_deref(), Some("quick" | "crew")) {
            return false;
        }
        // `session?.projectId || entry?.projectId`: an empty id falls through.
        let project = text("projectId", session)
            .filter(|id| !id.is_empty())
            .or_else(|| text("projectId", entry));
        project.as_deref() == Some(QUICK_CHAT_PROJECT)
    }
}
