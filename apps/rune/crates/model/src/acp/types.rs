//! The records the chat model holds, typed where the model reads them. Each
//! keeps the fields a later slice owns in a flattened `rest`, so a record
//! round-trips through the model unchanged.

use serde::{Deserialize, Deserializer, Serialize, Serializer};
use serde_json::{Map, Value};

/// A JSON object: a content block or a tool call, as the agent sent it.
pub type Object = Map<String, Value>;

/// A field that is absent (`None`), `null` (`Some(None)`) or set.
pub mod nullable {
    use super::{Deserialize, Deserializer, Serialize, Serializer};

    pub fn serialize<T: Serialize, S: Serializer>(
        value: &Option<Option<T>>,
        serializer: S,
    ) -> Result<S::Ok, S::Error> {
        match value {
            Some(inner) => inner.serialize(serializer),
            None => serializer.serialize_none(),
        }
    }

    pub fn deserialize<'de, T: Deserialize<'de>, D: Deserializer<'de>>(
        deserializer: D,
    ) -> Result<Option<Option<T>>, D::Error> {
        Option::<T>::deserialize(deserializer).map(Some)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SessionStatus {
    Initializing,
    Active,
    Error,
    Closed,
}

/// A `session/load` replay in flight: `pending` until the first replayed
/// chunk, `streaming` after it replaced the transcript.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Replaying {
    Pending,
    Streaming,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Compaction {
    Started,
    Failed,
}

/// The live OpenCode compaction and retry line. `null` fields are cleared.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OpencodeNotice {
    pub compaction: Option<Compaction>,
    pub retry_attempt: Option<f64>,
    /// Epoch ms of OpenCode's next retry (`nextRetryAt`), when it sent one that parses.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub retry_at: Option<f64>,
    /// The provider error that caused the retry.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub retry_error: Option<String>,
    /// `auto` or `manual`, while a compaction runs or after it failed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub compaction_reason: Option<String>,
    /// Why the compaction failed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub compaction_error: Option<String>,
}

/// `OPENCODE_DETAIL_MAX`: the longest provider error the status line shows, in characters.
pub const OPENCODE_DETAIL_MAX: usize = 120;

/// `opencodeDetail`: one line of a provider error, whitespace collapsed, clipped with an
/// ellipsis.
#[must_use]
pub fn opencode_detail(text: Option<&str>) -> Option<String> {
    // JavaScript's `\s`: U+FEFF is whitespace, U+0085 is not (`crate::js_trim`).
    let line = text
        .unwrap_or_default()
        .split(|c: char| c == '\u{feff}' || (c.is_whitespace() && c != '\u{85}'))
        .filter(|word| !word.is_empty())
        .collect::<Vec<_>>()
        .join(" ");
    if line.is_empty() {
        return None;
    }
    if line.chars().count() > OPENCODE_DETAIL_MAX {
        let head: String = line.chars().take(OPENCODE_DETAIL_MAX - 1).collect();
        return Some(format!("{head}\u{2026}"));
    }
    Some(line)
}

fn with_detail(head: String, detail: Option<&str>) -> String {
    match opencode_detail(detail) {
        Some(line) => format!("{head} \u{b7} {line}"),
        None => head,
    }
}

impl OpencodeNotice {
    /// `opencodeStatusLine`: the line a running turn shows in place of "Working…". A retry
    /// with a known time counts down to it at `now_ms` (whole seconds, rounded up); the
    /// provider's error follows after a middle dot (#2951).
    #[must_use]
    pub fn status_line(&self, now_ms: f64) -> Option<String> {
        if let Some(attempt) = self.retry_attempt {
            let wait = self.retry_at.map_or(0.0, |at| ((at - now_ms) / 1000.0).ceil());
            let attempt = crate::js_number(attempt);
            let head = if wait > 0.0 {
                format!("Retrying in {}s, attempt {attempt}", crate::js_number(wait))
            } else {
                format!("Retrying, attempt {attempt}")
            };
            return Some(with_detail(head, self.retry_error.as_deref()));
        }
        match self.compaction {
            Some(Compaction::Started) if self.compaction_reason.as_deref() == Some("auto") => {
                Some("Compacting context automatically".to_owned())
            }
            Some(Compaction::Started) => Some("Compacting context".to_owned()),
            Some(Compaction::Failed) => {
                Some(with_detail("Compaction failed".to_owned(), self.compaction_error.as_deref()))
            }
            None => None,
        }
    }

