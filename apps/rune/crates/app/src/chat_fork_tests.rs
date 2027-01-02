use client::ws::{Command, Output};
use rune::Runtime;

use super::*;
use crate::composer_accounts_tests::{answer, calls, claude_chat, claude_snapshot, settle};
use crate::phone::{MORE, RECENTS};
use crate::tests::{present, runtime_with, tap};

const CHAT: &str = "chat-1";
const NS: &str = "config:acp-registry:claude-acp";

fn entry(id: &str) -> Value {
    json!({ "sessionId": id, "projectId": "p-a", "cwd": "/work", "title": "Plan", "stableAgentNamespace": NS,
        "status": "closed", "lastActivityAt": 5.0, "resumeEligible": true })
}

fn fill(s: &mut State) {
    s.chats_listed(Ok(Some(json!([entry(CHAT)]))));
    let caps = json!({ "_meta": { "troupe/fork": { "supported": true, "atMessage": true } } });
    s.session.chat.acp.agents.insert("agent-1".into(), json!({ "id": "agent-1", "capabilities": caps }));
    let messages = [("turn:1", "user", "first"), ("m1", "agent", "ok"), ("turn:2", "user", "second")]
        .iter()
        .enumerate()
        .map(|(n, (id, role, text))| {
            serde_json::from_value(json!({ "id": id, "role": role, "streaming": false, "timestamp": n as f64 * 1000.0, "seq": n as f64 + 1.0,
                "blocks": [{ "type": "text", "text": text }] }))
            .unwrap()
        })
        .collect();
    s.session.chat.acp.messages.insert(CHAT.into(), messages);
}

fn change(rt: &mut Runtime<State>, f: impl FnOnce(&mut State)) {
    rt.update(|s, _| f(s));
    settle(rt);
    rt.settle_all();
    rt.frame(rt.state.now + 0.5);
}

fn desktop() -> Runtime<State> {
    let mut rt = claude_chat();
    change(&mut rt, fill);
    rt
}

fn phone() -> Runtime<State> {
    let mut s = claude_chat().state;
    fill(&mut s);
    let mut rt = runtime_with(s, (390.0, 844.0));
    change(&mut rt, |_| {});
    rt
}

fn forks(s: &State) -> Vec<Value> {
    calls(s, WsRequestType::ForkSession).into_iter().map(|(_, payload)| payload).collect()
}

fn toasts(s: &State) -> Vec<(String, Option<String>)> {
    s.toasts.visible().iter().map(|t| (t.title.clone(), t.description.clone())).collect()
}

fn refuse(rt: &mut Runtime<State>, code: &str, message: &str) {
    let (call, _) = calls(&rt.state, WsRequestType::ForkSession).pop().unwrap();
    let error = WsError { code: code.into(), message: message.into(), details: None };
    change(rt, |s| {
        s.apply(Output::Reply { call, result: Err(error) });
    });
}

fn labelled(rt: &Runtime<State>, label: &str) -> Option<(f32, f32)> {
    rt.elements()
        .into_iter()
        .find(|e| !e.exiting && (e.label.as_deref() == Some(label) || e.text.as_deref() == Some(label)))
        .map(|e| (e.rect[0] + e.rect[2] / 2.0, e.rect[1] + e.rect[3] / 2.0))
}

fn active(s: &State) -> Option<String> {
    crate::view::active_chat_session(s)
}

#[test]
fn edit_from_here_opens_the_fork_with_the_message_in_its_composer() {
    let mut rt = desktop();
    rt.state.account_group_mut(Provider::Claude).snapshot = Some(claude_snapshot(json!({ CHAT: "work" }), json!({})));
    assert!(!present(&rt, "message-fork-turn:1"));
    tap(&mut rt, "message-fork-turn:2");
    assert_eq!(forks(&rt.state), [json!({ "sessionId": CHAT, "beforeMessageId": "turn:2" })]);
    assert!(rt.state.session.sync.sent.iter().any(|c| matches!(c, Command::Call { kind: WsRequestType::ForkSession, ledgered: true, .. })));
    assert_eq!(toasts(&rt.state), [("Opening a new chat from here…".to_owned(), None)]);
    rt.state.fork_chat(CHAT, None);
    assert_eq!(forks(&rt.state).len(), 1, "one fork at a time");

    let reads = calls(&rt.state, WsRequestType::ListClaudeAccounts).len();
    answer(&mut rt, WsRequestType::ForkSession, entry("fork-1"));
    let s = &rt.state;
    assert!(toasts(s).is_empty());
    assert_eq!(active(s).as_deref(), Some("fork-1"));
    assert!(s.session.chats.get("fork-1").is_some());
    assert_eq!(s.chat_config_id("fork-1").as_deref(), Some("acp-registry:claude-acp"));
    let host = Host::Chat("fork-1".into());
    assert_eq!(s.draft(&host).unwrap().edit.text, "second");
    assert_eq!(s.session.composer.launch_focus.session.as_deref(), Some("fork-1"));
    let snapshot = s.account_group(Provider::Claude).snapshot.clone().unwrap();
    assert_eq!(snapshot["chatAccounts"]["fork-1"], "work");
    assert_eq!(calls(s, WsRequestType::ListClaudeAccounts).len(), reads + 1);
    assert!(!s.session.composer.saved.by_host.get(&host).is_some_and(|saved| saved.seeded), "the draft is saved");
}

