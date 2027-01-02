//! Fixtures follow pi-acp 0.0.36 (`src/acp/session.ts`) with the marker of
//! the host's Pi wire adapter.

use super::super::tools::map_tool_event;
use super::super::{has_spoofed_meta, strip_spoofed_meta, AgentFamily, SUBAGENT_META_KEY};
use super::*;

const ROOT: &str = "chat-1";

fn update(kind: &str, fields: Value) -> Map<String, Value> {
    let mut update = fields.as_object().expect("an object").clone();
    update.insert("sessionUpdate".to_string(), json!(kind));
    update.insert("toolCallId".to_string(), json!("call_1"));
    update
}

fn map(records: &mut SubagentRecords, kind: &str, fields: Value) -> MappedToolEvent {
    map_tool_event(records, ROOT, kind, &update(kind, fields), 100)
}

fn record(mapped: &MappedToolEvent) -> Value {
    let (key, value) = mapped.stamp.as_ref().expect("the event carries a record");
    assert_eq!(*key, SUBAGENT_META_KEY);
    value.clone()
}

fn marked(agent: &str, task: &str) -> Value {
    json!({ MARKER: { "agent": agent, "task": task } })
}

fn text(text: &str) -> Value {
    json!([{ "type": "content", "content": { "type": "text", "text": text } }])
}

fn start(records: &mut SubagentRecords, agent: &str, task: &str) -> Value {
    record(&map(
        records,
        "tool_call",
        json!({
            "title": "subagent", "kind": "think", "status": "in_progress",
            "rawInput": { "agent": agent, "task": task },
            "_meta": marked(agent, task),
        }),
    ))
}

#[test]
fn a_marked_call_is_a_subagent_until_its_report_arrives() {
    let mut records = SubagentRecords::default();
    assert_eq!(
        start(&mut records, "scout", "Find the login flow"),
        json!({
            "id": "call_1",
            "rootSessionId": ROOT,
            "dispatchToolCallId": "call_1",
            "source": "tool-heuristic",
            "title": "Find the login flow",
            "role": "scout",
            "prompt": "Find the login flow",
            "background": false,
            "activity": "running",
            "startedAt": 100,
            "caps": { "stop": null, "transcript": "final", "liveProgress": false, "usage": false },
        })
    );
    let progress = map(
        &mut records,
        "tool_call_update",
        json!({ "status": "in_progress", "content": text("(running...)") }),
    );
    assert!(progress.is_empty());
    let done = record(&map(
        &mut records,
        "tool_call_update",
        json!({ "status": "completed", "content": text("Found it."),
            "rawOutput": { "content": [{ "type": "text", "text": "Found it." }] } }),
    ));
    assert_eq!(done["end"], json!({ "reason": "completed" }));
    assert_eq!(done["title"], "Find the login flow");
    assert_eq!(done["role"], "scout");
}

#[test]
fn a_marker_that_first_comes_on_an_update_is_claimed() {
    for kind in [Some("think"), None] {
        let mut records = SubagentRecords::default();
        let pending = map(
            &mut records,
            "tool_call",
            json!({ "title": "subagent", "kind": "other", "status": "pending" }),
        );
        assert!(pending.is_empty());
        let mut fields = json!({ "status": "in_progress",
            "rawInput": { "tasks": [{ "agent": "scout", "task": "Look" }] },
            "_meta": marked("scout", "Look") });
        if let Some(kind) = kind {
            fields["kind"] = json!(kind);
        }
        let claimed = record(&map(&mut records, "tool_call_update", fields));
        assert_eq!(claimed["title"], "Look");
        assert_eq!(claimed["activity"], "running");
        let failed = record(&map(
            &mut records,
            "tool_call_update",
            json!({ "status": "failed", "content": text("Unknown agent") }),
        ));
        assert_eq!(failed["end"], json!({ "reason": "failed" }));
    }
}