    /// When the countdown shows another number: the ms from `now_ms` to the next whole
    /// second before the retry time. `None` without a future retry time.
    #[must_use]
    pub fn next_tick_ms(&self, now_ms: f64) -> Option<f64> {
        let at = self.retry_at.filter(|_| self.retry_attempt.is_some())?;
        let left = at - now_ms;
        if left <= 0.0 {
            return None;
        }
        let step = left % 1000.0;
        Some(if step == 0.0 { 1000.0 } else { step })
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Session {
    pub id: String,
    pub agent_id: String,
    pub status: SessionStatus,
    pub title: Option<String>,
    pub active_turn: bool,
    pub open_turn_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub agent_working: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none", with = "nullable")]
    pub replaying: Option<Option<Replaying>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub opencode_notice: Option<OpencodeNotice>,
    /// Absent when an agent failure carried no message, as `undefined`.
    #[serde(default, skip_serializing_if = "Option::is_none", with = "nullable")]
    pub last_error: Option<Option<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none", with = "nullable")]
    pub last_error_code: Option<Option<f64>>,
    #[serde(default, skip_serializing_if = "Option::is_none", with = "nullable")]
    pub last_error_data: Option<Option<Value>>,
    /// The commands the agent that reported them left running.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub background_commands: Option<Value>,
    #[serde(flatten)]
    pub rest: Object,
}

impl Session {
    pub fn replaying(&self) -> Option<Replaying> {
        self.replaying.flatten()
    }

    /// `acceptsSessionTranscriptEvents`: a live session, or a closed one
    /// whose `session/load` replay is in flight.
    pub fn accepts_transcript_events(&self) -> bool {
        self.status != SessionStatus::Closed || self.replaying().is_some()
    }

    /// `sessionTurnBusy`: a prompt turn is open, or the agent works on its
    /// own while the chat is live.
    pub fn turn_busy(&self) -> bool {
        if self
            .open_turn_id
            .as_deref()
            .is_some_and(|id| !id.is_empty())
            || self.active_turn
        {
            return true;
        }
        self.agent_working == Some(true)
            && !matches!(self.status, SessionStatus::Closed | SessionStatus::Error)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Role {
    User,
    Agent,
    Thought,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChatMessage {
    pub id: String,
    pub role: Role,
    pub blocks: Vec<Value>,
    pub streaming: bool,
    pub timestamp: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub seq: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub host_seq: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub message_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub read_only_guard: Option<String>,
    #[serde(flatten)]
    pub rest: Object,
}

/// The title a chat shows before the agent names it (`deriveTitle` in
/// `acp-history-persistence.ts`): its first user message with every pill as plain text, trimmed,
/// then the first line cut to 48 characters. None when there is no readable text, so the caller
/// falls back to its own placeholder.
#[must_use]
pub fn derived_title(messages: &[ChatMessage]) -> Option<String> {
    let first = messages.iter().find(|message| {
        message.role == Role::User && message.rest.get("subagentUpdate").is_none_or(Value::is_null)
    })?;
    let shown = first
        .blocks
        .iter()
        .map(|block| match block.get("type").and_then(Value::as_str) {
            Some("text") => block.get("text").and_then(Value::as_str).unwrap_or_default(),
            _ => "",
        })
        .collect::<Vec<_>>()
        .join(" ");
    let text = crate::composer::wire::title_text(&shown);
    let line = crate::js_trim(text.split('\n').next().unwrap_or_default());
    if line.is_empty() {
        return None;
    }
    let mut title: String = line.chars().take(48).collect();
    if line.chars().count() > 48 {
        title.push('…');
    }
    Some(title)
}

/// Where a record sits in a session's durable log. `log_epoch` is `None`
/// when the transport has no epoch yet.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LogPoint {
    pub log_epoch: Option<String>,
    pub seq: u64,
}

impl LogPoint {
    /// `isAfter`: another epoch, or a later seq in the same one.
    pub fn is_after(&self, earlier: &Self) -> bool {
        self.log_epoch != earlier.log_epoch || self.seq > earlier.seq
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UsageCost {
    pub amount: f64,
    pub currency: String,
}

/// Context window use the agent reported for a session.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Usage {
    pub used: f64,
    pub size: f64,
    pub baseline_used: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cost: Option<UsageCost>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rate_limit: Option<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub updated_at: Option<f64>,
    pub source: String,
    /// The agent reports once per turn, so there is no setup baseline.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub per_turn: bool,
    /// The count is from before a compaction.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub stale: bool,
}

/// One row of a session's plan. An agent sends it as an open object, and
/// its key order shows in the snapshot fence, so it stays one.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct PlanEntry(pub Object);

impl PlanEntry {
    pub fn get(&self, key: &str) -> Option<&Value> {
        self.0.get(key)
    }

    /// A string field, as `typeof entry[key] === 'string'`.
    pub fn text(&self, key: &str) -> Option<&str> {
        self.0.get(key).and_then(Value::as_str)
    }

    pub fn content(&self) -> &str {
        self.text("content").unwrap_or_default()
    }
}

#[cfg(test)]
#[path = "opencode_status_tests.rs"]
mod opencode_status_tests;