#[test]
fn the_rail_menu_forks_the_whole_chat() {
    let mut rt = desktop();
    let row = rt.state.session.chats.get(CHAT).unwrap().clone();
    change(&mut rt, |s| s.open_chat_menu(&row, rune::PointerPress { x: 100.0, y: 100.0 }, false));
    let (x, y) = labelled(&rt, FORK_CHAT).expect("the menu offers Fork chat");
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    settle(&mut rt);
    assert_eq!(forks(&rt.state), [json!({ "sessionId": CHAT })]);
    assert!(!rt.state.overlays.is_open(crate::rail::CHAT_MENU));
    answer(&mut rt, WsRequestType::ForkSession, entry("fork-1"));
    assert_eq!(active(&rt.state).as_deref(), Some("fork-1"));
    assert!(rt.state.draft(&Host::Chat("fork-1".into())).is_none_or(|d| d.edit.text.is_empty()));
}

#[test]
fn failures_say_why_and_free_the_action() {
    let mut rt = desktop();
    rt.state.fork_chat(CHAT, None);
    refuse(&mut rt, "unsupported", "Claude no longer has this chat's conversation, so it cannot be forked.");
    assert_eq!(toasts(&rt.state), [(FAILED.to_owned(), Some("Claude no longer has this chat's conversation, so it cannot be forked.".to_owned()))]);
    assert_eq!(active(&rt.state).as_deref(), Some(CHAT));

    let lists = calls(&rt.state, WsRequestType::ListPersistedSessions).len();
    rt.state.fork_chat(CHAT, None);
    refuse(&mut rt, "outcome_unknown", "");
    assert_eq!(calls(&rt.state, WsRequestType::ListPersistedSessions).len(), lists + 1);
    assert!(!rt.state.forking());

    let of = |code: &str, message: &str| reason(&WsError { code: code.into(), message: message.into(), details: None });
    assert_eq!(of("agent_auth_required", "ACP_AUTH_REQUIRED: Claude needs you to sign in."), "Claude needs you to sign in.");
    assert_eq!(of("x", "Note: kept"), "Note: kept");
    assert!(of("not_implemented", "unknown").starts_with("Update Troupe"));
}

#[test]
fn only_chats_that_can_fork_offer_it() {
    let mut rt = desktop();
    let s = &mut rt.state;
    assert_eq!(s.fork_offer(CHAT), Some(None));
    s.session.chat.acp.sessions.get_mut(CHAT).unwrap().active_turn = true;
    assert_eq!(s.fork_offer(CHAT), Some(Some(model::acp::fork::BUSY)));
    s.fork_chat(CHAT, None);
    assert!(forks(s).is_empty());
    assert!(s.fork_draft_of(CHAT, "turn:2").is_some(), "an earlier message can still be edited");

    s.route = Route::ThreadWindow(CHAT.into());
    assert_eq!(s.fork_support(CHAT), None);
    s.route = Route::Workspace;
    s.session.chats.list_mut()[0].discovered = true;
    assert_eq!(s.fork_support(CHAT), None);
    s.session.chats.list_mut()[0].discovered = false;
    let gate = std::mem::replace(&mut s.first_run.gate, crate::first_run::Gate::Ok);
    s.first_run.writes = model::setup::Writes::Refused;
    assert_eq!(s.fork_support(CHAT), None);
    s.first_run.gate = gate;

    change(&mut rt, |s| {
        s.session.chat.acp.agents.insert("agent-1".into(), json!({ "id": "agent-1", "capabilities": {} }));
    });
    assert_eq!(rt.state.fork_support(CHAT), None);
    assert!(!present(&rt, "message-fork-turn:2"));
}

#[test]
fn a_quick_chat_forks_into_the_quick_view() {
    let mut rt = desktop();
    rt.state.fork_chat(CHAT, None);
    let mut quick = entry("fork-q");
    quick["kind"] = json!("quick");
    quick["projectId"] = json!(model::chats::UNASSIGNED_PROJECT);
    answer(&mut rt, WsRequestType::ForkSession, quick);
    assert!(rt.state.quick_notes_chat("fork-q"));
}

