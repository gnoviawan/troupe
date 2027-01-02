use client::ws::Output;
use rune::{Key, KeyEvent, Mods, Runtime};
use serde_json::{Value, json};
use troupe_protocol::ws::{SessionSubscribeReply, WsRequestType};

use crate::State;
use crate::chat_docks_tests::{ask, permission};
use crate::chat_strips_tests::{chat, chat_at, sent, set};
use crate::tests::{present, tap};

const CARD: &str = "async-question-dock-chat-1";
const COMPOSER: &str = "composer-chat-chat-1-card";
const FIELD: &str = "composer-chat-chat-1-field";
const APPROVAL: &str = "permission-dock-chat-1";

fn question(id: &str) -> Value {
    json!({
        "agentId": "agent-1", "sessionId": "chat-1", "requestId": id, "mode": "form",
        "message": "Which environment?", "asyncDelivery": true,
        "fields": [
            { "name": "question_0", "kind": "enum", "required": false, "title": "Which environment?",
              "options": [{ "value": "Staging", "label": "Staging" }, { "value": "Prod", "label": "Prod" }] },
            { "name": "question_0_custom", "kind": "string", "required": false, "options": [] },
        ],
    })
}

fn raise(rt: &mut Runtime<State>, request: Value) {
    ask(rt, json!({ "_onElicitationRequest": [request, null] }));
}

fn end_turn(rt: &mut Runtime<State>) {
    ask(rt, json!({ "_onPromptComplete": [{ "agentId": "agent-1", "sessionId": "chat-1", "stopReason": "end_turn", "turnId": "t1" }, null] }));
}

fn answers(rt: &Runtime<State>) -> Vec<Value> {
    sent(&rt.state, WsRequestType::RespondElicitation)
}

fn rect(rt: &Runtime<State>, key: &str) -> [f32; 4] {
    rt.presented(key).unwrap_or_else(|| panic!("{key} is not drawn")).0
}

fn focused(rt: &mut Runtime<State>) -> Option<String> {
    let mut out = None;
    rt.update(|_, tx| out = tx.focused().map(str::to_owned));
    out
}

#[test]
fn the_card_stands_over_the_composer_and_leaves_its_focus() {
    let mut rt = chat();
    rt.state.session.host = Some(crate::host::Host::quiet());
    set(&mut rt, |_| {});
    tap(&mut rt, FIELD);
    assert_eq!(focused(&mut rt).as_deref(), Some(FIELD));
    raise(&mut rt, question("q1"));
    let (card, composer) = (rect(&rt, CARD), rect(&rt, COMPOSER));
    assert_eq!(composer[1] - (card[1] + card[3]), 14.0);
    assert_eq!((card[0], card[2]), (composer[0], composer[2]));
    assert!(crate::chat_view::composer_shown(&rt.state, "chat-1"));
    assert!(!crate::chat_docks::standing_in(&rt.state, "chat-1"));
    assert_eq!(focused(&mut rt).as_deref(), Some(FIELD), "the card takes no focus");
    rt.key(KeyEvent { key: Key::Text("1".into()), mods: Mods::default() });
    set(&mut rt, |_| {});
    assert!(rt.state.session.chat.reader.form_of("q1").is_none_or(|f| f.picks.is_empty()), "typing goes to the composer");
}

#[test]
fn an_approval_shows_beside_the_card_and_the_card_outlives_the_turn() {
    let mut rt = chat();
    raise(&mut rt, question("q1"));
    ask(&mut rt, permission());
    let (card, approval, composer) = (rect(&rt, CARD), rect(&rt, APPROVAL), rect(&rt, COMPOSER));
    assert!(card[1] + card[3] <= approval[1] && approval[1] + approval[3] <= composer[1]);
    assert!(present(&rt, "permission-option-once"));
    end_turn(&mut rt);
    assert!(present(&rt, CARD) && !present(&rt, APPROVAL));

    tap(&mut rt, "elicitation-option-question_0-0");
    tap(&mut rt, "elicitation-q-primary");
    assert_eq!(answers(&rt), [json!({ "agentId": "agent-1", "requestId": "q1", "action": "accept", "content": { "question_0": "Staging" } })]);
    set(&mut rt, |_| {});
    assert!(!present(&rt, CARD));
}

