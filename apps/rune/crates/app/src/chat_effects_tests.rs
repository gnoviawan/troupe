//! Closed chats, remembered sign-in methods, and agent browser tabs. These
//! effects leave the model and must reach the app. Until they do, a closed
//! chat keeps its transcript, a remembered method is never saved, and an
//! agent tab is not tracked.

use client::ws::Command;
use model::acp::types::{ChatMessage, Role, SessionStatus};
use model::acp::Event;
use serde_json::{Value, json};
use troupe_protocol::ws::WsRequestType;

use crate::tests::loaded;

const CHAT: &str = "chat-1";

fn event(body: Value) -> Event {
    serde_json::from_value(body).expect("an event")
}

fn store_writes(s: &crate::State) -> Vec<Value> {
    s.session.sync
        .sent
        .iter()
        .filter_map(|command| match command {
            Command::Call { kind: WsRequestType::StoreWrite, payload, .. } => Some(payload.clone()),
            _ => None,
        })
        .collect()
}

fn sent(s: &crate::State, kind: WsRequestType) -> Vec<Value> {
    s.session.sync
        .sent
        .iter()
        .filter_map(|command| match command {
            Command::Call { kind: call, payload, .. } if *call == kind => Some(payload.clone()),
            _ => None,
        })
        .collect()
}

#[test]
fn closing_a_background_chat_drops_its_transcript() {
    let mut s = loaded();
    s.install_new_chat(CHAT, "agent-1");
    s.session.chat.acp.messages.get_mut(CHAT).expect("messages").push(ChatMessage {
        id: "m1".into(),
        role: Role::Agent,
        blocks: vec![json!({ "type": "text", "text": "keep-me-not" })],
        streaming: false,
        timestamp: 1.0,
        seq: Some(1.0),
        host_seq: None,
        message_id: None,
        read_only_guard: None,
        rest: Default::default(),
    });
    s.session.chat.acp.tool_calls.insert(CHAT.into(), vec![json!({ "toolCallId": "tool-1" }).as_object().unwrap().clone()]);
    s.session.chat.acp.sessions.get_mut(CHAT).expect("session").status = SessionStatus::Closed;
    s.session.chat.acp.book.open_chat_tabs.clear();
    s.acp_step(event(json!({ "closeSession": CHAT })));
    assert!(s.session.chat.acp.messages.get(CHAT).is_none_or(|m| m.is_empty()), "closed chat kept its messages");
    assert!(s.session.chat.acp.tool_calls.get(CHAT).is_none_or(|t| t.is_empty()), "closed chat kept its tool calls");
}

#[test]
fn a_remembered_auth_method_is_written_and_read_back() {
    let mut s = loaded();
    s.test_shared_read(crate::sync::Shared::AcpAuthMethods, 1);
    s.session.chat.acp.config_to_live_agent.insert("claude".into(), json!("agent-1"));
    s.session.chat.acp.agents.insert(
        "agent-1".into(),
        json!({ "id": "agent-1", "authMethods": [{ "id": "oauth", "type": "agent" }] }),
    );
    s.acp_step(event(json!({ "authenticateAgent": ["agent-1", "oauth", null] })));
    let call = s.session.sync.sent.iter().find_map(|command| match command {
        Command::Call { call, kind: WsRequestType::AuthenticateAgent, .. } => Some(*call),
        _ => None,
    });
    let call = call.expect("authenticate was sent");
    s.apply(client::ws::Output::Reply { call, result: Ok(Some(json!({ "ok": true }))) });
    let saved = store_writes(&s)
        .into_iter()
        .find(|payload| payload["key"] == "shared/lww/acp/auth-methods");
    let saved = saved.expect("the remembered method was not saved");
    let data = &saved["value"]["data"];
    assert_eq!(data["claude"], "oauth", "saved map: {saved}");

    let mut fresh = loaded();
    fresh.auth_methods_loaded(Some(data.clone()), false);
    assert_eq!(
        fresh.session.chat.acp.book.remembered_auth_methods.get("claude").map(String::as_str),
        Some("oauth"),
        "a reload did not restore the remembered method"
    );
}

