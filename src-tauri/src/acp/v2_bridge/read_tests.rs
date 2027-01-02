#![allow(clippy::unwrap_used, clippy::expect_used)]
use serde_json::{json, Value};

use super::bridge_tests::{answer, bridge, request, update};

fn chunk() -> Value {
    json!({ "sessionUpdate": "user_message_chunk", "messageId": "m", "content": { "type": "text", "text": "hi" } })
}

fn cursor() -> Value {
    json!({
        "sessionUpdate": "cursor_update", "cursorId": "before:t",
        "capabilities": { "fork": {} },
        "anchor": { "type": "user_message", "messageId": "m", "position": "before" },
    })
}

fn options() -> Value {
    json!([{
        "configId": "mode", "name": "Mode", "category": "mode", "type": "select",
        "currentValue": "agent", "options": [{ "value": "agent", "name": "Agent" }],
    }])
}

#[test]
fn a_read_tells_the_history_with_its_cursors_each_time() {
    let mut bridge = bridge("other");
    for id in [1, 2] {
        let read = request(id, "_session/read", json!({ "sessionId": "s" }));
        assert_eq!(bridge.host_says(read.clone()).to_agent, [read]);
        for told in [chunk(), cursor()] {
            assert_eq!(
                bridge.agent_says(update("s", told.clone())),
                [update("s", told)]
            );
        }
        assert_eq!(
            bridge.agent_says(answer(id, json!({}))),
            [answer(id, json!({}))]
        );
        assert!(bridge.agent_says(update("s", cursor())).is_empty());
    }
}

#[test]
fn a_read_of_a_session_left_open_keeps_its_user_messages() {
    let mut bridge = bridge("other");
    let open = json!({ "sessionId": "s", "cwd": "/w" });
    bridge.host_says(request(1, "session/resume", open));
    bridge.agent_says(answer(1, json!({})));
    bridge.host_says(request(2, "_session/read", json!({ "sessionId": "s" })));
    assert_eq!(
        bridge.agent_says(update("s", chunk())),
        [update("s", chunk())]
    );
}

#[test]
fn options_and_forks_speak_v1_to_the_host() {
    let mut bridge = bridge("other");
    bridge.host_says(request(
        1,
        "session/options",
        json!({ "sessionId": "s", "cwd": "/w" }),
    ));
    let told = bridge.agent_says(answer(1, json!({ "configOptions": options() })));
    assert_eq!(told.len(), 1);
    assert_eq!(told[0]["result"]["configOptions"][0]["id"], "mode");
    assert_eq!(told[0]["result"]["modes"]["currentModeId"], "agent");

    let server = json!({ "name": "a", "command": "/bin/a", "args": [], "env": [] });
    let fork = json!({ "sessionId": "s", "cwd": "/w", "mcpServers": [server] });
    let out = bridge.host_says(request(2, "session/fork", fork));
    assert_eq!(out.to_agent[0]["params"]["mcpServers"][0]["type"], "stdio");
    let made = json!({ "sessionId": "f", "configOptions": options() });
    let told = bridge.agent_says(answer(2, made));
    assert_eq!(told[0]["result"]["configOptions"][0]["id"], "mode");
}