#[test]
fn the_card_is_dismissed_open_or_folded() {
    let mut rt = chat();
    raise(&mut rt, question("q1"));
    raise(&mut rt, question("q2"));
    let said = |rt: &Runtime<State>, words: &str| rt.elements().iter().any(|e| !e.exiting && e.text.as_deref() == Some(words));
    assert!(said(&rt, "Optional. 1 more question waits after this."));
    tap(&mut rt, "elicitation-q-cancel");
    set(&mut rt, |_| {});
    assert!(present(&rt, "elicitation-q2"), "the next one follows");
    tap(&mut rt, "elicitation-q-minimize");
    assert!(present(&rt, "question-minimized"));
    tap(&mut rt, "elicitation-q-cancel");
    let dismissed: Vec<(Value, Value)> = answers(&rt).into_iter().map(|a| (a["requestId"].clone(), a["action"].clone())).collect();
    assert_eq!(dismissed, [(json!("q1"), json!("cancel")), (json!("q2"), json!("cancel"))]);
}

#[test]
fn a_text_question_takes_an_answer_and_skipping_all_declines() {
    let mut rt = chat();
    let mut text = question("q1");
    text["fields"] = json!([{ "name": "question_0", "kind": "string", "required": false, "title": "Why?", "options": [] }]);
    raise(&mut rt, text.clone());
    assert!(present(&rt, "elicitation-other-question_0"));
    tap(&mut rt, "elicitation-q-skip");
    text["requestId"] = json!("q2");
    raise(&mut rt, text);
    set(&mut rt, |s| s.session.chat.reader.form("q2").text("question_0").replace_text("Because"));
    tap(&mut rt, "elicitation-q-primary");
    let sent = answers(&rt);
    assert_eq!(sent[0]["action"], "decline");
    assert_eq!(sent[1]["content"], json!({ "question_0": "Because" }));
}

#[test]
fn a_blocking_form_goes_first_and_the_card_returns() {
    let mut rt = chat();
    raise(&mut rt, question("q1"));
    let mut blocking = question("q0");
    blocking["asyncDelivery"] = json!(false);
    raise(&mut rt, blocking);
    assert!(present(&rt, "elicitation-q0") && !present(&rt, CARD) && !present(&rt, COMPOSER));
    end_turn(&mut rt);
    assert!(present(&rt, CARD) && present(&rt, COMPOSER));
}

#[test]
fn a_resubscribe_restores_the_card_as_one() {
    let mut rt = chat();
    let reply = SessionSubscribeReply {
        session_id: "chat-1".into(),
        replayed: 1,
        log_epoch: "e".into(),
        head_seq: 20,
        pending_permissions: None,
        pending_questions: None,
        pending_elicitations: Some(vec![question("q1")]),
        pending_mcp_installs: None,
        pending_consents: None,
        comu_state: None,
    };
    set(&mut rt, |s| s.apply(Output::Subscribed(reply)));
    ask(&mut rt, json!({ "_onElicitationRequest": [question("q0"), 15] }));
    end_turn(&mut rt);
    assert!(present(&rt, "elicitation-q1") && present(&rt, CARD) && present(&rt, COMPOSER));
    ask(&mut rt, json!({ "_onSessionClosed": { "agentId": "agent-1", "sessionId": "chat-1" } }));
    assert!(!present(&rt, CARD));
}

#[test]
fn on_a_short_phone_the_composer_stays_on_screen() {
    let mut rt = chat_at((320.0, 568.0));
    rt.state.session.host = Some(crate::host::Host::quiet());
    let mut long = question("q1");
    long["fields"][0]["options"] = (0..12).map(|n| json!({ "value": n.to_string(), "label": format!("Option {n}") })).collect();
    raise(&mut rt, long);
    for key in [COMPOSER, "elicitation-q-cancel", "elicitation-q-primary"] {
        let r = rect(&rt, key);
        assert!(r[1] >= 0.0 && r[1] + r[3] <= 568.0, "{key} is on screen: {r:?}");
    }
}
