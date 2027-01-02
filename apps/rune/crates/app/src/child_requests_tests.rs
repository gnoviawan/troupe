//! Requests of a background subagent stay on screen after the chat's turn ends.

use client::ws::{Command, Output};
use rune::Runtime;
use serde_json::{Value, json};
use troupe_protocol::ws::{SessionSubscribeReply, WsEvent, WsEventType, WsRequestType};

use crate::State;
use crate::chat_follows_tests::{done, hear, prompt};
use crate::chat_strips_tests::{chat, set};
use crate::tests::{present, tap};

fn permission(id: &str) -> Value {
    json!({
        "agentId": "agent-1", "sessionId": "chat-1", "requestId": id, "subagentId": "kid",
        "toolCall": { "toolCallId": "call-1", "title": "Run the router test suite" },
        "options": [{ "optionId": "allow-once", "name": "Allow", "kind": "allow_once" }],
    })
}

fn elicitation(id: &str) -> Value {
    json!({
        "agentId": "agent-1", "sessionId": "chat-1", "requestId": id, "subagentId": "kid",
        "mode": "form", "message": "Settings",
        "fields": [
            { "name": "branch", "kind": "string", "required": false, "title": "Branch", "options": [] },
            { "name": "runs", "kind": "integer", "required": false, "title": "Runs", "options": [] },
        ],
    })
}

fn event(seq: u64, kind: &str, payload: Value) -> Output {
    let kind: WsEventType = serde_json::from_value(json!(kind)).expect("a known event");
    Output::Event(WsEvent { sid: Some("chat-1".into()), seq, kind, payload })
}

fn tell(rt: &mut Runtime<State>, output: Output) {
    set(rt, |s| hear(s, output));
}

fn sent(s: &State, kind: WsRequestType) -> Vec<Value> {
    s.session
        .sync
        .sent
        .iter()
        .filter_map(|c| match c {
            Command::Call { kind: k, payload, .. } if *k == kind => Some(payload.clone()),
            _ => None,
        })
        .collect()
}

#[test]
fn a_child_approval_shows_and_answers_after_the_turn() {
    let mut rt = chat();
    tell(&mut rt, prompt(1, "t-1", "start a helper"));
    tell(&mut rt, event(2, "permission_request", permission("perm-1")));
    tell(&mut rt, done(3, "t-1"));
    assert!(!rt.state.session.chat.acp.sessions["chat-1"].active_turn);
    assert!(present(&rt, "permission-perm-1"), "the approval outlives the turn");
    tap(&mut rt, "permission-option-allow-once");
    assert_eq!(
        sent(&rt.state, WsRequestType::RespondPermission),
        [json!({ "agentId": "agent-1", "requestId": "perm-1", "optionId": "allow-once" })]
    );

    tell(&mut rt, event(4, "permission_request", permission("perm-2")));
    assert!(present(&rt, "permission-perm-2"), "one that comes after the turn shows too");
    let gone = json!({ "agentId": "agent-1", "sessionId": "chat-1", "requestId": "perm-2" });
    tell(&mut rt, event(5, "permission_resolved", gone));
    assert!(!present(&rt, "permission-perm-2"));
}

#[test]
fn a_child_elicitation_shows_and_answers_after_the_turn() {
    let mut rt = chat();
    tell(&mut rt, prompt(1, "t-1", "start a helper"));
    tell(&mut rt, event(2, "elicitation_request", elicitation("el-1")));
    tell(&mut rt, done(3, "t-1"));
    assert!(present(&rt, "elicitation-el-1"), "the form outlives the turn");
    tap(&mut rt, "elicitation-accept-el-1");
    let answers = sent(&rt.state, WsRequestType::RespondElicitation);
    assert_eq!(answers.len(), 1);
    assert_eq!(answers[0]["requestId"], "el-1");
    assert_eq!(answers[0]["action"], "accept");

    tell(&mut rt, event(4, "elicitation_request", elicitation("el-2")));
    assert!(present(&rt, "elicitation-el-2"));
    let gone = json!({ "agentId": "agent-1", "sessionId": "chat-1", "requestId": "el-2" });
    tell(&mut rt, event(5, "elicitation_cancelled", gone));
    assert!(!present(&rt, "elicitation-el-2"));
}

#[test]
fn a_replay_restores_only_the_child_requests_the_host_holds() {
    let mut rt = chat();
    tell(
        &mut rt,
        Output::Subscribed(SessionSubscribeReply {
            session_id: "chat-1".into(),
            replayed: 4,
            log_epoch: "e1".into(),
            head_seq: 4,
            pending_permissions: Some(vec![permission("perm-1")]),
            pending_questions: Some(vec![]),
            pending_elicitations: Some(vec![]),
            pending_mcp_installs: None,
            pending_consents: None,
            comu_state: None,
        }),
    );
    tell(&mut rt, prompt(1, "t-1", "start a helper"));
    tell(&mut rt, event(2, "elicitation_request", elicitation("el-old")));
    tell(&mut rt, event(3, "permission_request", permission("perm-1")));
    tell(&mut rt, done(4, "t-1"));
    assert!(!present(&rt, "elicitation-el-old"), "answered while away");
    assert!(present(&rt, "permission-perm-1"), "still held by the host");
    tell(&mut rt, event(5, "elicitation_request", elicitation("el-new")));
    assert!(present(&rt, "elicitation-el-new"));
}