#[test]
fn the_phone_offers_both_in_its_sheets() {
    let mut rt = phone();
    assert!(!present(&rt, "message-fork-turn:2"));
    tap(&mut rt, "message-more-turn:2");
    change(&mut rt, |_| {});
    assert!(present(&rt, "message-sheet-edit"));
    tap(&mut rt, "message-sheet-fork");
    assert_eq!(forks(&rt.state)[0]["beforeMessageId"], "turn:2");
    change(&mut rt, |s| s.overlays.open(MORE));
    assert!(present(&rt, "more-fork-chat-row"), "a blocked row says why");
    refuse(&mut rt, "FORK_FAILED", "no");
    assert!(!present(&rt, "more-fork-chat-row") && present(&rt, "more-fork-chat"));

    change(&mut rt, |s| {
        s.close(MORE);
        s.overlays.open(crate::DRAWER);
        s.phone.chat = Some(CHAT.into());
        s.phone.chat_row = s.session.chats.get(CHAT).cloned();
        s.overlays.open(RECENTS);
    });
    tap(&mut rt, "recents-fork");
    assert_eq!(forks(&rt.state)[1], json!({ "sessionId": CHAT }));
    answer(&mut rt, WsRequestType::ForkSession, entry("fork-1"));
    assert!(!rt.state.overlays.is_open(crate::DRAWER));
    assert_eq!(active(&rt.state).as_deref(), Some("fork-1"));
}

#[test]
fn a_pi_chat_offers_fork_and_edit_from_here() {
    let pi = |id: &str| {
        let mut row = entry(id);
        row["stableAgentNamespace"] = json!(format!("config:{PI_CONFIG_ID}"));
        row
    };
    let mut rt = desktop();
    change(&mut rt, |s| {
        s.chats_listed(Ok(Some(json!([pi(CHAT), pi("chat-2")]))));
        s.session.composer.namespaces.insert(CHAT.into(), format!("config:{PI_CONFIG_ID}"));
        s.session.composer.namespaces.insert("chat-2".into(), format!("config:{PI_CONFIG_ID}"));
    });
    assert_eq!(rt.state.chat_config_id(CHAT).as_deref(), Some(PI_CONFIG_ID));
    assert!(menu_item(&rt.state, CHAT).is_some());
    assert!(menu_item(&rt.state, "chat-2").is_some(), "a chat not opened yet offers it too");
    tap(&mut rt, "message-fork-turn:2");
    assert_eq!(forks(&rt.state), [json!({ "sessionId": CHAT, "beforeMessageId": "turn:2" })]);
    let reads = calls(&rt.state, WsRequestType::ListClaudeAccounts).len();
    answer(&mut rt, WsRequestType::ForkSession, pi("fork-1"));
    assert_eq!(active(&rt.state).as_deref(), Some("fork-1"));
    assert_eq!(rt.state.draft(&Host::Chat("fork-1".into())).unwrap().edit.text, "second");
    assert_eq!(calls(&rt.state, WsRequestType::ListClaudeAccounts).len(), reads, "Pi has no accounts to read");
}

#[test]
fn an_opencode_chat_forks_whole_only() {
    let mut rt = desktop();
    let mut listed = entry("oc-1");
    listed["stableAgentNamespace"] = json!("config:acp-registry:opencode");
    change(&mut rt, |s| {
        s.account_group_mut(Provider::Claude).snapshot = Some(claude_snapshot(json!({}), json!({})));
        s.chats_listed(Ok(Some(json!([entry(CHAT), listed.clone()]))));
        let caps = json!({ "_meta": { "troupe/opencode": { "version": "2.7.0" }, "troupe/fork": { "supported": true, "atMessage": false } } });
        s.session.chat.acp.agents.insert("agent-1".into(), json!({ "id": "agent-1", "capabilities": caps }));
    });
    assert!(!present(&rt, "message-fork-turn:2"), "OpenCode cannot fork at a message");
    assert_eq!(rt.state.fork_support("oc-1"), Some(ForkSupport { at_message: false }));

    let row = rt.state.session.chats.get("oc-1").unwrap().clone();
    change(&mut rt, |s| s.open_chat_menu(&row, rune::PointerPress { x: 100.0, y: 100.0 }, false));
    let (x, y) = labelled(&rt, FORK_CHAT).expect("the menu offers Fork chat");
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    settle(&mut rt);
    assert_eq!(forks(&rt.state), [json!({ "sessionId": "oc-1" })]);
    let reads = calls(&rt.state, WsRequestType::ListClaudeAccounts).len();
    listed["sessionId"] = json!("oc-2");
    answer(&mut rt, WsRequestType::ForkSession, listed);
    assert_eq!(active(&rt.state).as_deref(), Some("oc-2"));
    assert_eq!(calls(&rt.state, WsRequestType::ListClaudeAccounts).len(), reads, "OpenCode has no Claude account");
}
