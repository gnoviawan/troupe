//! What the durable tool log keeps beyond `normalize`'s first rules: the path
//! of an update that names no kind, and the text of a session trace.

use serde_json::{json, Map, Value};

use super::normalize::is_file_change_kind;
use crate::acp::session_trace;

/// Whether the paths of a durable tool event may replace those the call
/// holds. Claude names a call's kind first and its path in a later update
/// without one. Such an update (`kind` and `diffStat` absent) must not
/// replace the paths a file change claimed: it names one file of several.
pub(crate) fn keeps_claimed_paths(
    is_update: bool,
    tool_kind: Option<&str>,
    has_diff_stat: bool,
    call_kind: Option<&str>,
    call_has_diff_stat: bool,
    call_has_paths: bool,
) -> bool {
    is_update
        && tool_kind.is_none()
        && !has_diff_stat
        && call_has_paths
        && (call_has_diff_stat || is_file_change_kind(call_kind))
}

/// [`keeps_claimed_paths`] for a fold that reads whole records.
pub(crate) fn keeps_claimed_paths_of(
    is_update: bool,
    tool: &Value,
    call_kind: Option<&str>,
    call_has_paths: bool,
) -> bool {
    keeps_claimed_paths(
        is_update,
        tool.get("kind").and_then(Value::as_str),
        tool.get("diffStat").is_some_and(Value::is_object),
        call_kind,
        false,
        call_has_paths,
    )
}

/// Whether `tool` carries a session trace.
pub(super) fn is_trace(tool: &Map<String, Value>) -> bool {
    tool.get("toolCallId")
        .and_then(Value::as_str)
        .is_some_and(session_trace::is_trace)
}

/// The durable text of a session trace: masked, then bounded.
pub(super) fn add_trace_detail(tool: &Map<String, Value>, reduced: &mut Map<String, Value>) {
    let text = tool
        .get("content")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|item| item.pointer("/content/text")?.as_str())
        .collect::<Vec<_>>()
        .join("\n\n");
    if text.trim().is_empty() {
        return;
    }
    let masked = text
        .lines()
        .map(crate::acp::manager::stderr_ring::redact_line)
        .collect::<Vec<_>>()
        .join("\n");
    let text: String = masked
        .trim()
        .chars()
        .take(session_trace::MAX_DETAIL_CHARS)
        .collect();
    reduced.insert(
        "content".to_string(),
        json!([{ "type": "content", "content": { "type": "text", "text": text } }]),
    );
}

#[cfg(test)]
#[path = "tool_extras_tests.rs"]
mod tests;
