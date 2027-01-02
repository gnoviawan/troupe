//! What a native subagent's record keeps: the outcome of its work and the
//! prompt its parent gave it.

use serde_json::{json, Value};

use super::native_subagents::{route_session_update, SessionRoute};
use super::*;

fn route(state: &Mutex<DriverState>, view: &str, update: Value) -> Vec<Value> {
    match route_session_update(state, &json!({ "sessionId": view, "update": update }), 7) {
        SessionRoute::Claimed(updates) => updates,
        SessionRoute::PassThrough => panic!("expected the update to be claimed"),
    }
}

fn set(state: &Mutex<DriverState>, next: Value) -> Vec<Value> {
    route(
        state,
        "root",
        json!({ "sessionUpdate": "subagent_update", "sessionId": "kid", "state": next }),
    )
}

fn announced() -> Mutex<DriverState> {
    let state = Mutex::new(DriverState::new());
    state.lock().session_ext().caps.codex = true;
    set(&state, json!({ "state": "running" }));
    state
}

fn record(state: &Mutex<DriverState>, child: &str) -> Value {
    let dispatch = format!("termul-subagent:{child}");
    let mut state = state.lock();
    state
        .subagent_records()
        .record("root", &dispatch)
        .expect("a record")
        .meta_value()
}

fn message(sender: Option<&str>, recipient: &str, text: Option<&str>) -> Value {
    let mut body = json!({ "sessionUpdate": "session_message", "messageId": "m1",
        "recipientSessionId": recipient });
    if let Some(sender) = sender {
        body["senderSessionId"] = json!(sender);
    }
    if let Some(text) = text {
        body["content"] = json!([{ "type": "text", "text": text }]);
    }
    body
}

#[test]
fn a_known_outcome_survives_unknown_and_an_idle_without_a_reason() {
    let state = announced();
    set(
        &state,
        json!({ "state": "idle", "stopReason": "error", "error": { "message": "boom" } }),
    );
    let known = record(&state, "kid");
    assert_eq!(known["end"], json!({ "reason": "failed", "error": "boom" }));
    for next in [
        json!({ "state": "unknown" }),
        json!({ "state": "idle" }),
        Value::Null,
    ] {
        assert!(set(&state, next.clone()).is_empty(), "{next}");
        assert_eq!(record(&state, "kid"), known, "{next}");
    }
    // Usage that comes with such a report still counts.
    let usage = json!({ "state": "idle", "usage": { "totalTokens": 9 } });
    assert_eq!(set(&state, usage).len(), 1);
    assert_eq!(record(&state, "kid")["end"], known["end"]);

    set(&state, json!({ "state": "running" }));
    let reopened = record(&state, "kid");
    assert_eq!(reopened["activity"], "running");
    assert!(reopened.get("end").is_none());
    set(&state, json!({ "state": "idle" }));
    assert_eq!(record(&state, "kid")["end"]["reason"], "unexplained");
    // An outcome that was not known takes the one that is.
    set(&state, json!({ "state": "idle", "stopReason": "end_turn" }));
    assert_eq!(record(&state, "kid")["end"]["reason"], "completed");
}

#[test]
fn the_first_message_from_parent_to_child_is_its_prompt() {
    // The sender's view, the recipient's, and Codex's view without a sender.
    for (view, sender) in [("root", Some("root")), ("kid", Some("root")), ("kid", None)] {
        let state = announced();
        let routed = route(&state, view, message(sender, "kid", Some("Map the repo")));
        assert_eq!(routed.len(), 1, "{view} {sender:?}");
        let update = &routed[0]["update"];
        assert_eq!(routed[0]["sessionId"], "root");
        assert_eq!(update["toolCallId"], "termul-subagent:kid");
        assert_eq!(update["_meta"]["termul/subagent"]["prompt"], "Map the repo");
        assert!(update.get("content").is_none() && update.get("status").is_none());

        let later = message(Some("root"), "kid", Some("And the docs"));
        assert!(route(&state, "root", later).is_empty());
        assert_eq!(record(&state, "kid")["prompt"], "Map the repo");
    }
}

#[test]
fn only_the_childs_own_parent_gives_it_a_prompt() {
    let state = announced();
    route(
        &state,
        "kid",
        json!({ "sessionUpdate": "subagent_update", "sessionId": "inner", "state": { "state": "running" } }),
    );
    assert!(route(&state, "root", message(Some("root"), "inner", Some("no"))).is_empty());
    assert!(route(
        &state,
        "inner",
        message(Some("stranger"), "inner", Some("no"))
    )
    .is_empty());
    // A reply on the chat without a sender is nobody's prompt.
    assert!(route(&state, "root", message(None, "root", Some("no"))).is_empty());
    assert_eq!(
        route(&state, "kid", message(Some("kid"), "inner", Some("Dig"))).len(),
        1
    );
    assert_eq!(record(&state, "inner")["prompt"], "Dig");
    assert!(record(&state, "kid").get("prompt").is_none());
}

#[test]
fn link_only_patches_and_hidden_bodies_change_nothing() {
    let state = announced();
    let patches = [
        json!({ "sessionUpdate": "session_message", "messageId": "m1",
            "senderSessionId": "root", "senderMessageId": "m0" }),
        json!({ "sessionUpdate": "session_message", "messageId": "m0", "recipientMessageId": "m1" }),
        message(Some("root"), "kid", None),
    ];
    for patch in patches {
        assert!(route(&state, "kid", patch).is_empty());
    }
    assert!(record(&state, "kid").get("prompt").is_none());
    let long = "x".repeat(9_000);
    route(&state, "kid", message(Some("root"), "kid", Some(&long)));
    assert_eq!(
        record(&state, "kid")["prompt"].as_str().unwrap().len(),
        8_000
    );
}
