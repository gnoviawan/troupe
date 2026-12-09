//! The wake payload check (`parseSubagentUpdate`): the real wire shape counts, malformed or
//! empty metadata is a plain prompt, and unknown item kinds are skipped.

use serde_json::{Value, json};

use super::subagent_update::{SUBAGENT_UPDATE_META_KEY, SettledState, UpdateKind, is_subagent_update, is_user_turn, parse};
use super::types::ChatMessage;

fn settled() -> Value {
    json!({ "kind": "settled", "runId": "r1", "title": "Task", "agentName": "Codex", "state": "completed" })
}

fn wake(update: Value) -> Vec<Value> {
    vec![json!({ "type": "text", "text": "Subagent finished", "_meta": { SUBAGENT_UPDATE_META_KEY: update } })]
}

#[test]
fn a_host_wake_prompt_is_a_subagent_update() {
    assert!(is_subagent_update(&wake(json!({ "version": 1, "items": [settled()] }))));
    let message = json!({ "kind": "message", "runId": "r", "title": "T", "agentName": "A", "text": "hi" });
    let question = json!({ "kind": "question", "runId": "r", "title": "T", "agentName": "A", "questionId": "q", "question": "?", "options": ["a"] });
    assert!(is_subagent_update(&wake(json!({ "version": 1, "items": [message, question] }))));
}

#[test]
fn malformed_or_empty_metadata_is_a_plain_prompt() {
    assert!(!is_subagent_update(&[json!({ "type": "text", "text": "hi" })]));
    assert!(!is_subagent_update(&wake(json!({ "version": 2, "items": [settled()] }))), "unknown version");
    assert!(!is_subagent_update(&wake(json!({ "version": 1, "items": [] }))), "no items");
    let bad_state = json!({ "kind": "settled", "runId": "r", "title": "T", "agentName": "A", "state": "running" });
    assert!(!is_subagent_update(&wake(json!({ "version": 1, "items": [settled(), bad_state] }))), "one bad item spoils it");
    let no_run = json!({ "kind": "message", "title": "T", "agentName": "A", "text": "hi" });
    assert!(!is_subagent_update(&wake(json!({ "version": 1, "items": [no_run] }))));
}

#[test]
fn unknown_item_kinds_are_skipped() {
    let future = json!({ "kind": "progress", "runId": "r", "title": "T", "agentName": "A" });
    assert!(is_subagent_update(&wake(json!({ "version": 1, "items": [future.clone(), settled()] }))));
    assert!(!is_subagent_update(&wake(json!({ "version": 1, "items": [future] }))), "only unknown items");
}

#[test]
fn a_wake_is_not_a_user_turn() {
    let msg = |blocks: Vec<Value>| -> ChatMessage {
        serde_json::from_value(json!({ "id": "m", "role": "user", "streaming": false, "timestamp": 1.0, "blocks": blocks })).unwrap()
    };
    assert!(is_user_turn(&msg(vec![json!({ "type": "text", "text": "hi" })])));
    assert!(!is_user_turn(&msg(wake(json!({ "version": 1, "items": [settled()] })))));
}

/// `parseSubagentUpdate` returns the items it read, in order, skipping unknown kinds.
#[test]
fn the_parsed_batch_keeps_each_items_fields() {
    let question = json!({ "kind": "question", "runId": "r2", "title": "Ask", "agentName": "Claude", "agentId": "a-2", "questionId": "q1", "question": "Merge it?", "options": ["Yes", "No"] });
    let failed = json!({ "kind": "settled", "runId": "r3", "title": "Build", "agentName": "Codex", "state": "failed", "error": "tsc failed", "branch": "fix/x", "diffStat": "+3 -1" });
    let future = json!({ "kind": "progress", "runId": "r4", "title": "T", "agentName": "A" });
    let message = json!({ "kind": "message", "runId": "r5", "title": "Note", "agentName": "Gemini", "text": "Halfway" });
    let update = parse(&wake(json!({ "version": 1, "items": [settled(), question, failed, future, message] }))).expect("a batch");
    assert_eq!(update.items.len(), 4, "the unknown kind is skipped");
    assert_eq!(update.items[0].kind, UpdateKind::Settled { state: SettledState::Completed, excerpt: None, error: None, branch: None, diff_stat: None });
    assert_eq!(update.items[1].agent_id.as_deref(), Some("a-2"));
    assert_eq!(update.items[1].kind, UpdateKind::Question { question_id: "q1".into(), question: "Merge it?".into(), options: vec!["Yes".into(), "No".into()] });
    assert!(matches!(&update.items[2].kind, UpdateKind::Settled { state: SettledState::Failed, error: Some(e), branch: Some(b), diff_stat: Some(d), .. } if e == "tsc failed" && b == "fix/x" && d == "+3 -1"));
    assert_eq!(update.items[3].kind, UpdateKind::Message { text: "Halfway".into() });
    assert_eq!(update.items[3].title, "Note");
}
