use client::ws::Command;
use serde_json::{Value, json};
use troupe_protocol::ws::{WsError, WsRequestType};

use crate::State;
use crate::tests::connected;

const CODEX: &str = "acp-registry:codex-acp";
const KEY: &str = "acp-registry:codex-acp\u{0}/work\u{0}project\u{0}p-a";

fn lists(s: &State) -> usize {
    s.session.sync
        .sent
        .iter()
        .filter(|c| matches!(c, Command::Call { kind, .. } if *kind == WsRequestType::ListCodexAccounts))
        .count()
}

fn session(id: &str, agent: &str) -> model::acp::types::Session {
    serde_json::from_value(json!({
        "id": id, "agentId": agent, "status": "active", "title": id, "activeTurn": false, "openTurnId": null
    }))
    .expect("a session")
}

fn configured() -> State {
    let mut s = connected();
    s.agents_loaded(Some(json!([
        { "id": CODEX, "name": "Codex", "command": "npx", "args": ["-y", "@agentclientprotocol/codex-acp"] }
    ])));
    s
}

fn live() -> State {
    let mut s = configured();
    s.session.chat.acp.config_to_live_agent.insert(KEY.into(), json!("agent-1"));
    s
}

fn snapshot(default: bool, work: bool) -> Value {
    json!({
        "accounts": [
            { "id": "default", "name": "Default", "builtin": true, "signedIn": default },
            { "id": "work", "name": "Work", "builtin": false, "signedIn": work }
        ],
        "defaultAccountId": "default",
        "projectAccounts": {},
        "chatAccounts": { "own": "work" }
    })
}

fn poll(s: &mut State, snapshot: Value) {
    s.codex_auth_listed(Ok(Some(snapshot)));
}

fn marked(s: &State, id: &str) -> Option<String> {
    s.session.chat.acp.sessions.get(id).and_then(|session| session.last_error.clone()).flatten()
}

#[test]
fn a_list_in_flight_does_not_wake_again_until_it_answers() {
    let mut s = live();
    let before = lists(&s);
    let now = s.now;
    assert_eq!(s.codex_auth_tick(now), None, "the list is in flight, so there is no due time yet");
    assert_eq!(lists(&s), before + 1);
    assert_eq!(s.codex_auth_tick(now + 0.01), None);
    assert_eq!(lists(&s), before + 1, "a second tick does not send another list");
    poll(&mut s, json!({ "accounts": [], "defaultAccountId": "default", "projectAccounts": {} }));
    assert_eq!(s.codex_auth_tick(now + 0.01), Some(now + 4.0));
}

#[test]
fn a_new_link_asks_again_when_the_list_was_lost() {
    let mut s = live();
    s.codex_auth_tick(s.now);
    let sent = lists(&s);
    s.begin();
    s.session.chat.acp.config_to_live_agent.insert(KEY.into(), json!("agent-1"));
    s.codex_auth_tick(s.now);
    assert_eq!(lists(&s), sent + 1, "the lost list is asked again on the new link");
}

#[test]
fn the_poll_rests_while_no_codex_agent_runs() {
    let mut s = configured();
    let before = lists(&s);
    assert_eq!(s.codex_auth_tick(s.now), None);
    assert_eq!(lists(&s), before);
    s.session.chat.acp.config_to_live_agent.insert(KEY.into(), json!("agent-1"));
    s.codex_auth_tick(s.now);
    assert_eq!(lists(&s), before + 1, "a live agent starts the poll at once");
    poll(&mut s, snapshot(true, true));
    s.session.chat.acp.config_to_live_agent.clear();
    assert_eq!(s.codex_auth_tick(s.now + 10.0), None);
    assert_eq!(lists(&s), before + 1);
}

#[test]
fn a_failed_list_backs_off() {
    let mut s = live();
    let now = s.now;
    let fail = || Err(WsError { code: "unsupported".into(), message: "no".into(), details: None });
    s.codex_auth_listed(fail());
    assert_eq!(s.codex_auth_tick(now), Some(now + 8.0));
    s.codex_auth_listed(fail());
    assert_eq!(s.codex_auth_tick(now), Some(now + 16.0));
}

