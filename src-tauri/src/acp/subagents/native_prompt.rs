//! The task an RFD `session_message` gives a native subagent, and whether
//! the agent on the connection reports a subagent's usage.

use serde_json::Value;

use super::{bounded_text, Subagent, MAX_PROMPT_CHARS};

/// Longest prompt kept, in serialized bytes. The durable log drops the whole
/// prompt of a record over 16 KiB, so a long one is cut to fit.
const MAX_PROMPT_BYTES: usize = 10 * 1024;

/// `agentInfo.name` of Claude Agent ACP, whose idle states carry no usage.
const CLAUDE_ADAPTER: &str = "@agentclientprotocol/claude-agent-acp";

/// Whether the agent that names itself `name` sends no subagent usage.
pub(crate) fn sends_no_usage(name: Option<&str>) -> bool {
    name == Some(CLAUDE_ADAPTER)
}

/// The text of a message's content blocks, bounded.
pub(crate) fn prompt_of(content: &[Value]) -> Option<String> {
    let parts: Vec<&str> = content
        .iter()
        .filter(|block| block.get("type").and_then(Value::as_str) == Some("text"))
        .filter_map(|block| bounded_text(block.get("text"), MAX_PROMPT_CHARS))
        .collect();
    let joined = Value::String(parts.join("\n\n"));
    let text = bounded_text(Some(&joined), MAX_PROMPT_CHARS)?;
    let mut bytes = 0;
    let mut end = text.len();
    for (at, c) in text.char_indices() {
        bytes += match c {
            '"' | '\\' | '\n' | '\r' | '\t' | '\u{8}' | '\u{c}' => 2,
            c if c < ' ' => 6,
            c => c.len_utf8(),
        };
        if bytes > MAX_PROMPT_BYTES {
            end = at;
            break;
        }
    }
    Some(text[..end].trim_end().to_string())
}

/// Keep the first task `record`'s subagent was given.
pub(crate) fn keep_first_prompt(record: &mut Subagent, prompt: String) {
    if record.prompt.is_none() {
        record.prompt = Some(prompt);
    }
}

#[cfg(test)]
#[path = "native_prompt_tests.rs"]
mod tests;
