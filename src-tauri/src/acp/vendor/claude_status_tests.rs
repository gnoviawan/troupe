use serde_json::{json, Value};

use super::*;

fn compaction(state: &str) -> Value {
    json!({ "sessionUpdate": "compaction_update", "compactionId": "c1", "status": state })
}

fn boundary() -> Value {
    json!({ "type": "system", "subtype": "compact_boundary",
        "compact_metadata": { "trigger": "manual", "pre_tokens": 1_200_000, "post_tokens": 900 } })
}

fn carried(update: &Value) -> &Value {
    &update["_meta"][session_trace::SIGNAL]["trace"]
}

fn run(status: &mut Status, update: Value) -> Vec<Value> {
    let mut out = Vec::new();
    status.compaction(&update, &mut out);
    out
}

fn raw(status: &mut Status, message: Value) -> Vec<Value> {
    let mut out = Vec::new();
    status.raw(&message, &mut out);
    out
}

#[test]
fn facts_before_or_after_the_end_reach_the_trace() {
    let title = "Context compacted · 1.2M → 900 tokens";
    let mut status = Status::default();
    assert!(raw(&mut status, boundary()).is_empty());
    let out = run(&mut status, compaction("completed"));
    assert_eq!(out[0]["_meta"]["opencode/compaction"]["reason"], "manual");
    assert_eq!(carried(&out[1])["title"], title);

    let mut status = Status::default();
    run(&mut status, compaction("in_progress"));
    status.summary_chunk(
        &json!({ "compactionId": "c1", "content": { "type": "text", "text": "Kept" } }),
    );
    let out = run(&mut status, compaction("completed"));
    assert_eq!(carried(&out[1])["title"], "Context compacted");
    assert_eq!(carried(&out[1])["content"][0]["content"]["text"], "Kept");
    let out = raw(&mut status, boundary());
    assert_eq!(carried(&out[0])["sessionUpdate"], "tool_call_update");
    assert_eq!(carried(&out[0])["title"], title);
    assert!(
        run(&mut status, compaction("completed")).is_empty(),
        "a repeat says nothing"
    );
}

#[test]
fn a_failed_or_cancelled_compaction_ends_the_status() {
    let mut status = Status::default();
    run(&mut status, compaction("in_progress"));
    let mut failed = compaction("failed");
    failed["error"] = json!("too long");
    let out = run(&mut status, failed);
    assert_eq!(
        out[0]["_meta"]["opencode/compaction"]["error"]["message"],
        "too long"
    );
    assert_eq!(carried(&out[1])["status"], "failed");

    let mut status = Status::default();
    run(&mut status, compaction("in_progress"));
    let out = run(&mut status, compaction("cancelled"));
    assert_eq!(out.len(), 1);
    assert_eq!(
        out[0]["_meta"]["opencode/compaction"]["status"],
        "completed"
    );
}

#[test]
fn a_replayed_compaction_is_only_a_trace() {
    let mut status = Status {
        replaying: true,
        ..Status::default()
    };
    let out = run(&mut status, compaction("completed"));
    assert_eq!(out.len(), 1);
    assert!(carried(&out[0]).is_object());
    assert!(run(&mut status, json!({ "status": "completed" })).is_empty());
}

#[test]
fn retries_and_results() {
    let mut status = Status::default();
    let retry = |attempt: u64, code: Value| {
        json!({ "type": "system", "subtype": "api_retry",
        "attempt": attempt, "max_retries": 10, "retry_delay_ms": 2000, "error_status": code, "error": "unknown" })
    };
    assert!(raw(&mut status, retry(1, json!(401))).is_empty());
    let out = raw(&mut status, retry(3, Value::Null));
    let body = &out[0]["_meta"]["opencode/retry"];
    assert_eq!(
        body["error"]["message"],
        "Connection error, up to 10 attempts"
    );
    assert!(chrono::DateTime::parse_from_rfc3339(body["nextRetryAt"].as_str().unwrap()).is_ok());

    let out = raw(
        &mut status,
        json!({ "type": "result", "num_turns": 0, "is_error": false }),
    );
    assert_eq!(out, [super::status("opencode/retry", Value::Null)]);
    assert!(raw(
        &mut status,
        json!({ "type": "result", "num_turns": 1, "queued_turn_count": 1 })
    )
    .is_empty());
    assert_eq!(
        raw(&mut status, json!({ "type": "result", "num_turns": 1 })).len(),
        1
    );
}

#[test]
fn notices_are_bounded() {
    let mut status = Status::default();
    let mut out = Vec::new();
    status.notice(&json!({ "severity": "info" }), &mut out);
    for _ in 0..MAX_NOTICES + 5 {
        status.notice(
            &json!({ "severity": "odd", "title": "x".repeat(1000) }),
            &mut out,
        );
    }
    assert_eq!(out.len(), MAX_NOTICES as usize);
    let call = carried(&out[0]);
    assert!(call["toolCallId"]
        .as_str()
        .unwrap()
        .starts_with("troupe-trace:info:"));
    assert!(call["title"].as_str().unwrap().chars().count() <= session_trace::MAX_TITLE_CHARS + 1);
}
