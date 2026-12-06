//! The host's per-chat activity (`chat_activity` watch, `chat-activity-store.ts`) and what the
//! rail rows make of it: a chat's live state (`liveStateOf`, `CHAT_LIVE_STATE_WORD`), the
//! project row's needs-you count outside the rows it already shows (`attentionOutsideRows`),
//! a multi-agent chat's stack (`stackAgentIds`), and the row's accessible name and tooltip.

use std::collections::BTreeMap;

use serde::Deserialize;
use serde_json::Value;

/// The host's unassigned-project sentinel: it names no project.
const UNASSIGNED: &str = "__unassigned__";

/// The newest turn end the host saw for a chat (`ChatTurnEnd`).
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TurnEnd {
    pub seq: u64,
    pub log_epoch: String,
}

/// One chat's activity (`ChatActivityRecord`).
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Record {
    /// A prompt turn is open or the agent works outside one.
    #[serde(default)]
    pub busy: bool,
    /// A permission, question or elicitation waits for an answer.
    #[serde(default)]
    pub needs_you: bool,
    /// The newest turn end is past the shared last-read marker.
    #[serde(default)]
    pub unread: bool,
    #[serde(default)]
    pub turn_end: Option<TurnEnd>,
    /// The project the chat was created in, when the host has a record of it.
    #[serde(default)]
    pub project_id: Option<String>,
}

impl Record {
    fn idle(&self) -> bool {
        !self.busy && !self.needs_you && !self.unread && self.turn_end.is_none()
    }

    /// The record's project; the unassigned sentinel and an empty id name none.
    #[must_use]
    pub fn project(&self) -> Option<&str> {
        self.project_id.as_deref().filter(|p| !p.is_empty() && *p != UNASSIGNED)
    }
}

/// The notice a Codex chat shows when Codex signed out (`CODEX_CLI_SIGNED_OUT_MESSAGE`).
pub const CODEX_SIGNED_OUT: &str = "Codex signed out. Sign in again to continue this chat.";

/// The parts of this client's own session of an open chat that its Needs you reads
/// (`LocalChatSession` plus the agent's status).
#[derive(Clone, Copy, Debug, Default)]
pub struct LocalChat<'a> {
    /// The session's `projectId`; empty when it has none.
    pub project_id: &'a str,
    /// The session is `closed`.
    pub closed: bool,
    pub last_error: Option<&'a str>,
    /// The session's agent status (`agentStatus[session.agentId]`).
    pub agent_status: Option<&'a str>,
}

/// `chatNeedsYou`: the host holds a permission, question or elicitation of the chat, or, for
/// a chat this client has open (`local`), its agent disconnected or it is closed and cannot
/// resume by itself (a failed resume, or Codex signed out). A cleanly stopped chat and a
/// finished turn, even one that ended in an error, are not Needs you. Every place that counts
/// or marks a needs-you chat reads this, so a chat never reads differently in two places.
#[must_use]
pub fn chat_needs_you(record: Option<&Record>, local: Option<&LocalChat<'_>>) -> bool {
    if record.is_some_and(|r| r.needs_you) {
        return true;
    }
    let Some(local) = local.filter(|l| !l.project_id.is_empty()) else { return false };
    let cannot_resume = crate::acp::queries::is_resume_failure_error(local.last_error) || local.last_error == Some(CODEX_SIGNED_OUT);
    (local.closed && cannot_resume) || local.agent_status == Some("disconnected")
}

/// Every chat's record, by session id. Never persisted: the watch sends the whole state on
/// subscribe.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ChatActivity {
    pub sessions: BTreeMap<String, Record>,
}

#[derive(Deserialize)]
struct WatchState {
    #[serde(default)]
    sessions: BTreeMap<String, Record>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct WatchDelta {
    session_id: String,
    #[serde(flatten)]
    record: Record,
}

impl ChatActivity {
    /// The watch's full state (`replace`). An unreadable frame leaves the records as they were.
    ///
    /// # Errors
    /// The frame is not a `ChatActivityWatchState`.
    pub fn replace(&mut self, state: Value) -> Result<usize, serde_json::Error> {
        let state: WatchState = serde_json::from_value(state)?;
        self.sessions = state.sessions;
        Ok(self.sessions.len())
    }

    /// One chat's record as it stands (`apply`); an idle record is dropped.
    ///
    /// # Errors
    /// The frame is not a `ChatActivityWatchDelta`.
    pub fn apply(&mut self, delta: Value) -> Result<(), serde_json::Error> {
        let WatchDelta { session_id, record } = serde_json::from_value(delta)?;
        if record.idle() {
            self.sessions.remove(&session_id);
        } else {
            self.sessions.insert(session_id, record);
        }
        Ok(())
    }

    #[must_use]
    pub fn get(&self, session_id: &str) -> Option<&Record> {
        self.sessions.get(session_id)
    }
}

/// A chat row's live state (`ProjectChatLiveState`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LiveState {
    NeedsYou,
    Running,
    /// A turn finished and nobody has opened the chat since.
    Done,
    Idle,
}

