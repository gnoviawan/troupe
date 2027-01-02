use client::ws::{Command, Output};
use model::acp::Event;
use model::acp::types::SessionStatus;
use rune::Runtime;
use serde_json::{Value, json};
use troupe_protocol::ws::{WsError, WsRequestType};

use crate::State;
use crate::tests::{present, runtime_with, tap, tap_settled};

const CHAT: &str = "chat-1";
const DESKTOP: (f32, f32) = (1280.0, 800.0);
const PHONE: (f32, f32) = (390.0, 844.0);

fn caps() -> Value {
    json!({ "loadSession": true, "sessionCapabilities": { "resume": {} },
        "_meta": { "troupeSessions": { "codex": true, "read": true, "ephemeral": true, "fork": true, "forkAtTurn": true } } })
}

fn row(id: &str) -> Value {
    json!({ "sessionId": id, "projectId": "p-a", "cwd": "/work", "title": "Plan", "stableAgentNamespace": "config:codex", "discovered": false, "lastActivityAt": 5 })
}

fn messages() -> Value {
    let m = |id: &str, role: &str, seq: u32| json!({ "id": id, "role": role, "seq": seq, "timestamp": seq, "streaming": false, "blocks": [{ "type": "text", "text": format!("words {seq}") }] });
    json!([m("turn:t1", "user", 1), m("r1", "agent", 2)])
}

fn history(id: &str, messages: Value) -> Value {
    json!({ "metadata": { "id": id, "agentId": "agent-1", "agentConfigId": "codex", "cwd": "/work", "projectId": "p-a", "lastSeq": 2 },
        "messages": messages, "toolCalls": [] })
}

fn state(caps: Value) -> State {
    let mut s = crate::tests::showing_alpha();
    s.apply(Output::Reply { call: 8, result: Ok(None) });
    s.apply(Output::Reply { call: 9, result: Ok(None) });
    s.agents_loaded(Some(json!([{ "id": "codex", "name": "Codex", "command": "codex-acp" }])));
    s.chats_listed(Ok(Some(json!([row(CHAT), row("chat-9")]))));
    s.install_chat(CHAT, json!({ "agentId": "agent-1", "turnActive": false, "cwd": "/work", "projectId": "p-a", "agentConfigId": "codex" }));
    let acp = &mut s.session.chat.acp;
    acp.messages.insert(CHAT.into(), serde_json::from_value(messages()).expect("messages"));
    acp.agents.insert("agent-1".into(), json!({ "id": "agent-1", "capabilities": caps }));
    acp.agent_status.insert("agent-1".into(), json!("connected"));
    acp.config_to_live_agent.insert("codex\u{0}/work".into(), json!("agent-1"));
    s.session.workspace.step(model::workspace::Event::AddAgentChatTab(CHAT.into(), None));
    s.sync_chats();
    s
}

fn last(s: &State, kind: WsRequestType) -> Option<(u64, Value)> {
    s.session.sync.sent.iter().rev().find_map(|c| match c {
        Command::Call { call, kind: k, payload, .. } if *k == kind && s.session.sync.pending.contains_key(call) => Some((*call, payload.clone())),
        _ => None,
    })
}

fn sent(s: &State, kind: WsRequestType) -> Value {
    last(s, kind).unwrap_or_else(|| panic!("no {kind:?} waits")).1
}

fn reply(s: &mut State, kind: WsRequestType, result: Result<Value, WsError>) {
    let (call, _) = last(s, kind).unwrap_or_else(|| panic!("no {kind:?} waits"));
    s.apply(Output::Reply { call, result: result.map(Some) });
    s.flush_chat();
}

fn refusal(code: &str, message: &str) -> Result<Value, WsError> {
    Err(WsError { code: code.into(), message: message.into(), details: None })
}

fn toasts(s: &State) -> Vec<String> {
    s.toasts.visible().iter().map(|t| t.title.clone()).collect()
}

fn act(rt: &mut Runtime<State>, f: impl FnOnce(&mut State)) {
    rt.update(|s, _| {
        f(s);
        s.flush_chat();
    });
    rt.settle_all();
    rt.frame(0.1);
}