#[test]
fn the_title_comes_from_the_task_then_the_agent() {
    let title = |agent: &str, task: &str| {
        let record = start(&mut SubagentRecords::default(), agent, task);
        (record["title"].clone(), record.get("role").cloned())
    };
    assert_eq!(
        title("", "  Review\n\nthe store "),
        (json!("Review the store"), None)
    );
    assert_eq!(title("scout", ""), (json!("scout"), Some(json!("scout"))));
    assert_eq!(title("", " "), (json!("subagent"), None));
}

#[test]
fn a_long_task_is_bounded() {
    let record = start(&mut SubagentRecords::default(), "", &"é".repeat(20_000));
    assert_eq!(
        record["title"].as_str().unwrap().chars().count(),
        MAX_TEXT_CHARS
    );
    assert!(record.to_string().len() < 16 * 1024);
}

#[test]
fn the_marker_outranks_what_the_input_looks_like() {
    let mut records = SubagentRecords::default();
    let input = json!({ "description": "Other", "prompt": "Other prompt",
        "subagent_type": "other", "run_in_background": true });
    let claimed = record(&map(
        &mut records,
        "tool_call",
        json!({ "title": "Agent", "kind": "think", "rawInput": input,
            "_meta": marked("scout", "Look") }),
    ));
    assert_eq!(claimed["title"], "Look");
    assert_eq!(claimed["role"], "scout");
    assert_eq!(claimed["prompt"], "Look");
    assert!(claimed.get("description").is_none());
    assert_eq!(claimed["background"], false);

    // A later event without the marker stays with this mapper.
    let done = record(&map(
        &mut records,
        "tool_call_update",
        json!({ "status": "completed", "rawInput": input, "content": text("Done") }),
    ));
    assert_eq!(done["title"], "Look");
    assert_eq!(done["end"], json!({ "reason": "completed" }));
}

#[test]
fn a_later_marker_completes_an_earlier_one() {
    let mut records = SubagentRecords::default();
    start(&mut records, "scout", "Lo");
    let fuller = record(&map(
        &mut records,
        "tool_call_update",
        json!({ "_meta": marked("", "Look around") }),
    ));
    assert_eq!(fuller["title"], "Look around");
    assert_eq!(fuller["role"], "scout");
}

#[test]
fn a_report_after_the_end_carries_the_record_again() {
    let mut records = SubagentRecords::default();
    let ended = record(&map(
        &mut records,
        "tool_call",
        json!({ "title": "subagent", "kind": "think", "status": "completed",
            "rawInput": { "task": "Look" }, "rawOutput": { "role": "toolResult" },
            "_meta": marked("", "Look") }),
    ));
    assert_eq!(ended["end"], json!({ "reason": "completed" }));
    let again = map(
        &mut records,
        "tool_call_update",
        json!({ "status": "completed", "content": text("Report") }),
    );
    assert_eq!(record(&again), ended);
    for content in [Value::Null, json!([]), text("  ")] {
        let empty = map(
            &mut records,
            "tool_call_update",
            json!({ "status": "completed", "content": content }),
        );
        assert!(empty.is_empty());
    }
}

#[test]
fn a_call_without_a_usable_marker_is_not_claimed() {
    let mut records = SubagentRecords::default();
    for meta in [json!({}), json!({ MARKER: true }), json!({ MARKER: null })] {
        let mapped = map(
            &mut records,
            "tool_call",
            json!({ "title": "subagent", "kind": "think",
                "rawInput": { "agent": "scout", "task": "Look" }, "_meta": meta }),
        );
        assert!(mapped.is_empty());
    }
    assert_eq!(records.len(), 0);
}

#[test]
fn the_marker_survives_the_removal_of_spoofed_host_keys() {
    let mut fields = update("tool_call", json!({ "_meta": marked("scout", "Look") }));
    assert!(!has_spoofed_meta(&fields));
    fields["_meta"][SUBAGENT_META_KEY] = json!({ "id": "forged" });
    let mut forged = Value::Object(fields);
    assert!(strip_spoofed_meta(&mut forged));
    let fields = forged.as_object().unwrap();
    let event = ToolEvent::parse("tool_call", fields, AgentFamily::Other).unwrap();
    assert_eq!(event.pi.unwrap()["agent"], "scout");
}
