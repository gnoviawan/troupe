//! Removing an Account restarts the chats that ran on it, whether the host stopped their agent
//! before the reply, its stop arrives after the reply, or the agent still runs.

use client::ws::Output;
use model::acp::types::SessionStatus;
use model::settings::account_chip::config_for;
use model::settings::accounts::Provider;
use rune::Runtime;
use serde_json::{Value, json};
use troupe_protocol::ws::{WsError, WsRequestType};

use crate::State;
use crate::composer_accounts_tests::{answer, calls, claude_snapshot, settle};
use crate::settings_accounts::{Act, Target, kind};

const CHAT: &str = "chat-1";

fn edit(rt: &mut Runtime<State>, f: impl FnOnce(&mut State)) {
    rt.update_if(|s, _| {
        f(s);
        true
    });
    settle(rt);
}

/// An open chat of `p` in `p-a` on `agent-1`, with its account list read.
fn chat(p: Provider, snapshot: Value) -> Runtime<State> {
    let config = config_for(p);
    let mut s = crate::tests::showing_alpha();
    s.apply(Output::Reply { call: 8, result: Ok(None) });
    s.apply(Output::Reply { call: 9, result: Ok(None) });
    s.agents_loaded(Some(json!([{ "id": config, "name": "Agent", "command": "agent" }])));
    let mut rt = Runtime::new(s, crate::view, (1280.0, 800.0), rune::Env::new(true, 1.0));
    rt.frame(0.0);
    edit(&mut rt, |s| {
        let launch = crate::launch::Launch {
            project_id: "p-a".into(),
            pane: None,
            spawn: Value::Null,
            worktree_progress: None,
            worktree: None,
            handoff: None,
            replaces: None,
            config_id: config.into(),
            cwd: "/work".into(),
            send: ui::composer::Send::Text { text: String::new() },
            saved: None,
        };
        s.acp_step(serde_json::from_value(json!({ "_onAgentSpawned": { "agentId": "agent-1", "capabilities": { "loadSession": true } } })).expect("event"));
        s.install_launched_chat(CHAT, "agent-1", &launch);
        s.session.composer.namespaces.insert(CHAT.into(), format!("config:{config}"));
        s.session.composer.launched.insert(CHAT.into(), crate::composer::Launched { project_id: "p-a".into(), cwd: "/work".into() });
        s.session.workspace.step(model::workspace::Event::AddAgentChatTab(CHAT.into(), None));
        s.sync_chats();
    });
    answer(&mut rt, kind(p, Act::List), snapshot);
    rt
}

fn remove(rt: &mut Runtime<State>, provider: Provider) {
    edit(rt, |s| {
        s.accounts_open_remove(Target { provider, id: "work".into(), name: "Work".into() });
        s.accounts_confirm_remove();
    });
    assert_eq!(calls(&rt.state, kind(provider, Act::Remove)).len(), 1);
}

fn removed(rt: &mut Runtime<State>, p: Provider, projects: &[&str], chats: &[&str]) {
    answer(rt, kind(p, Act::Remove), json!({ "movedProjectIds": projects, "movedChatIds": chats }));
}

/// What the host announces when it stops `agent-1`.
fn host_stops(rt: &mut Runtime<State>) {
    edit(rt, |s| {
        for event in [
            json!({ "_onSessionClosed": { "agentId": "agent-1", "sessionId": CHAT } }),
            json!({ "_onAgentDisconnected": { "agentId": "agent-1", "reason": "killed" } }),
        ] {
            s.acp_step(serde_json::from_value(event).expect("event"));
        }
    });
}

fn status(rt: &Runtime<State>) -> SessionStatus {
    rt.state.session.chat.acp.sessions[CHAT].status
}

fn reopens(rt: &Runtime<State>) -> usize {
    calls(&rt.state, WsRequestType::GetSessionPayloadTail).len()
}

/// Answer the reopen until the chat runs on `agent-2`. Returns the spawn request.
fn come_back(rt: &mut Runtime<State>, p: Provider) -> Value {
    let payload = json!({
        "metadata": { "id": CHAT, "agentId": "agent-1", "agentConfigId": config_for(p), "cwd": "/work", "projectId": "p-a",
            "title": "Chat", "status": "closed", "createdAt": 5, "lastSeq": 2 },
        "messages": [{ "id": "turn:1", "role": "user", "seq": 1, "timestamp": 1, "streaming": false, "blocks": [{ "type": "text", "text": "hi" }] }],
        "toolCalls": [],
        "switches": [],
    });
    for _ in 0..3 {
        if !calls(&rt.state, WsRequestType::SpawnAgent).is_empty() {
            break;
        }
        answer(rt, WsRequestType::GetSessionPayloadTail, payload.clone());
    }
    let (_, spawn) = calls(&rt.state, WsRequestType::SpawnAgent).pop().expect("the reopen starts a fresh agent");
    answer(rt, WsRequestType::SpawnAgent, json!({ "agentId": "agent-2", "capabilities": { "loadSession": true }, "authMethods": [] }));
    let resumed = [WsRequestType::LoadSession, WsRequestType::ResumeSession]
        .into_iter()
        .find(|k| !calls(&rt.state, *k).is_empty())
        .expect("the chat resumes its session");
    answer(rt, resumed, json!({}));
    settle(rt);
    assert_eq!(status(rt), SessionStatus::Active);
    assert_eq!(rt.state.session.chat.acp.sessions[CHAT].agent_id, "agent-2");
    assert!(rt.state.session.composer.account_chips.restarts.is_empty(), "the restart finished");
    spawn
}

