use serde_json::{json, Value};

use crate::acp::session_payload::{fold_tool_call_summaries, MaterializedToolCallSummary};
use crate::acp::session_persistence::{normalize_durable_payload, PersistedEventRecord};

fn fold(events: Vec<(&str, Value)>) -> MaterializedToolCallSummary {
    let records: Vec<PersistedEventRecord> = events
        .into_iter()
        .enumerate()
        .map(|(n, (type_, tool))| {
            let key = if type_ == "tool_call" {
                "toolCall"
            } else {
                "update"
            };
            PersistedEventRecord {
                schema_version: 1,
                session_id: "s".into(),
                seq: n as u64 + 1,
                type_: type_.into(),
                recorded_at: 1,
                payload: normalize_durable_payload(type_, &json!({ key: tool })),
            }
        })
        .collect();
    fold_tool_call_summaries(&records).remove(0)
}

fn paths(call: &MaterializedToolCallSummary) -> Vec<&str> {
    call.locations.iter().map(|l| l.path.as_str()).collect()
}

#[test]
fn a_path_that_comes_after_the_kind_is_kept() {
    let call = fold(vec![
        (
            "tool_call",
            json!({ "toolCallId": "c", "kind": "read", "title": "Read File", "locations": [] }),
        ),
        (
            "tool_call_update",
            json!({ "toolCallId": "c", "title": "Read a.ts",
            "rawInput": { "file_path": "/w/a.ts" }, "locations": [{ "path": "/w/a.ts", "line": 1 }] }),
        ),
        (
            "tool_call_update",
            json!({ "toolCallId": "c", "status": "completed" }),
        ),
    ]);
    assert_eq!(paths(&call), ["/w/a.ts"]);
    assert_eq!(call.title.as_deref(), Some("Read a.ts"));
}

#[test]
fn a_later_path_without_a_kind_leaves_a_file_change_alone() {
    let call = fold(vec![
        (
            "tool_call",
            json!({ "toolCallId": "c", "kind": "move",
            "locations": [{ "path": "/w/a.ts" }, { "path": "/w/b.ts" }] }),
        ),
        (
            "tool_call_update",
            json!({ "toolCallId": "c", "locations": [{ "path": "/w/a.ts" }] }),
        ),
    ]);
    assert_eq!(paths(&call), ["/w/a.ts", "/w/b.ts"]);

    let diff = |path: &str| json!({ "type": "diff", "path": path, "oldText": "a", "newText": "b" });
    let call = fold(vec![
        ("tool_call", json!({ "toolCallId": "c", "kind": "other" })),
        (
            "tool_call_update",
            json!({ "toolCallId": "c", "content": [diff("/w/a.ts"), diff("/w/b.ts")] }),
        ),
        (
            "tool_call_update",
            json!({ "toolCallId": "c", "locations": [{ "path": "/w/c.ts" }] }),
        ),
    ]);
    assert_eq!(paths(&call), ["/w/a.ts", "/w/b.ts"]);
}

#[test]
fn a_diff_after_a_bare_path_still_claims_its_files() {
    let diff = |path: &str| json!({ "type": "diff", "path": path, "oldText": "a", "newText": "b" });
    let call = fold(vec![
        ("tool_call", json!({ "toolCallId": "c", "kind": "edit" })),
        (
            "tool_call_update",
            json!({ "toolCallId": "c", "rawInput": { "file_path": "/w/a.ts" } }),
        ),
        (
            "tool_call_update",
            json!({ "toolCallId": "c", "content": [diff("/w/a.ts"), diff("/w/b.ts")] }),
        ),
    ]);
    assert_eq!(paths(&call), ["/w/a.ts", "/w/b.ts"]);
}

#[test]
fn a_session_trace_keeps_its_masked_text() {
    let call = fold(vec![
        (
            "tool_call",
            json!({ "toolCallId": "troupe-trace:compaction:1", "kind": "other",
            "status": "completed", "title": "Context compacted",
            "content": [{ "type": "content", "content": { "type": "text",
                "text": "First line\nrun --token abcdef123 now" } }] }),
        ),
        (
            "tool_call_update",
            json!({ "toolCallId": "troupe-trace:compaction:1",
            "title": "Context compacted · 180k → 12k tokens" }),
        ),
    ]);
    assert_eq!(
        call.title.as_deref(),
        Some("Context compacted · 180k → 12k tokens")
    );
    let content = call.content.expect("content");
    let text = content[0]["content"]["text"].as_str().unwrap();
    assert!(text.starts_with("First line\n"), "{text}");
    assert!(!text.contains("abcdef123"), "{text}");
}
