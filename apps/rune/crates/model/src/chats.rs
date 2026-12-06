//! The host's persisted chats as the rail and the phone drawer list them: the
//! `list_persisted_sessions` reply, newest first, read again on every
//! `chat_history` watch frame.

use serde::Deserialize;

/// One persisted chat (`PersistedSessionSummary`, the fields the lists show).
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Chat {
    pub session_id: String,
    #[serde(default)]
    pub project_id: Option<String>,
    /// A chat nobody has prompted yet comes with `"title": null`, which reads as
    /// `UNTITLED_HOST_TITLE` (`fromPersistedSessionSummary`).
    #[serde(default = "untitled", deserialize_with = "null_as_untitled")]
    pub title: String,
    /// Epoch milliseconds.
    #[serde(default)]
    pub last_activity_at: f64,
    /// The folder the chat's agent runs in.
    #[serde(default)]
    pub cwd: Option<String>,
    /// Epoch milliseconds.
    #[serde(default)]
    pub created_at: f64,
    /// `quick` for a quick chat.
    #[serde(default)]
    pub kind: Option<String>,
    #[serde(default)]
    pub discovered: bool,
    #[serde(default)]
    pub model_name: Option<String>,
    #[serde(default)]
    pub model_id: Option<String>,
    #[serde(default)]
    pub worktree_path: Option<String>,
    #[serde(default)]
    pub worktree_branch: Option<String>,
    /// The parent chat whose agent started this one, when it is a sub-agent chat.
    #[serde(default)]
    pub started_by: Option<String>,
}

/// The project id the host files quick and older chats under (`UNASSIGNED_PROJECT_ID`).
pub const UNASSIGNED_PROJECT: &str = "__unassigned__";

/// The title a listed chat reads with before anyone names it (`UNTITLED_HOST_TITLE`).
pub const UNTITLED_HOST_TITLE: &str = "Untitled Chat";

fn untitled() -> String {
    UNTITLED_HOST_TITLE.to_owned()
}

fn null_as_untitled<'de, D: serde::Deserializer<'de>>(d: D) -> Result<String, D::Error> {
    Option::<String>::deserialize(d).map(|title| title.unwrap_or_else(untitled))
}

impl Chat {
    /// A quick chat is one the host stamped `kind: "quick"` (`quickSessions`). The host
    /// files it under the `__unassigned__` project sentinel, so the project id does not
    /// decide it; a legacy unassigned chat with no `kind` is not a quick chat.
    #[must_use]
    pub fn is_quick(&self) -> bool {
        self.kind.as_deref() == Some("quick")
    }

    /// The chat's project; the host's unassigned sentinel (a quick or older chat) and an empty
    /// id name none (`chatProjectId`).
    #[must_use]
    pub fn project(&self) -> Option<&str> {
        self.project_id.as_deref().filter(|p| !p.is_empty() && *p != UNASSIGNED_PROJECT)
    }

    /// The title someone or the agent gave this chat: None while it is empty or still the
    /// untitled placeholder, so a caller can fall back to the agent's name.
    #[must_use]
    pub fn named_title(&self) -> Option<&str> {
        let title = crate::js_trim(&self.title);
        (!title.is_empty() && title != UNTITLED_HOST_TITLE).then_some(self.title.as_str())
    }

    /// The title a row shows; an untitled chat (blank by `String.trim`) reads "New chat".
    #[must_use]
    pub fn label(&self) -> &str {
        if crate::js_trim(&self.title).is_empty() {
            "New chat"
        } else {
            &self.title
        }
    }
}

/// The chats this client knows, newest first.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Chats {
    pub list: Vec<Chat>,
    pub is_loaded: bool,
}

impl Chats {
    /// Replaces the list with a reply, ordered newest first (ties by id, so a
    /// reload paints the same order).
    pub fn replace(&mut self, mut list: Vec<Chat>) {
        list.sort_by(|a, b| {
            b.last_activity_at
                .total_cmp(&a.last_activity_at)
                .then_with(|| a.session_id.cmp(&b.session_id))
        });
        self.list = list;
        self.is_loaded = true;
    }

    /// The project's chats, newest first.
    pub fn of_project<'a>(&'a self, project_id: &'a str) -> impl Iterator<Item = &'a Chat> + 'a {
        self.list
            .iter()
            .filter(move |c| c.project_id.as_deref() == Some(project_id))
    }

    pub fn quick(&self) -> impl Iterator<Item = &Chat> {
        self.list.iter().filter(|c| c.is_quick())
    }

    pub fn get(&self, session_id: &str) -> Option<&Chat> {
        self.list.iter().find(|c| c.session_id == session_id)
    }

    /// Drops a chat the host deleted, before the next list lands.
    pub fn remove(&mut self, session_id: &str) {
        self.list.retain(|c| c.session_id != session_id);
    }
}

#[cfg(test)]
#[path = "chats_tests.rs"]
mod tests;
