//! OpenCode 2 subagents: the `subagent` tool call (`rawInput {agent,
//! description, prompt, model?}`, `rawOutput.metadata {sessionID, status}`),
//! and what the wire adapter adds to a native `subagent_update`.

use serde_json::{Map, Value};

use super::native_prompt;
use super::tools::{ToolEvent, ToolView};
use super::{bounded_text, AgentFamily, Subagent, MAX_PROMPT_CHARS, MAX_TEXT_CHARS};

/// `_meta` key on a `subagent_update` from the OpenCode adapter.
pub(crate) const CHILD_META: &str = "troupe/opencodeChild";

/// Whether `event` is an OpenCode 2 `subagent` call.
pub(super) fn claims(event: &ToolEvent) -> bool {
    event.agent == AgentFamily::OpenCode
        && event.input().is_some_and(|input| {
            bounded_text(input.get("agent"), MAX_TEXT_CHARS).is_some()
                && bounded_text(input.get("prompt"), MAX_PROMPT_CHARS).is_some()
        })
}

/// Read the fields of an OpenCode 2 call. A launch that leaves its child
/// `running` is background work.
pub(super) fn absorb(view: &mut ToolView, event: &ToolEvent) {
    if event.agent != AgentFamily::OpenCode {
        return;
    }
    if let Some(input) = event.input() {
        if let Some(role) = bounded_text(input.get("agent"), MAX_TEXT_CHARS) {
            view.role = Some(role.to_string());
        }
        if let Some(model) = bounded_text(input.get("model"), MAX_TEXT_CHARS) {
            view.model = Some(model.to_string());
        }
    }
    let meta = event.raw_output.and_then(|output| output.get("metadata"));
    if let Some(meta) = meta {
        view.background |= meta.get("status").and_then(Value::as_str) == Some("running")
            && meta.get("sessionID").is_some_and(Value::is_string);
    }
}

/// Fill a native record with what the launch call said.
pub(crate) fn describe(record: &mut Subagent, update: &Map<String, Value>) {
    let Some(facts) = update.get("_meta").and_then(|meta| meta.get(CHILD_META)) else {
        return;
    };
    // OpenCode reports no usage of a child.
    record.caps.usage = false;
    if let Some(role) = bounded_text(facts.get("role"), MAX_TEXT_CHARS) {
        record.role = Some(role.to_string());
    }
    if let Some(model) = bounded_text(facts.get("model"), MAX_TEXT_CHARS) {
        record.model = Some(model.to_string());
    }
    if let Some(prompt) = facts.get("prompt").and_then(Value::as_str) {
        let block = serde_json::json!({ "type": "text", "text": prompt });
        if let Some(prompt) = native_prompt::prompt_of(&[block]) {
            native_prompt::keep_first_prompt(record, prompt);
        }
    }
}

#[cfg(test)]
#[path = "opencode_tests.rs"]
mod tests;
