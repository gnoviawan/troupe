use model::acp::types::{ChatMessage, Object};
use serde_json::json;

use crate::chat::timeline::{ParentTurn, Row, RowKind, rows};

const MARK: &str = "troupe-trace:info:followup-1";

fn message(id: &str, role: &str, seq: f64) -> ChatMessage {
    serde_json::from_value(json!({
        "id": id, "role": role, "streaming": false, "timestamp": seq * 1000.0, "seq": seq,
        "blocks": [{ "type": "text", "text": id }],
    }))
    .unwrap()
}

fn tool(id: &str, seq: f64, status: &str) -> Object {
    serde_json::from_value(json!({ "toolCallId": id, "title": "t", "status": status, "seq": seq, "timestamp": seq * 1000.0 })).unwrap()
}

fn keys(rows: &[Row]) -> Vec<&str> {
    rows.iter().map(|r| r.key.as_str()).collect()
}

fn chat() -> [ChatMessage; 3] {
    [message("u", "user", 1.0), message("first", "agent", 2.0), message("later", "agent", 5.0)]
}

#[test]
fn a_follow_up_keeps_the_earlier_reply_visible() {
    let out = rows(&chat(), &[tool(MARK, 3.0, "completed")], &[], false);
    assert_eq!(keys(&out), ["u", "first", "followup:troupe-trace:info:followup-1", "later"]);
    assert_eq!(out[1].kind, RowKind::Reply { index: 1, tail: true, turn: vec![1] });
    assert_eq!(out[3].kind, RowKind::Reply { index: 2, tail: true, turn: vec![2] });
}

#[test]
fn only_the_follow_up_group_runs() {
    let tools = [tool("a", 1.5, "completed"), tool(MARK, 3.0, "completed"), tool("b", 4.0, "in_progress")];
    let out = rows(&chat(), &tools, &[], true);
    let groups: Vec<_> = out.iter().filter_map(|r| if let RowKind::Activity(a) = &r.kind { Some(a) } else { None }).collect();
    assert_eq!(groups.len(), 2);
    assert!(!groups[0].active);
    assert!(groups[1].active);
    assert_eq!(groups[1].parent_turn, ParentTurn::Active);
    assert!(keys(&out).contains(&"first"));

    let out = rows(&chat(), &tools, &[], false);
    let Some(RowKind::Activity(a)) = out.iter().rev().map(|r| &r.kind).find(|k| matches!(k, RowKind::Activity(_))) else { panic!() };
    assert_eq!(a.duration_ms, Some(2000.0));
}

#[test]
fn a_follow_up_after_an_empty_turn_joins_it() {
    let messages = [message("u", "user", 1.0), message("later", "agent", 5.0)];
    let out = rows(&messages, &[tool(MARK, 3.0, "completed")], &[], false);
    assert_eq!(keys(&out), ["u", "later"]);
}

#[test]
fn the_transcript_is_busy_while_opencode_works_outside_a_turn() {
    let mut state = model::acp::State::default();
    let session = json!({ "id": "s", "agentId": "a", "status": "active", "title": null, "activeTurn": false, "openTurnId": null, "agentWorking": true });
    state.sessions.insert("s".into(), serde_json::from_value(session).unwrap());
    state.agents.insert("a".into(), json!({ "capabilities": {} }));
    assert!(!crate::chat::turn_active(&state, "s"));
    state.agents.insert("a".into(), json!({ "capabilities": { "_meta": { "troupe/opencode": { "version": "2.7.0" } } } }));
    assert!(crate::chat::turn_active(&state, "s"));
}