#[test]
fn an_agent_browser_tab_is_tracked_and_logout_reaches_the_host() {
    let mut s = loaded();
    s.session.chat.acp.book.desktop = true;
    s.acp_step(event(json!({
        "_onBrowserAgentTab": [{
            "action": "open",
            "tabId": "agent-tab-1",
            "url": "https://example.com",
            "sessionId": CHAT
        }, null]
    })));
    assert_eq!(
        s.browser.control.agent_tab_session("agent-tab-1"),
        Some(CHAT),
        "the agent tab was not tracked"
    );
    s.acp_step(event(json!({ "_onBrowserStopChanged": { "sessionId": CHAT, "stopped": true } })));
    assert!(s.browser.control.is_session_stopped(CHAT), "Stop did not latch");
    s.acp_step(event(json!({ "_onBrowserTabClosed": { "tabId": "agent-tab-1" } })));
    assert_eq!(s.browser.control.agent_tab_session("agent-tab-1"), None, "the closed tab stayed tracked");

    s.session.chat.acp.agents.insert(
        "agent-1".into(),
        json!({ "capabilities": { "auth": { "logout": true } } }),
    );
    s.acp_step(event(json!({ "logoutAgent": "agent-1" })));
    let logged_out = sent(&s, WsRequestType::LogoutAgent);
    assert_eq!(logged_out, [json!({ "agentId": "agent-1" })]);
}

#[test]
fn a_factory_sign_in_reads_the_host_key_before_it_authenticates() {
    let mut s = loaded();
    s.install_new_chat(CHAT, "agent-1");
    s.session.chat.acp.config_to_live_agent.insert("factory-droid".into(), json!("agent-1"));
    s.session.chat.acp.agents.insert(
        "agent-1".into(),
        json!({ "authMethods": [{ "id": "factory-api-key", "type": "agent" }] }),
    );
    s.acp_step(event(json!({ "setMode": [CHAT, "plan"] })));
    let call = s.session.sync.sent.iter().find_map(|command| match command {
        Command::Call { call, kind: WsRequestType::SetMode, .. } => Some(*call),
        _ => None,
    });
    let call = call.expect("set_mode was sent");
    s.apply(client::ws::Output::Reply {
        call,
        result: Err(troupe_protocol::ws::WsError {
            code: "unauthorized".into(),
            message: "auth required".into(),
            details: None,
        }),
    });
    assert!(!s.session.chat.factory_key.is_empty(), "the host was not asked whether a Factory key is stored");
    assert!(sent(&s, WsRequestType::AuthenticateAgent).is_empty(), "authenticate ran before the key status");
    s.factory_key_fetched(Ok(json!({ "configured": true })));
    assert_eq!(
        sent(&s, WsRequestType::AuthenticateAgent),
        [json!({ "agentId": "agent-1", "methodId": "factory-api-key" })]
    );
}

#[test]
fn two_factory_sign_ins_both_continue_from_one_key_read() {
    let mut s = loaded();
    for (chat, agent) in [(CHAT, "agent-1"), ("chat-2", "agent-2")] {
        s.install_new_chat(chat, agent);
        s.session.chat.acp.agents.insert(
            agent.into(),
            json!({ "authMethods": [{ "id": "factory-api-key", "type": "agent" }] }),
        );
    }
    s.session.chat.acp.config_to_live_agent.insert("factory-droid".into(), json!("agent-1"));
    s.session.chat.acp.config_to_live_agent.insert("factory-droid\u{0}chat-2".into(), json!("agent-2"));
    for chat in [CHAT, "chat-2"] {
        s.acp_step(event(json!({ "setMode": [chat, "plan"] })));
        let call = s.session.sync.sent.iter().rev().find_map(|command| match command {
            Command::Call { call, kind: WsRequestType::SetMode, .. } => Some(*call),
            _ => None,
        });
        s.apply(client::ws::Output::Reply {
            call: call.expect("set_mode was sent"),
            result: Err(troupe_protocol::ws::WsError {
                code: "unauthorized".into(),
                message: "auth required".into(),
                details: None,
            }),
        });
    }
    assert_eq!(s.session.chat.factory_key.len(), 2, "the first Factory key read was replaced");
    s.factory_key_fetched(Ok(json!({ "configured": true })));
    let agents: Vec<String> = sent(&s, WsRequestType::AuthenticateAgent)
        .iter()
        .filter_map(|payload| payload["agentId"].as_str().map(str::to_owned))
        .collect();
    assert_eq!(agents, ["agent-1".to_owned(), "agent-2".to_owned()]);
}