fn project_on_work() -> Value {
    claude_snapshot(json!({}), json!({ "p-a": "work" }))
}

#[test]
fn a_chat_the_host_stopped_before_the_reply_reopens() {
    let p = Provider::Codex;
    let mut rt = chat(p, project_on_work());
    let before = reopens(&rt);
    remove(&mut rt, p);
    host_stops(&mut rt);
    assert_eq!(status(&rt), SessionStatus::Closed);
    assert_eq!(reopens(&rt), before, "nothing reopens before the host deleted the account");
    removed(&mut rt, p, &["p-a"], &[]);
    assert_eq!(reopens(&rt), before + 1);
    assert!(calls(&rt.state, WsRequestType::CloseSession).is_empty(), "a stopped chat needs no close");
    come_back(&mut rt, p);
    assert_eq!(calls(&rt.state, WsRequestType::SpawnAgent).len(), 1);
}

#[test]
fn a_stop_that_arrives_after_the_reply_still_reopens_the_chat() {
    let p = Provider::Codex;
    let mut rt = chat(p, project_on_work());
    let before = reopens(&rt);
    remove(&mut rt, p);
    let (call, _) = calls(&rt.state, kind(p, Act::Remove)).pop().expect("sent");
    // Both land in one batch, the reply first.
    edit(&mut rt, |s| {
        s.apply(Output::Reply { call, result: Ok(Some(json!({ "movedProjectIds": ["p-a"], "movedChatIds": [] }))) });
        s.acp_step(serde_json::from_value(json!({ "_onAgentDisconnected": { "agentId": "agent-1", "reason": "killed" } })).expect("event"));
    });
    assert_eq!(reopens(&rt), before + 1);
    come_back(&mut rt, p);
    host_stops(&mut rt);
    assert_eq!(status(&rt), SessionStatus::Active, "a late stop of the old agent leaves the new one alone");
}

#[test]
fn a_stop_during_the_close_reopens_the_chat_once() {
    let p = Provider::Codex;
    let mut rt = chat(p, project_on_work());
    let before = reopens(&rt);
    remove(&mut rt, p);
    removed(&mut rt, p, &["p-a"], &[]);
    assert_eq!(calls(&rt.state, WsRequestType::CloseSession).len(), 1);
    host_stops(&mut rt);
    answer(&mut rt, WsRequestType::CloseSession, json!({}));
    assert_eq!(reopens(&rt), before + 1);
    come_back(&mut rt, p);
}

#[test]
fn removing_the_default_restarts_the_projects_that_follow_it() {
    let p = Provider::Codex;
    let mut snapshot = claude_snapshot(json!({}), json!({}));
    snapshot["defaultAccountId"] = json!("work");
    let mut rt = chat(p, snapshot);
    remove(&mut rt, p);
    host_stops(&mut rt);
    removed(&mut rt, p, &[], &[]);
    assert_eq!(rt.state.session.chat.acp.credential_epoch(config_for(p), "p-a"), 1);
    assert_eq!(rt.state.account_group(p).snapshot.as_ref().expect("held")["defaultAccountId"], "personal");
    come_back(&mut rt, p);
}

#[test]
fn a_chat_that_ran_the_account_as_its_own_reopens_on_its_projects() {
    let p = Provider::Codex;
    let mut rt = chat(p, claude_snapshot(json!({ CHAT: "work" }), json!({})));
    assert!(rt.state.session.chat.acp.book.own_account_chats.contains(CHAT));
    remove(&mut rt, p);
    host_stops(&mut rt);
    removed(&mut rt, p, &[], &[CHAT]);
    assert!(!rt.state.session.chat.acp.book.own_account_chats.contains(CHAT));
    let spawn = come_back(&mut rt, p);
    assert!(spawn.get("sessionId").is_none_or(Value::is_null), "the new agent is the project's: {spawn}");
}

#[test]
fn claude_and_antigravity_chats_restart_too() {
    for p in [Provider::Claude, Provider::Antigravity] {
        let mut rt = chat(p, project_on_work());
        remove(&mut rt, p);
        removed(&mut rt, p, &["p-a"], &[]);
        assert_eq!(calls(&rt.state, WsRequestType::CloseSession).len(), 1, "{p:?}");
        answer(&mut rt, WsRequestType::CloseSession, json!({}));
        come_back(&mut rt, p);
    }
}

#[test]
fn a_chat_on_another_account_stays() {
    let p = Provider::Codex;
    let mut rt = chat(p, claude_snapshot(json!({ CHAT: "personal" }), json!({ "p-a": "work" })));
    let before = reopens(&rt);
    remove(&mut rt, p);
    removed(&mut rt, p, &["p-a"], &[]);
    assert!(calls(&rt.state, WsRequestType::CloseSession).is_empty());
    assert_eq!(reopens(&rt), before);
    assert_eq!(status(&rt), SessionStatus::Active);
}

#[test]
fn a_failed_removal_reopens_what_the_host_stopped() {
    let p = Provider::Codex;
    let mut rt = chat(p, project_on_work());
    let before = reopens(&rt);
    remove(&mut rt, p);
    host_stops(&mut rt);
    let (call, _) = calls(&rt.state, kind(p, Act::Remove)).pop().expect("sent");
    edit(&mut rt, |s| {
        let error = WsError { code: "unsupported".into(), message: "disk full".into(), details: None };
        s.apply(Output::Reply { call, result: Err(error) });
    });
    assert_eq!(reopens(&rt), before + 1);
}
