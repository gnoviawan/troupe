#![allow(clippy::unwrap_used, clippy::expect_used)]
use serde_json::json;

use super::bridge_tests::{answer, bridge, opened, prompt, request, update};

#[test]
fn a_closed_session_answers_its_prompt_first() {
    let mut bridge = opened("other");
    bridge.host_says(request(
        2,
        "session/prompt",
        json!({ "sessionId": "s", "prompt": [] }),
    ));
    bridge.host_says(request(3, "session/close", json!({ "sessionId": "s" })));
    assert_eq!(
        bridge.agent_says(answer(3, json!({}))),
        [
            answer(2, json!({ "stopReason": "cancelled" })),
            answer(3, json!({}))
        ]
    );
}

/// A close can fail and leave its prompt open. The chat that opens again must
/// not wait for it.
#[test]
fn a_session_that_opens_again_ends_the_prompt_it_held() {
    for method in ["session/load", "session/resume"] {
        let mut bridge = opened("other");
        bridge.host_says(prompt(2));
        bridge.host_says(request(3, "session/close", json!({ "sessionId": "s" })));
        let refused = json!({ "jsonrpc": "2.0", "id": 3, "error": { "code": 1, "message": "" } });
        bridge.agent_says(refused);
        let open = json!({ "sessionId": "s", "cwd": "/w" });
        let out = bridge.host_says(request(4, method, open));
        assert_eq!(
            out.to_host,
            [answer(2, json!({ "stopReason": "cancelled" }))],
            "{method}"
        );
        assert_eq!(out.to_agent.len(), 1);

        bridge.host_says(prompt(5));
        bridge.agent_says(answer(5, json!({ "messageId": "m" })));
        let state = |state: &str| json!({ "sessionUpdate": "state_update", "state": state });
        bridge.agent_says(update("s", state("running")));
        assert_eq!(
            bridge.agent_says(update("s", state("idle"))),
            [answer(5, json!({ "stopReason": "end_turn" }))]
        );
    }
}

/// The host opens the chat again after a close that timed out.
#[test]
fn a_late_answer_to_a_close_does_not_end_the_session_that_opened_again() {
    let mut bridge = opened("other");
    bridge.host_says(request(3, "session/close", json!({ "sessionId": "s" })));
    let open = json!({ "sessionId": "s", "cwd": "/w" });
    bridge.host_says(request(4, "session/resume", open));
    bridge.agent_says(answer(4, json!({})));
    bridge.host_says(prompt(5));
    assert_eq!(
        bridge.agent_says(answer(3, json!({}))),
        [answer(3, json!({}))]
    );
    bridge.agent_says(answer(5, json!({ "messageId": "m" })));
    let state = |state: &str| json!({ "sessionUpdate": "state_update", "state": state });
    bridge.agent_says(update("s", state("running")));
    assert_eq!(
        bridge.agent_says(update("s", state("idle"))),
        [answer(5, json!({ "stopReason": "end_turn" }))]
    );
}

#[test]
fn a_resumed_session_without_commands_says_so() {
    let none = json!({ "sessionUpdate": "available_commands_update", "availableCommands": [] });
    for (method, commands) in [
        ("session/resume", vec![update("s", none)]),
        ("session/new", Vec::new()),
    ] {
        let mut bridge = bridge("other");
        let open = json!({ "sessionId": "s", "cwd": "/w" });
        bridge.host_says(request(1, method, open));
        let told = bridge.agent_says(answer(1, json!({ "sessionId": "s" })));
        assert_eq!(told[1..], commands, "{method}");
    }
}

#[test]
fn initial_options_get_their_v2_type() {
    for method in ["session/new", "session/load", "session/resume"] {
        let mut bridge = opened("other");
        let open = json!({ "sessionId": "s", "cwd": "/w", "configOptions": [
            { "configId": "model", "value": "haiku" },
            { "configId": "fast", "type": "boolean", "value": true },
        ] });
        let out = bridge.host_says(request(2, method, open));
        assert_eq!(
            out.to_agent[0]["params"]["configOptions"],
            json!([
                { "configId": "model", "type": "id", "value": "haiku" },
                { "configId": "fast", "type": "boolean", "value": true },
            ]),
            "{method}"
        );
    }
}

#[test]
fn notices_and_compaction_pass_when_the_host_asked_for_them() {
    let mut bridge = opened("other");
    let asked = json!({ "clientCapabilities": { "session": { "notices": {}, "compaction": {} } } });
    bridge.host_says(request(2, "initialize", asked));
    for kind in ["notice", "compaction_update", "compaction_summary_chunk"] {
        let told = update("s", json!({ "sessionUpdate": kind, "x": 1 }));
        assert_eq!(bridge.agent_says(told.clone()), [told], "{kind}");
    }
    let cursor = update("s", json!({ "sessionUpdate": "cursor_update" }));
    assert!(bridge.agent_says(cursor).is_empty());
}
