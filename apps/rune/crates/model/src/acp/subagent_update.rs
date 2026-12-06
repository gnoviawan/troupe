//! The structured sub-agent wake payload the host records on a wake prompt's text block under
//! ACP `_meta["troupe.dev/subagentUpdate"]`. Port of `subagent-update.ts`' validation: a wake
//! prompt is a user message on the wire, but it is not a user turn.

use serde_json::{Map, Value};

use super::types::ChatMessage;

/// The `_meta` key the host writes the wake payload under (`SUBAGENT_UPDATE_META_KEY`).
pub const SUBAGENT_UPDATE_META_KEY: &str = "troupe.dev/subagentUpdate";

enum Item {
    Known,
    Unknown,
    Invalid,
}

fn optional_string(raw: &Map<String, Value>, key: &str) -> bool {
    raw.get(key).is_none_or(Value::is_string)
}

fn required_string(raw: &Map<String, Value>, key: &str) -> bool {
    raw.get(key).is_some_and(Value::is_string)
}

fn parse_item(raw: &Value) -> Item {
    let Some(raw) = raw.as_object() else { return Item::Invalid };
    let kind = raw.get("kind").and_then(Value::as_str);
    let known = matches!(kind, Some("settled" | "message" | "question"));
    let base = ["runId", "title", "agentName"].iter().all(|k| required_string(raw, k))
        && ["agentId", "configId"].iter().all(|k| optional_string(raw, k));
    if !base {
        return if known { Item::Invalid } else { Item::Unknown };
    }
    let valid = match kind {
        Some("settled") => {
            matches!(raw.get("state").and_then(Value::as_str), Some("completed" | "failed" | "cancelled"))
                && ["excerpt", "error", "branch", "diffStat"].iter().all(|k| optional_string(raw, k))
        }
        Some("message") => required_string(raw, "text"),
        Some("question") => {
            required_string(raw, "questionId")
                && required_string(raw, "question")
                && raw.get("options").and_then(Value::as_array).is_some_and(|o| o.iter().all(Value::is_string))
        }
        _ => return Item::Unknown,
    };
    if valid { Item::Known } else { Item::Invalid }
}

fn valid_update(raw: &Value) -> bool {
    let Some(raw) = raw.as_object() else { return false };
    if raw.get("version").and_then(Value::as_f64) != Some(1.0) {
        return false;
    }
    let Some(items) = raw.get("items").and_then(Value::as_array) else { return false };
    let mut known = 0;
    for item in items {
        match parse_item(item) {
            Item::Invalid => return false,
            Item::Known => known += 1,
            Item::Unknown => {}
        }
    }
    known > 0
}

/// Whether `blocks` carry a valid wake payload (`parseSubagentUpdate(blocks) !== null`). The
/// first block whose `_meta` has the key decides; malformed metadata is a plain prompt.
pub fn is_subagent_update(blocks: &[Value]) -> bool {
    let decided = blocks.iter().find_map(|b| b.get("_meta")?.as_object()?.get(SUBAGENT_UPDATE_META_KEY));
    decided.is_some_and(valid_update)
}

/// A user message that starts a turn: a user message that is not a subagent wake
/// (`role === 'user' && !message.subagentUpdate`).
pub fn is_user_turn(message: &ChatMessage) -> bool {
    message.role == super::types::Role::User && !is_subagent_update(&message.blocks)
}
