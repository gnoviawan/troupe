//! The Codex limit dock at work: credits that cover a full window, the reset a quota error
//! names, and dismissing a notice that only a usage read raised.

use model::settings::accounts::Provider;
use rune::Runtime;
use serde_json::{Value, json};
use troupe_protocol::ws::WsRequestType;

use crate::State;
use crate::composer_accounts_tests::{calls, claude_chat, claude_snapshot, settle};
use crate::tests::{present, tap};

const CHAT: &str = "chat-1";
const DOCK: &str = "limit-codex-chat-1";
const SOON: &str = "2099-01-01T00:00:00Z";
const SOON_S: f64 = 4_070_908_800.0;
const LATER: &str = "2099-01-02T00:00:00Z";

/// The Claude test chat run as a Codex chat. `alone`: no other Account is signed in.
fn codex_chat(alone: bool) -> Runtime<State> {
    let mut rt = claude_chat();
    let mut snapshot = claude_snapshot(json!({}), json!({}));
    if alone {
        snapshot["accounts"][1]["signedIn"] = json!(false);
    }
    rt.update_if(|s, _| {
        s.session.composer.namespaces.insert(CHAT.into(), "config:acp-registry:codex-acp".into());
        s.account_group_mut(Provider::Codex).snapshot = Some(snapshot.clone());
        true
    });
    settle(&mut rt);
    rt
}

fn read(session: u32, weekly: u32, at: u32) -> Value {
    json!({ "accountId": "personal", "status": "ok", "planType": "plus", "checkedAt": at, "message": null, "windows": [
        { "kind": "session", "meterId": "primary", "percent": session, "resetsAt": SOON, "windowDurationMins": 300 },
        { "kind": "weekly", "meterId": "secondary", "percent": weekly, "resetsAt": LATER, "windowDurationMins": 10_080 },
    ] })
}

fn push(rt: &mut Runtime<State>, usage: Value) {
    rt.update_if(|s, _| {
        s.codex_usage_pushed(json!({ "usage": usage.clone() }));
        true
    });
    settle(rt);
}

/// As the host sends it, in the log of the chat.
fn deliver(s: &mut State, payload: Value) {
    s.chat_event(troupe_protocol::ws::WsEvent { sid: Some(CHAT.into()), seq: 0, kind: troupe_protocol::ws::WsEventType::AgentError, payload });
}

fn refuse(rt: &mut Runtime<State>, data: Value) {
    rt.update_if(|s, _| {
        let event = json!({ "agentId": "agent-1", "sessionId": CHAT, "message": "You've hit your usage limit.", "code": -32003,
            "data": data, "providerCode": "provider_quota_exceeded" });
        deliver(s, event);
        true
    });
    settle(rt);
}

fn shows(rt: &Runtime<State>, words: &str) -> bool {
    rt.elements().into_iter().filter(|e| !e.exiting).filter_map(|e| e.text).any(|t| t.contains(words))
}

fn shown_reset(rt: &Runtime<State>) -> Option<f64> {
    rt.state.limit_ctx(CHAT).and_then(|c| c.limit.resets_at)
}

#[test]
fn credits_keep_a_full_window_from_blocking_the_chat() {
    let mut rt = codex_chat(false);
    let mut paid = read(100, 40, 1);
    paid["poolState"] = json!("exhausted");
    paid["credits"] = json!({ "state": "available", "unlimited": false, "balance": 12.5 });
    push(&mut rt, paid.clone());
    assert!(!rt.state.at_usage_limit(CHAT));
    assert!(shows(&rt, "Personal has used 100% of its 5-hour limit."));
    assert!(shows(&rt, "Credits cover more use."));
    paid["checkedAt"] = json!(2);
    paid["credits"]["state"] = json!("exhausted");
    push(&mut rt, paid);
    assert!(rt.state.at_usage_limit(CHAT));
    assert!(shows(&rt, "Personal reached its 5-hour limit."));
}

