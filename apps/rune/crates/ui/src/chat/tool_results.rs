//! What Troupe's own MCP tools returned, read back from a settled tool call: the user's answer to
//! `ask_user` (kept on the transcript row once the live question panel closes) and the run a
//! `subagent_start` launched (so the agent's call folds into the host's sub-agent card instead of
//! showing twice). Ported from `tool-call-results.ts`; `tools/parity/vectors/out/tool-call` pins
//! both.

use model::js_trim;
use serde_json::{Map, Value};

use super::tool_call::{PRETTY_JSON_MAX_DEPTH, nesting_exceeds};
use super::tool_names::troupe_tool_name;

type Object = model::acp::types::Object;

/// `AskUserAnswer`: the host's `ask_user` result, `{answers, free_text, cancelled}`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AskUserAnswer {
    /// Option labels the user picked.
    pub answers: Vec<String>,
    /// What the user typed.
    pub free_text: Option<String>,
    /// True when the user dismissed the question.
    pub cancelled: bool,
}

/// `RESULT_DEPTH`: how far into an agent's result envelope the tool's own JSON may sit.
const RESULT_DEPTH: i32 = 4;

/// `ENVELOPE_KEYS`: keys an agent wraps an MCP tool result in (Codex `Ok`, MCP `content`, ...).
const ENVELOPE_KEYS: [&str; 6] = ["structuredContent", "content", "Ok", "result", "output", "text"];

fn parse_object(text: &str) -> Option<Map<String, Value>> {
    let json = js_trim(text);
    if !json.starts_with('{') || nesting_exceeds(json.as_bytes(), PRETTY_JSON_MAX_DEPTH) {
        return None;
    }
    match serde_json::from_str::<Value>(json) {
        Ok(Value::Object(map)) => Some(map),
        _ => None,
    }
}

/// `findIn`: the first object in `value` (a JSON text, a text block, an envelope) `accept` takes.
fn find_in<T>(value: Option<&Value>, accept: &dyn Fn(&Map<String, Value>) -> Option<T>, depth: i32) -> Option<T> {
    if depth < 0 {
        return None;
    }
    match value? {
        Value::String(text) => parse_object(text).and_then(|obj| accept(&obj)),
        Value::Array(items) => items.iter().find_map(|item| find_in(Some(item), accept, depth - 1)),
        Value::Object(obj) => accept(obj).or_else(|| ENVELOPE_KEYS.iter().find_map(|key| find_in(obj.get(*key), accept, depth - 1))),
        _ => None,
    }
}

/// `findResult`: the tool's JSON result, from its text content first, then its raw output.
fn find_result<T>(tool: &Object, accept: &dyn Fn(&Map<String, Value>) -> Option<T>) -> Option<T> {
    let items = tool.get("content").and_then(Value::as_array).map_or(&[][..], Vec::as_slice);
    let from_content = items.iter().filter(|item| item.get("type").and_then(Value::as_str) == Some("content")).find_map(|item| {
        let block = item.get("content")?;
        if block.get("type").and_then(Value::as_str) != Some("text") {
            return None;
        }
        parse_object(block.get("text")?.as_str()?).and_then(|obj| accept(&obj))
    });
    from_content.or_else(|| find_in(tool.get("rawOutput"), accept, RESULT_DEPTH))
}

fn completed(tool: &Object) -> bool {
    tool.get("status").and_then(Value::as_str) == Some("completed")
}

fn read_answer(obj: &Map<String, Value>) -> Option<AskUserAnswer> {
    let answers = obj.get("answers").and_then(Value::as_array);
    if answers.is_none() && !obj.get("cancelled").is_some_and(Value::is_boolean) {
        return None;
    }
    let picked = answers.map_or(&[][..], Vec::as_slice).iter().filter_map(Value::as_str).map(|a| js_trim(a).to_owned()).filter(|a| !a.is_empty()).collect();
    let typed = obj.get("free_text").and_then(Value::as_str).map(|t| js_trim(t).to_owned()).filter(|t| !t.is_empty());
    Some(AskUserAnswer { answers: picked, free_text: typed, cancelled: obj.get("cancelled") == Some(&Value::Bool(true)) })
}

/// `askUserAnswer`: the answer a settled Troupe `ask_user` call returned.
pub fn ask_user_answer(tool: &Object) -> Option<AskUserAnswer> {
    if !completed(tool) || troupe_tool_name(tool).as_deref() != Some("ask_user") {
        return None;
    }
    find_result(tool, &read_answer)
}

/// `askUserAnswerLine`: the line an answered `ask_user` row keeps under its question: the picked
/// options and typed text, "Dismissed" when the user closed it, or None.
pub fn ask_user_answer_line(answer: Option<&AskUserAnswer>) -> Option<String> {
    let answer = answer?;
    if answer.cancelled {
        return Some("Dismissed".to_owned());
    }
    let parts: Vec<&str> = answer.answers.iter().map(String::as_str).chain(answer.free_text.as_deref()).collect();
    (!parts.is_empty()).then(|| parts.join(", "))
}

/// `subagentStartRunId`: the run id a settled Troupe `subagent_start` call launched.
pub fn subagent_start_run_id(tool: &Object) -> Option<String> {
    if !completed(tool) || troupe_tool_name(tool).as_deref() != Some("subagent_start") {
        return None;
    }
    find_result(tool, &|obj| obj.get("subagentId").and_then(Value::as_str).map(js_trim).filter(|id| !id.is_empty()).map(str::to_owned))
}

/// `subagentDispatchId`: the host's sub-agent card id for an orchestrated run.
pub fn subagent_dispatch_id(run_id: &str) -> String {
    format!("termul-subagent:{run_id}")
}

#[cfg(test)]
#[path = "tool_results_tests.rs"]
mod tests;
