//! Notices of an agent and the trace a compaction leaves in a chat.
//!
//! Each is recorded as a finished tool call whose id starts with [`PREFIX`]
//! and names its kind (`troupe-trace:<kind>:<id>`). A tool call already has a
//! place in the transcript, survives a reload and is no part of a reply. The
//! Rune client draws these as rows of their own (`model::acp::session_trace`);
//! an older client shows the title as a card.

use serde_json::{json, Value};

pub(crate) const PREFIX: &str = "troupe-trace:";

/// Longest title and detail, in characters.
pub(crate) const MAX_TITLE_CHARS: usize = 300;
pub(crate) const MAX_DETAIL_CHARS: usize = 8_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Kind {
    Info,
    Warning,
    Error,
    Compaction,
}

impl Kind {
    const ALL: [Self; 4] = [Self::Info, Self::Warning, Self::Error, Self::Compaction];

    fn name(self) -> &'static str {
        match self {
            Self::Info => "info",
            Self::Warning => "warning",
            Self::Error => "error",
            Self::Compaction => "compaction",
        }
    }

    /// The kind of an ACP notice. An unknown severity reads as information.
    pub(crate) fn of_severity(severity: Option<&str>) -> Self {
        match severity {
            Some("warning") => Self::Warning,
            Some("error") => Self::Error,
            _ => Self::Info,
        }
    }
}

pub(crate) fn id(kind: Kind, id: &str) -> String {
    format!("{PREFIX}{}:{id}", kind.name())
}

pub(crate) fn is_trace(tool_call_id: &str) -> bool {
    tool_call_id
        .strip_prefix(PREFIX)
        .and_then(|rest| rest.split(':').next())
        .is_some_and(|kind| Kind::ALL.iter().any(|known| known.name() == kind))
}

/// Whether `tool`, a call or an update of one, carries a trace: no tool ran.
pub(crate) fn is_carrier(tool: &Value) -> bool {
    tool["toolCallId"].as_str().is_some_and(is_trace)
}

pub(crate) fn bounded(text: &str, max: usize) -> String {
    let text = text.trim();
    match text.char_indices().nth(max) {
        Some((cut, _)) => format!("{}…", text[..cut].trim_end()),
        None => text.to_string(),
    }
}

/// Clients hide a call whose title names a plan tool.
fn title_of(title: &str) -> String {
    let title = bounded(title, MAX_TITLE_CHARS);
    let mut probe = serde_json::Map::new();
    probe.insert("title".into(), json!(title));
    if crate::acp::session_persistence::is_plan_tool(&probe) {
        format!("Notice: {title}.")
    } else {
        title
    }
}

/// The `tool_call` (or, with `update`, `tool_call_update`) that carries a trace.
pub(crate) fn carrier(id: &str, title: &str, detail: &str, failed: bool, update: bool) -> Value {
    let mut call = json!({
        "sessionUpdate": if update { "tool_call_update" } else { "tool_call" },
        "toolCallId": id,
        "title": title_of(title),
        "status": if failed { "failed" } else { "completed" },
    });
    if !update {
        call["kind"] = json!("other");
    }
    let detail = bounded(detail, MAX_DETAIL_CHARS);
    if !detail.is_empty() {
        call["content"] =
            json!([{ "type": "content", "content": { "type": "text", "text": detail } }]);
    }
    call
}

/// The `_meta` key of a `session_info_update` that only the host's own wire
/// adapter writes and the driver takes (`manager::claude_signals`).
pub(crate) const SIGNAL: &str = "troupe/claudeSignal";