#[test]
fn a_remembered_method_waits_for_the_read_then_saves_the_merged_book() {
    let mut s = loaded();
    s.session.chat.acp.config_to_live_agent.insert("claude".into(), json!("agent-1"));
    s.session.chat.acp.agents.insert(
        "agent-1".into(),
        json!({ "id": "agent-1", "authMethods": [{ "id": "oauth", "type": "agent" }] }),
    );
    s.acp_step(event(json!({ "authenticateAgent": ["agent-1", "oauth", null] })));
    let call = s.session.sync.sent.iter().find_map(|command| match command {
        Command::Call { call, kind: WsRequestType::AuthenticateAgent, .. } => Some(*call),
        _ => None,
    });
    s.apply(client::ws::Output::Reply {
        call: call.expect("authenticate was sent"),
        result: Ok(Some(json!({ "ok": true }))),
    });
    assert!(
        store_writes(&s).iter().all(|payload| payload["key"] != "shared/lww/acp/auth-methods"),
        "the method was written before the key was read"
    );
    let read = s.session.sync.sent.iter().find_map(|command| match command {
        Command::Call { call, kind: WsRequestType::StoreRead, payload, .. }
            if payload["key"] == "shared/lww/acp/auth-methods" =>
        {
            Some(*call)
        }
        _ => None,
    });
    s.apply(client::ws::Output::Reply {
        call: read.expect("the auth methods were not read again"),
        result: Ok(Some(json!({
            "revision": 4,
            "value": { "_version": 1, "data": { "other": "api" } }
        }))),
    });
    let saved = store_writes(&s)
        .into_iter()
        .find(|payload| payload["key"] == "shared/lww/acp/auth-methods")
        .expect("the remembered method was not saved after the read");
    assert_eq!(saved["baseRevision"], 4);
    assert_eq!(saved["value"]["data"]["claude"], "oauth");
    assert_eq!(saved["value"]["data"]["other"], "api");
}

#[test]
fn a_host_merge_replaces_a_method_this_client_did_not_change() {
    let mut s = loaded();
    s.test_shared_read(crate::sync::Shared::AcpAuthMethods, 1);
    s.session.chat.acp.book.remembered_auth_methods.insert("a".into(), "oauth".into());
    s.session.chat.acp.book.remembered_auth_methods.insert("b".into(), "old".into());
    s.write_shared(
        crate::sync::Shared::AcpAuthMethods,
        json!({ "a": "oauth", "b": "old" }),
    );
    let call = s.session.sync.sent.iter().find_map(|command| match command {
        Command::Call { call, kind: WsRequestType::StoreWrite, payload, .. }
            if payload["key"] == "shared/lww/acp/auth-methods" =>
        {
            Some(*call)
        }
        _ => None,
    });
    s.apply(client::ws::Output::Reply {
        call: call.expect("the book was not written"),
        result: Ok(Some(json!({
            "revision": 2,
            "merged": true,
            "value": { "_version": 1, "data": { "a": "oauth", "b": "new" } }
        }))),
    });
    assert_eq!(
        s.session.chat.acp.book.remembered_auth_methods.get("b").map(String::as_str),
        Some("new")
    );
    s.session.sync.sent.clear();
    s.write_shared(crate::sync::Shared::AcpAuthMethods, json!({ "a": "oauth", "b": "new", "c": "x" }));
    let again = store_writes(&s)
        .into_iter()
        .find(|payload| payload["key"] == "shared/lww/acp/auth-methods")
        .expect("the next save did not go out");
    assert_eq!(again["baseRevision"], 2);
    assert_eq!(again["value"]["data"]["b"], "new");
}

