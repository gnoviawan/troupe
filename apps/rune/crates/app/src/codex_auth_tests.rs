use client::ws::Command;
use serde_json::json;
use troupe_protocol::ws::WsRequestType;

use crate::tests::connected;

fn lists(s: &crate::State) -> usize {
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

#[test]
fn a_list_in_flight_does_not_wake_again_until_it_answers() {
    let mut s = connected();
    s.agents_loaded(Some(json!([
        { "id": "acp-registry:codex-acp", "name": "Codex", "command": "npx", "args": ["-y", "@agentclientprotocol/codex-acp"] }
    ])));
    let before = lists(&s);
    let now = s.now;
    assert_eq!(
        s.codex_auth_tick(now),
        None,
        "the list is in flight, so there is no due time yet"
    );
    assert_eq!(lists(&s), before + 1);
    assert_eq!(s.codex_auth_tick(now + 0.01), None);
    assert_eq!(
        lists(&s),
        before + 1,
        "a second tick does not send another list"
    );
    s.codex_auth_listed(Ok(Some(
        json!({ "accounts": [], "defaultAccountId": "default", "projectAccounts": {} }),
    )));
    assert_eq!(s.codex_auth_tick(now + 0.01), Some(now + 4.0));
}

#[test]
fn a_new_link_asks_again_when_the_list_was_lost() {
    let mut s = connected();
    s.agents_loaded(Some(json!([
        { "id": "acp-registry:codex-acp", "name": "Codex", "command": "npx", "args": ["-y", "@agentclientprotocol/codex-acp"] }
    ])));
    s.codex_auth_tick(s.now);
    let sent = lists(&s);
    s.begin();
    s.codex_auth_tick(s.now);
    assert_eq!(lists(&s), sent + 1, "the lost list is asked again on the new link");
}

#[test]
fn a_logout_marks_every_chat_on_the_agent() {
    let mut s = connected();
    let key = "acp-registry:codex-acp\u{0}/work\u{0}project\u{0}p-a";
    s.session.chat
        .acp
        .config_to_live_agent
        .insert(key.into(), json!("agent-1"));
    s.session.chat
        .acp
        .sessions
        .insert("c1".into(), session("c1", "agent-1"));
    let circles = json!({ "providerCode": "went_in_circles", "times": 5 });
    s.session.chat.acp.sessions.get_mut("c1").expect("c1").last_error_data = Some(Some(circles));
    s.session.chat
        .acp
        .sessions
        .insert("c2".into(), session("c2", "agent-1"));
    let signed_in = json!({
        "accounts": [{ "id": "default", "signedIn": true }],
        "defaultAccountId": "default",
        "projectAccounts": {}
    });
    s.codex_auth_listed(Ok(Some(signed_in)));
    let signed_out = json!({
        "accounts": [{ "id": "default", "signedIn": false }],
        "defaultAccountId": "default",
        "projectAccounts": {}
    });
    s.codex_auth_listed(Ok(Some(signed_out)));
    let marked = |s: &crate::State, id: &str| {
        s.session.chat
            .acp
            .sessions
            .get(id)
            .and_then(|session| session.last_error.clone())
            .flatten()
    };
    assert_eq!(
        marked(&s, "c1").as_deref(),
        Some(model::acp::codex_auth::SIGNED_OUT)
    );
    assert_eq!(
        marked(&s, "c2").as_deref(),
        Some(model::acp::codex_auth::SIGNED_OUT)
    );
    assert_eq!(s.session.chat.acp.sessions["c1"].last_error_data, None, "the chat says that Codex is signed out, and not how the last turn went");
}
