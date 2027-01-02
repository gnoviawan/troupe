//! `_meta.terminal_output` replaces a call's shell output, and images the host marked keep
//! their bytes past the usual bound of a tool call.

use serde_json::{Value, json};

use super::{Env, Event, State, ToolCallEvent, ToolCallUpdateEvent, step};
use crate::Ids;

struct Counter(u64);

impl Ids for Counter {
    fn next_id(&mut self) -> String {
        self.0 += 1;
        format!("id-{}", self.0)
    }
}

fn chat() -> State {
    let mut state = State::default();
    let session = json!({ "id": "s1", "agentId": "a1", "status": "active", "title": null,
        "activeTurn": true, "openTurnId": "turn:t1" });
    state.sessions.insert("s1".into(), serde_json::from_value(session).expect("a session"));
    state
}

fn apply(state: &mut State, event: Event) {
    let mut ids = Counter(0);
    let mut env = Env { now: 1_000.0, ids: &mut ids, server_history: true };
    step(state, event, &mut env);
}

fn call(state: &mut State, tool: Value) {
    let Value::Object(tool_call) = tool else { panic!("an object") };
    apply(state, Event::ToolCall(ToolCallEvent { session_id: "s1".into(), tool_call }, None));
}

fn update(state: &mut State, tool: Value) {
    let Value::Object(update) = tool else { panic!("an object") };
    apply(state, Event::ToolCallUpdate(ToolCallUpdateEvent { session_id: "s1".into(), update }, None));
}

fn output(state: &State) -> Option<&str> {
    state.tool_calls["s1"][0].get("terminalOutput").and_then(Value::as_str)
}

fn shell(state: &mut State, data: &str) {
    call(state, json!({ "toolCallId": "sh", "kind": "execute", "status": "in_progress",
        "_meta": { "terminal_output_delta": { "terminal_id": "sh", "data": data } } }));
}

fn replace(state: &mut State, data: &str) {
    update(state, json!({ "toolCallId": "sh",
        "_meta": { "terminal_output": { "terminal_id": "sh", "data": data } } }));
}

#[test]
fn terminal_output_replaces_what_the_call_showed() {
    let mut state = chat();
    shell(&mut state, "line1\nline2\n");
    replace(&mut state, "line1\nline2\nline3");
    assert_eq!(output(&state), Some("line1\nline2\nline3"));
    update(&mut state, json!({ "toolCallId": "sh", "status": "completed",
        "_meta": { "terminal_exit": { "terminal_id": "sh", "exit_code": 0 } } }));
    assert_eq!(output(&state), Some("line1\nline2\nline3"), "a later update keeps it");
    update(&mut state, json!({ "toolCallId": "sh",
        "_meta": { "terminal_output_delta": { "data": "\nmore" } } }));
    assert_eq!(output(&state), Some("line1\nline2\nline3\nmore"));
    replace(&mut state, "");
    assert_eq!(output(&state), None, "an empty replacement clears it");
}

#[test]
fn a_first_call_may_carry_terminal_output() {
    let mut state = chat();
    call(&mut state, json!({ "toolCallId": "sh", "status": "completed",
        "_meta": { "terminal_output": { "data": "done" } } }));
    assert_eq!(output(&state), Some("done"));
    call(&mut state, json!({ "toolCallId": "sh", "status": "completed",
        "_meta": { "terminal_output": { "data": "" } } }));
    assert_eq!(output(&state), None);
}

#[test]
fn a_long_replacement_keeps_its_end_within_the_bound() {
    let mut state = chat();
    shell(&mut state, "start");
    replace(&mut state, &format!("{}the end", "y".repeat(500_000)));
    let kept = output(&state).expect("output");
    assert!(kept.len() <= 64 * 1024, "{}", kept.len());
    assert!(kept.ends_with("the end"));
    assert!(kept.starts_with("[termul: tool call content truncated]"));
    assert!(state.tool_calls["s1"][0].contains_key("status"));
}

fn image(len: usize, marked: bool) -> Value {
    let mut block = json!({ "type": "image", "mimeType": "image/png", "data": "A".repeat(len) });
    if marked {
        block["_meta"] = json!({ "troupe/keepImage": true });
    }
    json!({ "type": "content", "content": block })
}

fn image_len(state: &State, at: usize) -> Option<usize> {
    state.tool_calls["s1"][at].get("content")?[0]["content"]["data"].as_str().map(str::len)
}

#[test]
fn a_marked_image_outlives_the_tool_call_bound() {
    let mut state = chat();
    call(&mut state, json!({ "toolCallId": "r", "kind": "read", "status": "pending", "content": [] }));
    update(&mut state, json!({ "toolCallId": "r", "status": "completed", "content": [image(600_000, true)] }));
    assert_eq!(image_len(&state, 0), Some(600_000));
    update(&mut state, json!({ "toolCallId": "r", "title": "Read a.png", "_meta": { "other": 1 } }));
    assert_eq!(image_len(&state, 0), Some(600_000), "a later update keeps it");
    let block = &state.tool_calls["s1"][0]["content"][0]["content"];
    assert!(crate::chat_media::block_image_source(block).is_some());
}

#[test]
fn an_unmarked_or_huge_image_is_still_omitted() {
    let mut state = chat();
    call(&mut state, json!({ "toolCallId": "a", "status": "completed", "content": [image(200_000, false)] }));
    call(&mut state, json!({ "toolCallId": "b", "status": "completed", "content": [image(13 * 1024 * 1024, true)] }));
    assert_eq!(image_len(&state, 0), None);
    assert_eq!(image_len(&state, 1), None);
}

#[test]
fn the_oldest_images_go_when_a_chat_holds_too_many() {
    let mut state = chat();
    for n in 0..5 {
        call(&mut state, json!({ "toolCallId": format!("c{n}"), "status": "completed",
            "content": [image(11 * 1024 * 1024, true)] }));
    }
    assert_eq!(image_len(&state, 0), None);
    assert_eq!(image_len(&state, 4), Some(11 * 1024 * 1024));
}

use super::tool_extras::{Trace, TraceKind, is_trace, parse};
use super::types::Object;

fn object(value: Value) -> Object {
    value.as_object().cloned().expect("an object")
}

#[test]
fn a_trace_reads_its_kind_from_its_id() {
    let notice = object(json!({ "toolCallId": "troupe-trace:warning:n1", "title": "MCP failed", "status": "completed",
        "content": [{ "type": "content", "content": { "type": "text", "text": "Run /mcp." } }] }));
    assert!(is_trace(&notice));
    assert_eq!(
        parse(&notice),
        Some(Trace { kind: TraceKind::Warning, title: "MCP failed".into(), detail: "Run /mcp.".into(), failed: false })
    );
    let failed = object(json!({ "toolCallId": "troupe-trace:compaction:c1", "title": "Compaction failed", "status": "failed" }));
    let trace = parse(&failed).expect("a trace");
    assert_eq!((trace.kind, trace.failed, trace.detail.as_str()), (TraceKind::Compaction, true, ""));
}

#[test]
fn other_calls_are_no_traces() {
    assert!(!is_trace(&object(json!({ "toolCallId": "toolu_1" }))));
    assert!(is_trace(&object(json!({ "toolCallId": "switch-splice:b:switch-splice:a:troupe-trace:info:1" }))));
    assert!(!is_trace(&object(json!({ "toolCallId": "troupe-trace:later:1" }))));
    assert!(parse(&object(json!({}))).is_none());
}