/// Answer the reads of an open of `id` up to its resume.
fn until_resume(s: &mut State, id: &str, body: Value) -> Value {
    for _ in 0..6 {
        if let Some((_, resume)) = last(s, WsRequestType::ResumeSession) {
            return resume;
        }
        if last(s, WsRequestType::GetSessionPayloadTail).is_some() {
            reply(s, WsRequestType::GetSessionPayloadTail, Ok(body.clone()));
        } else if last(s, WsRequestType::GetSessionPayload).is_some() {
            reply(s, WsRequestType::GetSessionPayload, Ok(body.clone()));
        } else {
            let owner = json!([{ "id": "agent-1", "configId": "codex", "capabilities": caps(), "ownsSession": [id] }]);
            reply(s, WsRequestType::ListAgents, Ok(owner));
        }
    }
    panic!("no resume of {id}")
}

fn reopen(s: &mut State) -> Value {
    s.session.chat.acp.sessions.get_mut(CHAT).expect("the chat").status = SessionStatus::Closed;
    s.resume_stopped_chat(CHAT);
    s.flush_chat();
    until_resume(s, CHAT, history(CHAT, messages()))
}

fn forked() -> Value {
    json!({ "sessionId": "chat-2", "session": row("chat-2"), "ownAccount": false })
}

#[test]
fn fork_from_here_opens_the_new_chat() {
    let mut rt = runtime_with(state(caps()), DESKTOP);
    act(&mut rt, |_| {});
    tap(&mut rt, "message-fork-r1");
    assert_eq!(sent(&rt.state, WsRequestType::ForkSession), json!({ "agentId": "agent-1", "sessionId": CHAT, "afterTurn": "turn:t1" }));
    assert_eq!(toasts(&rt.state), ["Forking chat…"]);
    act(&mut rt, |s| reply(s, WsRequestType::ForkSession, Ok(forked())));
    assert!(toasts(&rt.state).is_empty());
    assert!(rt.state.session.chats.get("chat-2").is_some());
    assert_eq!(rt.state.chat_config_id("chat-2").as_deref(), Some("codex"));
    assert!(rt.state.open_chat_tabs().contains(&"chat-2".to_owned()));
    assert!(last(&rt.state, WsRequestType::ListPersistedSessions).is_some());
}

#[test]
fn a_failed_fork_shows_a_toast() {
    let mut s = state(caps());
    s.fork_chat(CHAT, None);
    assert_eq!(sent(&s, WsRequestType::ForkSession), json!({ "agentId": "agent-1", "sessionId": CHAT }));
    reply(&mut s, WsRequestType::ForkSession, refusal("unsupported", "This agent cannot fork chats."));
    assert_eq!(toasts(&s), ["Could not fork this chat"]);
    assert!(!s.session.chat.acp.is_forking(CHAT));
}

fn menu_item(rt: &Runtime<State>, label: &str) -> Option<String> {
    rt.elements().into_iter().find(|e| !e.exiting && e.key.as_deref().is_some_and(|k| k.starts_with("chat-menu-item")) && e.label.as_deref() == Some(label))?.key
}

#[test]
fn the_rail_menu_forks_a_chat_that_is_not_open() {
    let mut rt = runtime_with(state(caps()), DESKTOP);
    act(&mut rt, |s| {
        let row = s.session.chats.get("chat-9").expect("the row").clone();
        s.open_chat_dropdown(&row, false);
    });
    let item = menu_item(&rt, "Fork this chat").expect("the menu offers a fork");
    tap(&mut rt, &item);
    // The open chat keeps its own process.
    act(&mut rt, |s| reply(s, WsRequestType::SpawnAgent, Ok(json!({ "agentId": "agent-2", "capabilities": caps(), "authMethods": [] }))));
    assert_eq!(sent(&rt.state, WsRequestType::ForkSession)["sessionId"], "chat-9");
}

