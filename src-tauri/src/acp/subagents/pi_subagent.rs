//! The tool mapper for Pi subagent extensions. Pi has no subagent tool of its
//! own, so the host's Pi wire adapter marks the calls of such extensions with
//! `_meta["troupe/piSubagent"] = {agent, task}` and kind `think`. The marker
//! comes with `rawInput`, which pi-acp often sends first on a
//! `tool_call_update`.
//!
//! The marker alone describes the subagent: `rawInput` differs between
//! extensions. The call's final text is the report, which clients read from
//! the call's content.

use serde_json::{json, Map, Value};

use super::registry::SubagentRecords;
use super::tools::{new_entry, MappedToolEvent, ToolEvent, ToolMapper, ToolView};
use super::{
    bounded_text, native_prompt, SubagentCaps, SubagentSource, SubagentTranscript,
    MAX_PROMPT_CHARS, MAX_TEXT_CHARS,
};

/// `_meta` key of the adapter's marker.
const MARKER: &str = "troupe/piSubagent";

pub(super) const MAPPER: ToolMapper = ToolMapper {
    source: SubagentSource::PiSubagent,
    claims,
    apply,
};

const CAPS: SubagentCaps = SubagentCaps {
    stop: None,
    transcript: SubagentTranscript::Final,
    live_progress: false,
    usage: false,
};

/// The marker in a tool event's `_meta`.
pub(super) fn marker(meta: &Value) -> Option<&Map<String, Value>> {
    meta.get(MARKER)?.as_object()
}

/// The marker is enough. `kind` is not asked for: an update need not repeat it.
fn claims(event: &ToolEvent) -> bool {
    event.pi.is_some()
}

fn apply(
    records: &mut SubagentRecords,
    root: &str,
    event: &ToolEvent,
    now_ms: u64,
) -> MappedToolEvent {
    let record = records.upsert(
        root,
        event.id,
        || new_entry(root, event.id, MAPPER.source, CAPS, now_ms),
        |entry| {
            entry.view.follow(event);
            if let Some(marker) = event.pi {
                describe(&mut entry.view, marker);
            }
            entry.view.fill(&mut entry.record, now_ms);
        },
    );
    // History keeps the text of an event only when the record rides with it.
    // pi-acp can send the text after the event that ended the call.
    let record = record.or_else(|| {
        records
            .record(root, event.id)
            .filter(|record| record.state.is_idle() && has_text(event.content))
            .cloned()
    });
    MappedToolEvent::record(record)
}

/// The task titles the card and is its prompt; the agent is its role, and
/// its title when there is no task. A later marker can complete an earlier one.
fn describe(view: &mut ToolView, marker: &Map<String, Value>) {
    if let Some(agent) = bounded_text(marker.get("agent"), MAX_TEXT_CHARS) {
        view.role = Some(agent.to_string());
    }
    if let Some(task) = bounded_text(marker.get("task"), MAX_PROMPT_CHARS) {
        view.prompt = native_prompt::prompt_of(&[json!({ "type": "text", "text": task })]);
    }
    view.input_title = view
        .prompt
        .as_deref()
        .map(one_line)
        .or_else(|| view.role.clone());
}

/// `text` on one line, bounded as a title.
fn one_line(text: &str) -> String {
    let line: String = text
        .split_whitespace()
        .flat_map(|word| std::iter::once(' ').chain(word.chars()))
        .skip(1)
        .take(MAX_TEXT_CHARS)
        .collect();
    line.trim_end().to_string()
}

/// Whether ACP tool call content holds any text.
fn has_text(content: &[Value]) -> bool {
    content.iter().any(|item| {
        item.get("type").and_then(Value::as_str) == Some("content")
            && item.get("content").is_some_and(|block| {
                block.get("type").and_then(Value::as_str) == Some("text")
                    && bounded_text(block.get("text"), 1).is_some()
            })
    })
}

#[cfg(test)]
#[path = "pi_subagent_tests.rs"]
mod tests;
