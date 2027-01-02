//! The arguments of a tool call that waits for approval. Claude Agent ACP sends an MCP tool's
//! input in `rawInput` alone, so without them the card names the tool and nothing it would do.

use model::acp::types::Object;
use serde_json::Value;

/// The longest arguments a request shows, as long as its explanation may be.
pub const ARGUMENT_CHARS: usize = 2000;

/// Keys that name the tool itself (Cursor's `_toolName`), which the title already does.
const NAME_KEYS: [&str; 1] = ["_toolName"];

/// The `rawInput` of `call` as indented JSON, cut at [`ARGUMENT_CHARS`]. None when it holds
/// nothing, when the call carries its change as a diff, or when `title` says all of it.
pub fn arguments(call: Option<&Object>, title: &str) -> Option<String> {
    let call = call?;
    let input = call.get("rawInput")?;
    if is_empty(input) {
        return None;
    }
    let content = call.get("content").and_then(Value::as_array).map_or(&[][..], Vec::as_slice);
    if content.iter().any(|item| item.get("type").and_then(Value::as_str) == Some("diff")) {
        return None;
    }
    let redundant = match input {
        Value::Object(fields) => fields.iter().all(|(key, value)| NAME_KEYS.contains(&key.as_str()) || is_empty(value) || in_title(value, title)),
        other => in_title(other, title),
    };
    if redundant {
        return None;
    }
    let pretty = match input {
        Value::String(words) => super::tool_call::pretty_json(words).unwrap_or_else(|| words.trim().to_owned()),
        other => serde_json::to_string_pretty(other).ok()?,
    };
    Some(match pretty.char_indices().nth(ARGUMENT_CHARS) {
        Some((cut, _)) => format!("{}…", &pretty[..cut]),
        None => pretty,
    })
}

fn is_empty(value: &Value) -> bool {
    match value {
        Value::Null => true,
        Value::String(s) => s.trim().is_empty(),
        Value::Array(a) => a.is_empty(),
        Value::Object(o) => o.is_empty(),
        Value::Bool(_) | Value::Number(_) => false,
    }
}

/// Whether `title` shows `value`: a string standing on its own in it, or a path whose tail it
/// names (`Read src/a.rs` for `/work/src/a.rs`).
fn in_title(value: &Value, title: &str) -> bool {
    let Some(value) = value.as_str().map(str::trim) else { return false };
    if stands_in(title, value) {
        return true;
    }
    let absolute = value.starts_with('/') || value.get(1..3).is_some_and(|s| s == ":\\" || s == ":/");
    absolute
        && value
            .char_indices()
            .filter(|(_, c)| matches!(c, '/' | '\\'))
            .map(|(at, _)| &value[at + 1..])
            .any(|tail| !tail.is_empty() && stands_in(title, tail))
}

fn stands_in(title: &str, value: &str) -> bool {
    let word = |c: char| c.is_alphanumeric() || matches!(c, '_' | '-' | '/' | '\\');
    !value.is_empty()
        && title.match_indices(value).any(|(at, _)| {
            let before = title[..at].chars().next_back();
            let after = title[at + value.len()..].chars().next();
            !before.is_some_and(word) && !after.is_some_and(word)
        })
}