#[test]
fn other_agents_get_no_fork_and_no_marks() {
    let mut s = state(json!({ "loadSession": true, "sessionCapabilities": { "resume": {} } }));
    assert!(!s.can_fork_chat(CHAT) && !s.can_fork_chat("chat-9"));
    s.session.chat.acp.sessions.get_mut(CHAT).expect("the chat").status = SessionStatus::Closed;
    s.session.chat.acp.selected_agent_config_id = Some("codex".into());
    s.acp_step(Event::GenerateCommitMessage("/work".into(), "diff".into(), 4));
    assert!(sent(&s, WsRequestType::CreateSession).get("oneShot").is_none());
    assert!(reopen(&mut s).get("continueIfMissing").is_none());
}

#[test]
fn a_one_shot_create_is_marked() {
    let mut s = state(caps());
    s.session.chat.acp.sessions.get_mut(CHAT).expect("the chat").status = SessionStatus::Closed;
    s.session.chat.acp.selected_agent_config_id = Some("codex".into());
    s.acp_step(Event::GenerateCommitMessage("/work".into(), "diff".into(), 4));
    assert_eq!(sent(&s, WsRequestType::CreateSession)["oneShot"], true);
}

#[test]
fn a_continued_chat_takes_over_the_tab() {
    let mut s = state(caps());
    assert_eq!(reopen(&mut s)["continueIfMissing"], true);
    reply(&mut s, WsRequestType::ResumeSession, Ok(json!({ "continuedIn": { "newSessionId": "chat-2", "configId": "codex" } })));
    let mut next = history("chat-2", json!([]));
    next["metadata"]["continuedFrom"] = json!(CHAT);
    until_resume(&mut s, "chat-2", next);
    reply(&mut s, WsRequestType::ResumeSession, Ok(json!({ "replaySnapshot": null })));
    assert_eq!(s.open_chat_tabs(), ["chat-2"]);
    assert_eq!(s.session.chat.acp.sessions["chat-2"].status, SessionStatus::Active);
    assert_eq!(s.session.chats.get("chat-2").and_then(|c| c.continued_from.as_deref()), Some(CHAT));
    assert!(toasts(&s).is_empty(), "{:?}", toasts(&s));
}

#[test]
fn a_provider_mismatch_offers_to_continue_in_a_fork() {
    let mut s = state(caps());
    reopen(&mut s);
    reply(&mut s, WsRequestType::ResumeSession, refusal("ACP_MODEL_PROVIDER_MISMATCH", "This chat uses model provider \"a\"."));
    let mut rt = runtime_with(s, DESKTOP);
    act(&mut rt, |_| {});
    assert!(present(&rt, "chat-mismatch-chat-1") && !present(&rt, "chat-stopped-chat-1"));
    tap(&mut rt, "chat-mismatch-chat-1-fork");
    assert_eq!(sent(&rt.state, WsRequestType::ForkSession), json!({ "agentId": "agent-1", "sessionId": CHAT }));
    act(&mut rt, |s| reply(s, WsRequestType::ForkSession, Ok(forked())));
    assert!(rt.state.open_chat_tabs().contains(&"chat-2".to_owned()));
}

#[test]
fn the_phone_sheets_offer_a_fork() {
    let mut rt = runtime_with(state(caps()), PHONE);
    act(&mut rt, |s| {
        s.open_message_sheet(ui::chat::MessageSheet {
            session: CHAT.into(),
            message_id: "r1".into(),
            reply: true,
            text: "words 2".into(),
            excerpt: ui::markdown::Rendered { text: "words 2".into(), is_code: false },
            edit: None,
            retry: false,
        });
    });
    tap(&mut rt, "message-sheet-fork");
    assert_eq!(sent(&rt.state, WsRequestType::ForkSession)["afterTurn"], "turn:t1");
    act(&mut rt, |s| reply(s, WsRequestType::ForkSession, refusal("unsupported", "no")));
    tap_settled(&mut rt, "phone-more-button");
    tap(&mut rt, "more-fork-chat");
    assert!(sent(&rt.state, WsRequestType::ForkSession).get("afterTurn").is_none());
}