#[test]
fn a_logout_marks_every_chat_on_the_agent() {
    let mut s = connected();
    s.session.chat.acp.config_to_live_agent.insert(KEY.into(), json!("agent-1"));
    s.session.chat.acp.sessions.insert("c1".into(), session("c1", "agent-1"));
    let circles = json!({ "providerCode": "went_in_circles", "times": 5 });
    s.session.chat.acp.sessions.get_mut("c1").expect("c1").last_error_data = Some(Some(circles));
    s.session.chat.acp.sessions.insert("c2".into(), session("c2", "agent-1"));
    poll(&mut s, snapshot(true, true));
    poll(&mut s, snapshot(false, true));
    assert_eq!(marked(&s, "c1").as_deref(), Some(model::acp::codex_auth::SIGNED_OUT));
    assert_eq!(marked(&s, "c2").as_deref(), Some(model::acp::codex_auth::SIGNED_OUT));
    assert_eq!(s.session.chat.acp.sessions["c1"].last_error_data, None, "the chat says that Codex is signed out, and not how the last turn went");
}

#[test]
fn a_login_clears_the_mark_even_with_no_agent_left() {
    let mut s = live();
    s.session.chat.acp.sessions.insert("c1".into(), session("c1", "agent-1"));
    poll(&mut s, snapshot(true, true));
    poll(&mut s, snapshot(false, true));
    assert!(marked(&s, "c1").is_some());
    s.session.chat.acp.config_to_live_agent.clear();
    s.session.chat.acp.sessions.get_mut("c1").expect("c1").status = model::acp::types::SessionStatus::Closed;
    let sent = lists(&s);
    s.codex_auth_tick(s.now + 4.0);
    assert_eq!(lists(&s), sent + 1, "a marked chat keeps the poll going");
    poll(&mut s, snapshot(true, true));
    assert_eq!(marked(&s, "c1"), None);
}

#[test]
fn a_chat_follows_its_own_accounts_login() {
    let mut s = live();
    s.session.chat.acp.config_to_live_agent.insert(format!("{KEY}\0chat\0own"), json!("agent-2"));
    s.session.chat.acp.sessions.insert("c1".into(), session("c1", "agent-1"));
    s.session.chat.acp.sessions.insert("own".into(), session("own", "agent-2"));
    poll(&mut s, snapshot(true, true));
    poll(&mut s, snapshot(true, false));
    assert_eq!(marked(&s, "c1"), None);
    assert_eq!(marked(&s, "own").as_deref(), Some(model::acp::codex_auth::SIGNED_OUT));
}

#[test]
fn an_adopted_agent_is_watched() {
    let mut s = configured();
    let mut chat = session("c1", "host-agent");
    chat.rest.insert("projectId".into(), json!("p-a"));
    chat.rest.insert("cwd".into(), json!("/work"));
    s.session.chat.acp.sessions.insert("c1".into(), chat);
    s.session.chat.acp.agent_status.insert("host-agent".into(), json!("connected"));
    s.session.chat.acp.book.adopted_chats.insert("host-agent".into(), ["c1".to_owned()].into());
    s.session.composer.namespaces.insert("c1".into(), format!("config:{CODEX}"));
    poll(&mut s, snapshot(true, true));
    poll(&mut s, snapshot(false, true));
    assert_eq!(marked(&s, "c1").as_deref(), Some(model::acp::codex_auth::SIGNED_OUT));
}

#[test]
fn a_custom_codex_config_is_left_alone() {
    let mut s = connected();
    s.agents_loaded(Some(json!([{ "id": "mine", "name": "Mine", "command": "npx", "args": ["@agentclientprotocol/codex-acp"] }])));
    s.session.chat.acp.config_to_live_agent.insert("mine\0/work\0project\0p-a".into(), json!("agent-1"));
    s.session.chat.acp.sessions.insert("c1".into(), session("c1", "agent-1"));
    poll(&mut s, snapshot(true, true));
    poll(&mut s, snapshot(false, true));
    assert_eq!(marked(&s, "c1"), None);
}

#[test]
fn the_poll_refreshes_the_account_group() {
    use model::settings::accounts::Provider;
    let mut s = live();
    let group = s.account_group_mut(Provider::Codex);
    group.snapshot = Some(snapshot(false, true));
    group.usage.insert("default".into(), json!({ "accountId": "default", "status": "signed_out", "checkedAt": 1 }));
    s.codex_auth_tick(s.now);
    poll(&mut s, snapshot(true, true));
    let group = s.account_group(Provider::Codex);
    assert_eq!(group.snapshot.as_ref().expect("held")["accounts"][0]["signedIn"], true);
    assert!(!group.usage.contains_key("default"));
    assert!(group.refreshing, "the usage is read again");
}
