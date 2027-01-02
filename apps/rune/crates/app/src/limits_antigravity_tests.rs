//! The Antigravity usage readings the client takes from the host.

use client::ws::Output;
use model::settings::accounts::{Provider, meters};
use serde_json::{Value, json};
use troupe_protocol::ws::{WsError, WsRequestType};

use crate::State;
use crate::composer_accounts_tests::{calls, claude_snapshot};
use crate::settings_accounts::AccountsCall;
use crate::sync::Pending;

const AGY: Provider = Provider::Antigravity;

fn state() -> State {
    let mut s = crate::tests::loaded();
    for p in Provider::ALL {
        s.account_group_mut(p).snapshot = Some(claude_snapshot(json!({}), json!({})));
    }
    s
}

fn checked(id: &str, at: u64) -> Value {
    json!({ "accountId": id, "status": "ok", "planType": "Google AI Pro", "checkedAt": at, "message": null,
        "windows": [{ "kind": "model", "label": "Gemini Models · Weekly Limit Remaining", "modelId": "g", "percent": 9.0, "resetsAt": null }] })
}

fn unchecked(id: &str) -> Value {
    json!({ "accountId": id, "status": "not_checked", "planType": null, "windows": [], "checkedAt": 0, "message": null })
}

fn ask(s: &mut State) -> u64 {
    s.accounts_usage(AGY, true);
    calls(s, WsRequestType::ListAntigravityUsage).pop().expect("a usage read").0
}

fn reply(s: &mut State, call: u64, reply: Value) {
    s.apply(Output::Reply { call, result: Ok(Some(reply)) });
}

fn list(s: &mut State, call: u64, reads: &[Value]) {
    reply(s, call, json!({ "usage": reads }));
}

fn start_check(s: &mut State, id: &str) -> u64 {
    s.account_group_mut(AGY).checking.insert(id.into());
    s.command(WsRequestType::CheckAntigravityUsage, json!({ "accountId": id }), Pending::Accounts(AccountsCall::CheckUsage(id.into())));
    calls(s, WsRequestType::CheckAntigravityUsage).pop().expect("a check").0
}

fn check(s: &mut State, id: &str, at: u64) {
    let call = start_check(s, id);
    reply(s, call, json!({ "usage": checked(id, at) }));
}

fn status(s: &State, p: Provider, id: &str) -> String {
    s.account_group(p).usage[id]["status"].as_str().unwrap_or_default().to_owned()
}

#[test]
fn a_reading_the_host_dropped_goes_here_too() {
    let mut s = state();
    check(&mut s, "personal", 100);
    let call = ask(&mut s);
    list(&mut s, call, &[unchecked("personal")]);
    assert_eq!(s.account_group(AGY).usage["personal"], unchecked("personal"));
}

#[test]
fn a_check_that_finished_after_the_list_was_asked_for_stays() {
    let mut s = state();
    check(&mut s, "work", 50);
    let (first, second) = (ask(&mut s), ask(&mut s));
    check(&mut s, "personal", 100);
    let later = ask(&mut s);
    let reads = [unchecked("personal"), unchecked("work")];
    list(&mut s, second, &reads);
    assert_eq!(status(&s, AGY, "personal"), "ok");
    assert_eq!(status(&s, AGY, "work"), "not_checked", "another account's reading goes");
    list(&mut s, first, &reads);
    assert_eq!(status(&s, AGY, "personal"), "ok", "every earlier list is older");
    list(&mut s, later, &reads);
    assert_eq!(status(&s, AGY, "personal"), "not_checked", "a list asked for after the check is current");
}

#[test]
fn a_failed_earlier_list_does_not_hold_back_a_later_one() {
    let mut s = state();
    let first = ask(&mut s);
    check(&mut s, "personal", 100);
    let error = WsError { code: "INTERNAL".into(), message: "x".into(), details: None };
    s.apply(Output::Reply { call: first, result: Err(error) });
    let later = ask(&mut s);
    list(&mut s, later, &[unchecked("personal")]);
    assert_eq!(status(&s, AGY, "personal"), "not_checked");
}

#[test]
fn a_running_check_keeps_the_reading_held() {
    let mut s = state();
    check(&mut s, "personal", 100);
    let running = start_check(&mut s, "personal");
    let call = ask(&mut s);
    list(&mut s, call, &[unchecked("personal")]);
    assert_eq!(status(&s, AGY, "personal"), "ok");
    reply(&mut s, running, json!({ "usage": checked("personal", 200) }));
    assert_eq!(s.account_group(AGY).usage["personal"]["checkedAt"], json!(200));
}

#[test]
fn an_older_checked_reading_still_does_not_replace_a_newer_one() {
    let mut s = state();
    check(&mut s, "personal", 200);
    let call = ask(&mut s);
    list(&mut s, call, &[checked("personal", 100)]);
    assert_eq!(s.account_group(AGY).usage["personal"]["checkedAt"], json!(200));
}

#[test]
fn claude_and_codex_keep_the_newer_reading() {
    let mut s = state();
    for (p, kind) in [(Provider::Claude, WsRequestType::ListClaudeUsage), (Provider::Codex, WsRequestType::ListCodexUsage)] {
        for read in [checked("personal", 100), unchecked("personal")] {
            s.accounts_usage(p, true);
            let call = calls(&s, kind).pop().expect("a usage read").0;
            list(&mut s, call, &[read]);
        }
        assert_eq!(s.account_group(p).usage["personal"], checked("personal", 100), "{p:?} keeps what the host sent");
    }
}

#[test]
fn listed_and_checked_meters_read_as_usage() {
    let mut s = state();
    check(&mut s, "personal", 100);
    let call = ask(&mut s);
    list(&mut s, call, &[checked("personal", 100), checked("work", 100)]);
    for id in ["personal", "work"] {
        let held = &s.account_group(AGY).usage[id];
        assert_eq!(held["windows"][0]["label"], "Gemini Models · Weekly Limit");
        assert_eq!(meters(AGY, Some(held))[0].label, "Used: Gemini Models · Weekly Limit");
    }
}
