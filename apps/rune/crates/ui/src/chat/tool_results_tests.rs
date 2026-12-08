//! `subagent_start` folding into the host's sub-agent card (#2473): the card arriving before
//! the agent's call, a launch still in progress, and malformed result content.

use model::acp::types::{ChatMessage, Object};
use serde_json::{Value, json};

use super::super::timeline::{Item, RowKind, rows};
use super::subagent_start_run_id;

fn tool(id: &str, seq: f64, status: &str) -> Object {
    serde_json::from_value(json!({ "toolCallId": id, "title": id, "status": status, "seq": seq, "timestamp": seq * 1_000.0 })).unwrap()
}

fn start(id: &str, seq: f64, run: &str, status: &str) -> Object {
    let mut call = tool(id, seq, status);
    call.insert("title".into(), json!("mcp__troupe__subagent_start"));
    if status == "completed" {
        call.insert("rawOutput".into(), json!([{ "type": "text", "text": json!({ "subagentId": run, "state": "running" }).to_string() }]));
    }
    call
}

fn user() -> ChatMessage {
    serde_json::from_value(json!({ "id": "u1", "role": "user", "streaming": false, "timestamp": 500.0, "seq": 0.5, "blocks": [{ "type": "text", "text": "Go" }] })).unwrap()
}

#[test]
fn a_start_whose_host_card_arrived_first_folds_and_a_running_launch_stays() {
    let tools = [
        tool("termul-subagent:run-a", 1.0, "completed"),
        start("start-a", 2.0, "run-a", "completed"),
        tool("termul-subagent:run-b", 3.0, "completed"),
        start("start-b", 4.0, "run-b", "in_progress"),
    ];
    let out = rows(&[user()], &tools, &[], false);
    let RowKind::Activity(a) = &out[1].kind else { panic!("{:?}", out[1]) };
    assert_eq!(a.items, [Item::Tool(0), Item::Tool(2), Item::Tool(3)]);
}

#[test]
fn malformed_content_falls_back_to_the_raw_output() {
    let mut call = start("s", 1.0, "run-a", "completed");
    for content in [json!({ "type": "content" }), json!([Value::Null, { "type": "content", "content": Value::Null }])] {
        call.insert("content".into(), content);
        assert_eq!(subagent_start_run_id(&call).as_deref(), Some("run-a"));
    }
}
