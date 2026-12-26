//! React restores questions and elicitations from a subscribe or snapshot list
//! (`syncPendingPrompts`). A replayed event under the history watermark does not.

use client::ws::Output;
use model::acp::Event;
use serde_json::{Value, json};
use troupe_protocol::ws::{SessionSnapshotEvent, SessionSubscribeReply};

use crate::chat_strips_tests::{chat, set};
use crate::tests::present;

fn question(session: &str, id: &str) -> Value {
    json!({
        "agentId": "agent-1",
        "sessionId": session,
        "questionId": id,
        "question": "Which branch?",
        "options": [{ "value": "main", "label": "main" }],
    })
}

fn elicitation(session: &str, id: &str) -> Value {
    json!({
        "agentId": "agent-1",
        "sessionId": session,
        "requestId": id,
        "mode": "form",
        "message": "Pick a plan",
        "fields": [{ "name": "plan", "kind": "string", "required": true, "options": [] }],
    })
}

fn subscribed(session: &str, questions: Option<Vec<Value>>, elicitations: Option<Vec<Value>>) -> SessionSubscribeReply {
    SessionSubscribeReply {
        session_id: session.into(),
        replayed: 0,
        log_epoch: "e".into(),
        head_seq: 0,
        pending_permissions: None,
        pending_questions: questions,
        pending_elicitations: elicitations,
        pending_mcp_installs: None,
        pending_consents: None,
        comu_state: None,
    }
}

fn snapshot(session: &str, elicitations: Option<Vec<Value>>) -> SessionSnapshotEvent {
    SessionSnapshotEvent {
        session_id: session.into(),
        watermark: 210,
        head_seq: 210,
        log_epoch: "e".into(),
        events: Vec::new(),
        pending_permissions: None,
        pending_questions: None,
        pending_elicitations: elicitations,
        pending_mcp_installs: None,
        pending_consents: None,
        comu_state: None,
    }
}

#[test]
fn a_resubscribe_restores_a_question_the_history_watermark_hides() {
    let mut rt = chat();
    set(&mut rt, |s| {
        s.session.chat.acp.book.history_watermarks.insert("chat-1".into(), 40.0);
        let event = serde_json::from_value::<Event>(json!({ "_onQuestionRequest": [question("chat-1", "q-1"), 30] })).expect("an event");
        s.acp_step(event);
    });
    assert!(rt.state.session.chat.acp.pending_questions.is_empty(), "seq 30 is history: the question is not installed");
    set(&mut rt, |s| {
        s.apply(Output::Subscribed(subscribed("chat-1", Some(vec![question("chat-1", "q-1")]), None)));
    });
    assert!(rt.state.session.chat.acp.pending_questions.contains_key("q-1"));
    assert!(present(&rt, "question-q-1"), "the open chat shows the restored question");
}

#[test]
fn a_snapshot_restores_an_elicitation_the_history_watermark_hides() {
    let mut rt = chat();
    set(&mut rt, |s| {
        s.session.chat.acp.book.history_watermarks.insert("chat-1".into(), 210.0);
        let event = serde_json::from_value::<Event>(json!({ "_onElicitationRequest": [elicitation("chat-1", "el-1"), 209] })).expect("an event");
        s.acp_step(event);
    });
    assert!(rt.state.session.chat.acp.pending_elicitations.is_empty(), "seq 209 is history: the elicitation is not installed");
    set(&mut rt, |s| {
        s.apply(Output::Snapshot(snapshot("chat-1", Some(vec![elicitation("chat-1", "el-1")]))));
    });
    assert!(rt.state.session.chat.acp.pending_elicitations.contains_key("el-1"));
    assert!(present(&rt, "elicitation-el-1"), "the open chat shows the restored elicitation");
}

#[test]
fn an_empty_list_drops_this_chats_prompts_and_keeps_another_chat() {
    let mut rt = chat();
    set(&mut rt, |s| {
        s.install_chat("chat-2", json!({ "agentId": "agent-1", "turnActive": false, "projectId": "p-a", "cwd": "/w/alpha" }));
        s.acp_step(serde_json::from_value::<Event>(json!({ "_onQuestionRequest": [question("chat-1", "q-a"), null] })).expect("q"));
        s.acp_step(serde_json::from_value::<Event>(json!({ "_onQuestionRequest": [question("chat-2", "q-other"), null] })).expect("q2"));
        s.acp_step(serde_json::from_value::<Event>(json!({ "_onElicitationRequest": [elicitation("chat-1", "el-a"), null] })).expect("e"));
        s.acp_step(serde_json::from_value::<Event>(json!({ "_onElicitationRequest": [elicitation("chat-2", "el-other"), null] })).expect("e2"));
        s.apply(Output::Subscribed(subscribed("chat-1", Some(vec![]), Some(vec![]))));
    });
    assert!(!rt.state.session.chat.acp.pending_questions.contains_key("q-a"));
    assert!(rt.state.session.chat.acp.pending_questions.contains_key("q-other"));
    assert!(!rt.state.session.chat.acp.pending_elicitations.contains_key("el-a"));
    assert!(rt.state.session.chat.acp.pending_elicitations.contains_key("el-other"));
}

#[test]
fn a_missing_list_leaves_that_kind_alone() {
    let mut rt = chat();
    set(&mut rt, |s| {
        s.acp_step(serde_json::from_value::<Event>(json!({ "_onQuestionRequest": [question("chat-1", "q-1"), null] })).expect("q"));
        s.acp_step(serde_json::from_value::<Event>(json!({ "_onElicitationRequest": [elicitation("chat-1", "el-1"), null] })).expect("e"));
        s.apply(Output::Subscribed(subscribed("chat-1", None, Some(vec![]))));
    });
    assert!(rt.state.session.chat.acp.pending_questions.contains_key("q-1"), "no question list: the question stays");
    assert!(rt.state.session.chat.acp.pending_elicitations.is_empty(), "an empty elicitation list drops the elicitation");
}

#[test]
fn a_question_whose_answer_is_in_flight_is_not_restored() {
    let mut rt = chat();
    set(&mut rt, |s| {
        s.apply(Output::Subscribed(subscribed("chat-1", Some(vec![question("chat-1", "q-1")]), None)));
        s.acp_step(Event::AnswerQuestion("q-1".into(), vec!["main".into()]));
    });
    assert!(!rt.state.session.chat.acp.pending_questions.contains_key("q-1"), "the answer takes the question down");
    set(&mut rt, |s| {
        s.apply(Output::Subscribed(subscribed("chat-1", Some(vec![question("chat-1", "q-1")]), None)));
    });
    assert!(!rt.state.session.chat.acp.pending_questions.contains_key("q-1"), "the answer is still in flight: the list does not bring the question back");
}
