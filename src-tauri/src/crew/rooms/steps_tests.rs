#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Steps from the records a chat keeps of one turn.

use serde_json::json;

use super::*;
use crate::acp::session_persistence::SESSION_SCHEMA_VERSION;

fn record(type_: &str, at: u64, payload: Value) -> PersistedEventRecord {
    PersistedEventRecord {
        schema_version: SESSION_SCHEMA_VERSION,
        session_id: "chat".to_string(),
        seq: at,
        type_: type_.to_string(),
        recorded_at: at,
        payload,
    }
}

fn call(at: u64, tool: Value) -> PersistedEventRecord {
    record("tool_call", at, json!({ "toolCall": tool }))
}

fn update(at: u64, tool: Value) -> PersistedEventRecord {
    record("tool_call_update", at, json!({ "update": tool }))
}

fn shown(records: &[PersistedEventRecord]) -> Value {
    serde_json::to_value(steps(records)).unwrap()
}

#[test]
fn a_step_is_named_after_what_it_did_and_ends_once() {
    let records = [
        call(
            1,
            json!({ "toolCallId": "a", "kind": "edit", "locations": [{ "path": "posts/launch.md" }] }),
        ),
        call(
            2,
            json!({ "toolCallId": "b", "kind": "execute", "status": "in_progress" }),
        ),
        record(
            "message_chunk",
            3,
            json!({ "content": { "type": "text", "text": "Hi" } }),
        ),
        update(4, json!({ "toolCallId": "a", "status": "completed" })),
        update(5, json!({ "toolCallId": "a", "status": "completed" })),
        call(6, json!({ "toolCallId": "c", "status": "failed" })),
    ];
    assert_eq!(
        shown(&records),
        json!([
            { "id": "a", "title": "edit posts/launch.md", "kind": "edit", "status": "completed",
              "startedAt": 1, "finishedAt": 4 },
            { "id": "b", "title": "execute", "kind": "execute", "status": "in_progress",
              "startedAt": 2 },
            { "id": "c", "title": "other", "status": "failed", "startedAt": 6, "finishedAt": 6 },
        ])
    );
}

#[test]
fn a_saved_title_is_shown_without_secrets_and_arguments() {
    let token = format!("ghp_{}", "a1".repeat(12));
    let records = [
        call(
            1,
            json!({ "toolCallId": "a", "kind": "execute", "title": "git push origin main" }),
        ),
        call(
            2,
            json!({ "toolCallId": "b", "kind": "fetch", "title": format!("Use {token} now") }),
        ),
    ];
    let steps = steps(&records);
    assert_eq!(steps[0].title, "git push …");
    assert_eq!(steps[1].title, "Use [redacted] now");
}

#[test]
fn a_subagent_is_one_step_and_the_plan_and_earlier_turns_are_none() {
    let records = [
        update(1, json!({ "toolCallId": "earlier", "status": "completed" })),
        call(
            2,
            json!({ "toolCallId": "plan", "kind": "other", "planTool": true }),
        ),
        call(
            3,
            json!({ "toolCallId": "helper", "kind": "think", "_meta": { SUBAGENT_META_KEY: {} } }),
        ),
        call(
            4,
            json!({ "toolCallId": "inner", "kind": "read",
            "_meta": { "claudeCode": { "parentToolUseId": "helper" } } }),
        ),
    ];
    let steps = steps(&records);
    assert_eq!(steps.len(), 1);
    assert_eq!(steps[0].id, "helper");
    assert_eq!(steps[0].title, "subagent");
}

#[test]
fn a_long_turn_keeps_its_newest_hundred_steps() {
    let records: Vec<_> = (1..=130)
        .map(|at| {
            call(
                at,
                json!({ "toolCallId": format!("call-{at}"), "kind": "read" }),
            )
        })
        .collect();
    let steps = steps(&records);
    assert_eq!(steps.len(), 100);
    assert_eq!(steps[0].id, "call-31");
    assert_eq!(steps[99].id, "call-130");
}