#[test]
fn a_notice_from_a_usage_read_can_be_dismissed_until_a_turn_is_refused() {
    let mut rt = codex_chat(false);
    push(&mut rt, read(100, 40, 1));
    assert!(rt.state.at_usage_limit(CHAT));
    tap(&mut rt, &format!("{DOCK}-dismiss"));
    settle(&mut rt);
    assert!(!present(&rt, DOCK));
    assert!(!rt.state.at_usage_limit(CHAT));
    push(&mut rt, read(100, 45, 2));
    assert!(!present(&rt, DOCK), "the same window stays dismissed");

    refuse(&mut rt, json!({ "errorKind": "quota_exhausted" }));
    assert!(rt.state.at_usage_limit(CHAT), "a refused turn shows the notice again");
    assert!(present(&rt, DOCK));
    assert!(!present(&rt, &format!("{DOCK}-dismiss")), "a refused turn cannot be dismissed");
    rt.update_if(|s, _| {
        s.limit_act(CHAT, ui::composer::limit_dock::LimitAct::Dismiss);
        true
    });
    assert!(rt.state.at_usage_limit(CHAT));
}

#[test]
fn two_full_windows_continue_at_the_later_reset() {
    let mut rt = codex_chat(true);
    push(&mut rt, read(100, 100, 1));
    assert!(shows(&rt, "Personal reached its weekly limit."));
    tap(&mut rt, &format!("{DOCK}-resume"));
    settle(&mut rt);
    let (_, set) = calls(&rt.state, WsRequestType::SetCodexResume).pop().expect("the continue goes to the host");
    assert_eq!(set["at"].as_u64(), Some(4_070_995_200_000));
    assert!(!present(&rt, &format!("{DOCK}-dismiss")), "a scheduled continue stays in view");
}

#[test]
fn the_reset_of_a_quota_error_wins_over_the_usage_read() {
    let mut rt = codex_chat(true);
    push(&mut rt, read(100, 100, 1));
    refuse(&mut rt, json!({ "errorKind": "quota_exhausted", "poolId": "codex", "meterId": "primary", "resetsAt": "2099-01-01T01:00:00.000Z" }));
    assert_eq!(shown_reset(&rt), Some(SOON_S + 3600.0));
    assert!(shows(&rt, "Personal reached its 5-hour limit."));
}

#[test]
fn the_log_of_a_codex_chat_gives_the_code_of_a_failed_turn() {
    let failure = |agent: &str| json!({ "agentId": agent, "sessionId": CHAT, "message": "Please log in", "code": -32000 });
    let code = |s: &State| s.session.chat.acp.sessions[CHAT].last_error_code.flatten();
    let mut rt = codex_chat(true);
    rt.update_if(|s, _| {
        deliver(s, failure("an-older-agent"));
        assert_eq!(code(s), None);
        s.session.chat.acp.begin_log_fold(CHAT);
        deliver(s, failure("agent-1"));
        assert_eq!(code(s), None, "an old turn's failure stays in the past");
        true
    });
    let mut rt = codex_chat(true);
    rt.update_if(|s, _| {
        deliver(s, failure("agent-1"));
        assert_eq!(code(s), Some(-32000.0));
        true
    });
    let mut rt = claude_chat();
    rt.update_if(|s, _| {
        deliver(s, failure("agent-1"));
        assert_eq!(code(s), None, "other agents keep their behavior");
        true
    });
}

#[test]
fn a_logout_leaves_the_sign_in_of_the_chat_in_view() {
    let mut rt = codex_chat(true);
    rt.update_if(|s, _| {
        s.agents_loaded(Some(json!([{ "id": "acp-registry:codex-acp", "name": "Codex", "command": "codex-acp" }])));
        s.session.chat.acp.config_to_live_agent.clear();
        s.session.chat.acp.config_to_live_agent.insert("acp-registry:codex-acp\u{0}/w/alpha\u{0}project\u{0}p-a".into(), json!("agent-1"));
        let mut list = claude_snapshot(json!({}), json!({}));
        list["accounts"][1]["signedIn"] = json!(false);
        s.codex_auth_listed(Ok(Some(list.clone())));
        list["accounts"][0]["signedIn"] = json!(false);
        s.codex_auth_listed(Ok(Some(list)));
        assert!(s.chat_offers_sign_in(CHAT));
        assert!(s.session.workspace.launcher_pane().is_none());
        true
    });
}
