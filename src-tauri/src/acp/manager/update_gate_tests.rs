use serde_json::{json, Value};

use super::*;

fn sent(update: Value) -> Option<Value> {
    let update: SessionUpdate = serde_json::from_value(update).expect("the schema reads it");
    for_clients(update).map(|update| serde_json::to_value(update).unwrap())
}

#[test]
fn an_update_the_clients_have_no_view_for_stays_on_the_host() {
    for update in [
        json!({ "sessionUpdate": "plan_removed", "planId": "p1" }),
        json!({ "sessionUpdate": "subagent_update", "sessionId": "child" }),
        json!({
            "sessionUpdate": "session_message_chunk", "messageId": "m1",
            "content": { "type": "text", "text": "hi" },
        }),
    ] {
        assert_eq!(sent(update.clone()), None, "{update}");
    }
}

#[test]
fn a_tool_call_reaches_the_clients_without_its_name_and_session_links() {
    let text = json!({ "type": "content", "content": { "type": "text", "text": "done" } });
    let content = json!([{ "type": "session", "sessionId": "child" }, text]);
    for kind in ["tool_call", "tool_call_update"] {
        assert_eq!(
            sent(json!({
                "sessionUpdate": kind, "toolCallId": "t1", "title": "Wait",
                "name": "wait_agent", "content": content,
            })),
            Some(json!({
                "sessionUpdate": kind, "toolCallId": "t1", "title": "Wait", "content": [text],
            })),
        );
    }
}

#[test]
fn a_message_chunk_passes_unchanged() {
    let chunk = json!({
        "sessionUpdate": "agent_message_chunk", "content": { "type": "text", "text": "hi" },
    });
    assert_eq!(sent(chunk.clone()), Some(chunk));
}