/// `liveStateOf`: needs you first, then a running turn, then an unread turn end.
#[must_use]
pub fn live_state(needs_you: bool, busy: bool, unread: bool) -> LiveState {
    if needs_you {
        LiveState::NeedsYou
    } else if busy {
        LiveState::Running
    } else if unread {
        LiveState::Done
    } else {
        LiveState::Idle
    }
}

impl LiveState {
    /// `CHAT_LIVE_STATE_WORD`: the rail row's accessible and tooltip word; idle has none.
    #[must_use]
    pub fn rail_word(self) -> Option<&'static str> {
        match self {
            LiveState::NeedsYou => Some("Needs you"),
            LiveState::Running => Some("Running"),
            LiveState::Done => Some("Finished · not opened yet"),
            LiveState::Idle => None,
        }
    }

    /// `CHAT_STATUS_WORD` (`useChatLiveState`): the phone row's status word.
    #[must_use]
    pub fn status_word(self) -> Option<&'static str> {
        match self {
            LiveState::Done => Some("New activity"),
            other => other.rail_word(),
        }
    }
}

/// `needsYouLabel`.
#[must_use]
pub fn needs_you_label(count: usize) -> String {
    if count == 1 { "1 needs you".to_owned() } else { format!("{count} need you") }
}

/// `stackAgentIds`: consecutive duplicates collapse (a → a → b is two agents); order is kept.
#[must_use]
pub fn stack_agent_ids(agents: &[String]) -> Vec<String> {
    let mut ids: Vec<String> = Vec::new();
    for id in agents {
        if ids.last() != Some(id) {
            ids.push(id.clone());
        }
    }
    ids
}

/// More agents than this show the first four and "+N" (`STACK_MAX`).
pub const STACK_MAX: usize = 5;

/// `STACK_LAYOUT`: the glyph size and each glyph's top-left corner inside the 14 px box for
/// `shown` agents (2 to 5).
#[must_use]
pub fn stack_layout(shown: usize) -> (f32, &'static [(f32, f32)]) {
    match shown.clamp(2, 5) {
        2 => (9.0, &[(0.0, 0.0), (5.0, 5.0)]),
        3 => (8.0, &[(0.0, 0.0), (6.0, 0.0), (3.0, 6.0)]),
        4 => (7.0, &[(0.0, 0.0), (7.0, 0.0), (0.0, 7.0), (7.0, 7.0)]),
        _ => (7.0, &[(0.0, 0.0), (7.0, 0.0), (0.0, 7.0), (7.0, 7.0), (3.5, 3.5)]),
    }
}

/// `startedByLabeler`: "Started by <title>" when the chat that started this one is indexed.
#[must_use]
pub fn started_by_label(started_by: Option<&str>, title_of: impl Fn(&str) -> Option<String>) -> Option<String> {
    started_by.and_then(title_of).map(|title| format!("Started by {title}"))
}

/// The rail row's accessible name: title, the agent count of a multi-agent chat, who started
/// it, and the live word.
#[must_use]
pub fn chat_row_label(title: &str, agents: usize, started_by: Option<&str>, word: Option<&str>) -> String {
    let count = (agents >= 2).then(|| format!("{agents} agents"));
    [Some(title), count.as_deref(), started_by, word].into_iter().flatten().filter(|p| !p.is_empty()).collect::<Vec<_>>().join(", ")
}

/// The tooltip's second line for an idle chat: who started it and how long ago ("3h ago",
/// or "now").
#[must_use]
pub fn tooltip_detail(started_by: Option<&str>, age: &str) -> String {
    let ago = if age.is_empty() || age == "now" { age.to_owned() } else { format!("{age} ago") };
    [started_by.unwrap_or_default(), ago.as_str()].into_iter().filter(|p| !p.is_empty()).collect::<Vec<_>>().join(" · ")
}

/// `attentionOutsideRows`: the project's needs-you chats its list does not draw, and the first
/// of them. `rows` is the list in order; a row is drawn when `shown(index)` holds.
/// `needs_you` maps each needs-you chat to its project.
#[must_use]
pub fn attention_outside_rows(
    project_id: &str,
    needs_you: &BTreeMap<String, String>,
    rows: &[&str],
    shown: impl Fn(usize) -> bool,
) -> (usize, Option<String>) {
    let covered: Vec<&str> = rows.iter().enumerate().filter(|(i, _)| shown(*i)).map(|(_, id)| *id).collect();
    let mut count = 0;
    let mut first = None;
    for (id, owner) in needs_you {
        if owner != project_id || covered.contains(&id.as_str()) {
            continue;
        }
        count += 1;
        first.get_or_insert_with(|| id.clone());
    }
    (count, first)
}

#[cfg(test)]
#[path = "chat_activity_tests.rs"]
mod tests;