/// Alpha with a chat, the page its agent opened beside it, and two notes in a third pane, where the user works. The agent
/// then closes its page. Returns the notes' pane.
fn an_agent_closed_its_page(fullscreen: bool) -> (rune::Runtime<crate::State>, String) {
    use model::workspace::{Direction, Event, Tab, find_pane_containing_tab};
    let mut s = crate::tests::showing_alpha();
    s.apply(crate::tests::read_reply(8, Value::Null));
    s.apply(crate::tests::read_reply(9, Value::Null));
    s.session.chat.acp.book.desktop = true;
    s.session.workspace.step(Event::AddAgentChatTab(CHAT.into(), None));
    s.acp_step(event(json!({
        "_onBrowserAgentTab": [{ "action": "open", "tabId": "page", "url": "https://example.com", "sessionId": CHAT }, null]
    })));
    let page = find_pane_containing_tab(s.session.workspace.root(), "browser-page").expect("the page beside the chat").id.clone();
    let note = Tab::Editor { id: "edit-/w/alpha/a.md".into(), file_path: "/w/alpha/a.md".into() };
    s.session.workspace.step(Event::SplitPane(page, Direction::Horizontal, note, None, None));
    s.session.workspace.step(Event::AddEditorTab("/w/alpha/b.md".into(), None));
    let notes = s.session.workspace.tree().active_pane_id.clone();
    let mut rt = crate::tests::runtime_with(s, (1280.0, 800.0));
    rt.on_key = Some(|s, ev, tx| crate::keys::on_key(s, ev, tx));
    if fullscreen {
        rt.update_if(|s, _| {
            s.session.workspace.toggle_fullscreen(&notes);
            true
        });
    }
    rt.update_if(|s, _| {
        s.acp_step(event(json!({ "_onBrowserTabClosed": { "tabId": "page" } })));
        true
    });
    rt.frame(0.1);
    assert!(find_pane_containing_tab(rt.state.session.workspace.root(), "browser-page").is_none(), "the page is closed");
    (rt, notes)
}

/// The tabs left after the close-tab key.
fn after_the_close_tab_key(rt: &mut rune::Runtime<crate::State>) -> Vec<String> {
    let mac = crate::keys::platform().mac;
    let mods = rune::Mods { ctrl: !mac, cmd: true, ..rune::Mods::default() };
    rt.key(rune::KeyEvent { key: rune::Key::Command('w'), mods });
    rt.frame(1.0);
    let leaves = model::workspace::leaves(rt.state.session.workspace.root());
    leaves.into_iter().flat_map(|leaf| leaf.tabs.iter()).map(|tab| tab.id().to_owned()).collect()
}

/// An agent closes its page when it likes. The user goes on in the pane they work in: the next key or new tab must not go
/// to another one.
#[test]
fn an_agent_closing_its_page_leaves_the_user_in_their_pane() {
    let (mut rt, notes) = an_agent_closed_its_page(false);
    assert_eq!(rt.state.session.workspace.tree().active_pane_id, notes);
    let left = [format!("chat-{CHAT}"), "edit-/w/alpha/a.md".to_owned()];
    assert_eq!(after_the_close_tab_key(&mut rt), left, "the note goes, not the chat");
}

/// With one pane fullscreen the others are out of sight. A key must never act on a pane the user can't see.
#[test]
fn an_agent_closing_a_hidden_page_leaves_the_fullscreen_pane_active() {
    let (mut rt, notes) = an_agent_closed_its_page(true);
    let tree = rt.state.session.workspace.tree();
    assert_eq!(tree.fullscreen_pane_id.as_ref(), Some(&notes), "still fullscreen");
    assert_eq!(tree.active_pane_id, notes);
    let left = [format!("chat-{CHAT}"), "edit-/w/alpha/a.md".to_owned()];
    assert_eq!(after_the_close_tab_key(&mut rt), left, "the note on screen goes, not the hidden chat");
}
