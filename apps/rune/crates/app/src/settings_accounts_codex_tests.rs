use rune::Runtime;

use super::*;
use crate::agent_auth::cancel::tests::*;
use crate::agent_auth::cancel::{BROWSER, DEVICE_CODE};
use crate::settings_accounts_dialogs::Step;
use crate::tests::{loaded, present, runtime_with, tap};

fn target(id: &str) -> Target {
    Target { provider: Provider::Codex, id: id.into(), name: if id == "default" { "Default" } else { "Work" }.into() }
}

fn state(signed_in: bool) -> State {
    let mut s = loaded();
    with_codex(&mut s);
    s.open_settings(Some(crate::settings_accounts::PAGE));
    let list = json!({ "accounts": [
        { "id": "default", "name": "Default", "builtin": true, "signedIn": signed_in },
        { "id": "work", "name": "Work", "builtin": false, "signedIn": signed_in }
    ], "defaultAccountId": "default", "projectAccounts": {}, "chatAccounts": {}, "autoSwitch": false });
    answer(&mut s, WsRequestType::ListCodexAccounts, Ok(list));
    s
}

fn open(s: State) -> Runtime<State> {
    let mut rt = runtime_with(s, (1280.0, 900.0));
    rt.settle_all();
    rt.frame(0.05);
    rt
}

fn menu(rt: &mut Runtime<State>, id: &str) {
    let id = id.to_owned();
    edit(rt, move |s| s.accounts_ui.menu = Some((Provider::Codex, id)));
    rt.settle_all();
    rt.frame(0.1);
}

fn start(s: &mut State, agent: &str, method: &str) {
    s.accounts_pick_sign_in_method(method.into());
    answer(s, WsRequestType::StartCodexAccountLogin, Ok(spawned(agent, &[BROWSER, DEVICE_CODE])));
}

fn killed(s: &State) -> Vec<Value> {
    calls(s, WsRequestType::KillAgent).into_iter().map(|(_, p)| p["agentId"].clone()).collect()
}

#[test]
fn cancel_stops_the_agent_and_returns_to_the_method_pick() {
    let mut s = state(false);
    s.accounts_sign_in(target("work"));
    start(&mut s, "a1", BROWSER);
    let mut rt = open(s);
    tap(&mut rt, "cancel");
    assert!(present(&rt, "method-chat-gpt"));
    let s = &mut rt.state;
    assert_eq!(killed(s), [json!("a1")]);
    answer(s, WsRequestType::AuthenticateAgent, Err(refused("AUTHENTICATE_FAILED", "agent thread dropped the reply")));
    assert_eq!(s.accounts_ui.sign_in, Some(AgentSignIn::new(target("work"))));
    assert!(toasts(s).is_empty(), "{:?}", toasts(s));
    tap(&mut rt, "cancel");
    assert!(rt.state.accounts_ui.sign_in.is_none(), "a second Cancel closes");
}

#[test]
fn an_agent_that_starts_after_cancel_is_stopped() {
    let mut s = state(false);
    s.accounts_sign_in(target("work"));
    s.accounts_pick_sign_in_method(BROWSER.into());
    s.accounts_close_sign_in();
    answer(&mut s, WsRequestType::StartCodexAccountLogin, Ok(spawned("late", &[BROWSER])));
    assert_eq!(killed(&s), [json!("late")]);
    assert!(calls(&s, WsRequestType::AuthenticateAgent).is_empty());

    s.accounts_pick_sign_in_method(BROWSER.into());
    s.accounts_close_sign_in();
    answer(&mut s, WsRequestType::StartCodexAccountLogin, Err(refused("x", "late failure")));
    assert_eq!(s.accounts_ui.sign_in, Some(AgentSignIn::new(target("work"))));
}

#[test]
fn cancel_in_the_add_flow_returns_to_the_method_pick() {
    let mut s = state(false);
    s.accounts_open_add(Provider::Codex);
    s.accounts_ui.add.as_mut().unwrap().account = Some(target("work"));
    s.accounts_start_sign_in();
    start(&mut s, "a1", DEVICE_CODE);
    prompt(&mut s, "agent_sign_in_request", json!({ "agentId": "a1", "requestId": "r", "url": "https://auth.example/d", "message": "Code: ABCD-1234" }));
    s.agent_auth_dismiss("a1".into());
    answer(&mut s, WsRequestType::AuthenticateAgent, Err(refused("AUTHENTICATE_FAILED", "Sign-in did not complete")));
    assert_eq!(s.accounts_ui.add.as_ref().unwrap().step, Step::AgentSigning(AgentSignIn::new(target("work"))));
    assert_eq!(killed(&s), [json!("a1")]);
    assert!(toasts(&s).is_empty());
}

#[test]
fn the_method_order_follows_the_host_and_a_missing_method_falls_back() {
    let mut s = state(false);
    let first = |s: &State| ordered_methods(s, Provider::Codex)[0].0;
    assert_eq!(first(&s), DEVICE_CODE);
    assert_eq!(ordered_methods(&s, Provider::Antigravity), sign_in_methods(Provider::Antigravity));
    local(&mut s);
    assert_eq!(first(&s), BROWSER);

    s.accounts_sign_in(target("work"));
    s.accounts_pick_sign_in_method(BROWSER.into());
    answer(&mut s, WsRequestType::StartCodexAccountLogin, Ok(spawned("a1", &["api-key", DEVICE_CODE])));
    assert_eq!(last(&s, WsRequestType::AuthenticateAgent).1["methodId"], DEVICE_CODE);
    assert_eq!(s.accounts_ui.sign_in.as_ref().unwrap().method.as_deref(), Some(DEVICE_CODE));
}

#[test]
fn sign_in_again_asks_then_signs_out_before_it_signs_in() {
    let mut rt = open(state(true));
    menu(&mut rt, "work");
    assert!(!says(&rt, "Sign out"), "only the built-in account signs out");
    tap_words(&mut rt, "Sign in again");
    assert!(present(&rt, "codex-sign-in-again-dialog"));
    tap(&mut rt, "cancel");
    assert!(rt.state.accounts_ui.sign_in.is_none());

    menu(&mut rt, "work");
    tap_words(&mut rt, "Sign in again");
    tap(&mut rt, "confirm");
    let s = &mut rt.state;
    assert!(calls(s, WsRequestType::StartCodexAccountLogin).is_empty(), "nothing happens before a pick");
    start(s, "a1", DEVICE_CODE);
    assert!(calls(s, WsRequestType::AuthenticateAgent).is_empty());
    assert_eq!(answer(s, WsRequestType::LogoutAgent, Ok(json!({}))), json!({ "agentId": "a1" }));
    assert_eq!(last(s, WsRequestType::AuthenticateAgent).1, json!({ "agentId": "a1", "methodId": DEVICE_CODE }));

    // Signed out already: the next try only signs in.
    s.accounts_close_sign_in();
    start(s, "a2", DEVICE_CODE);
    assert_eq!(calls(s, WsRequestType::LogoutAgent).len(), 1);
    answer(s, WsRequestType::AuthenticateAgent, Ok(json!({})));
    assert!(s.accounts_ui.sign_in.is_none());
}

#[test]
fn a_failed_sign_out_stops_the_new_sign_in() {
    let mut s = state(true);
    s.accounts_menu_sign_in(target("work"), Readiness::Ready);
    s.codex_confirmed();
    start(&mut s, "a1", BROWSER);
    answer(&mut s, WsRequestType::LogoutAgent, Err(refused("LOGOUT_FAILED", "nope")));
    assert_eq!(s.accounts_ui.sign_in.as_ref().unwrap().error.as_deref(), Some("nope"));
    assert!(calls(&s, WsRequestType::AuthenticateAgent).is_empty());
    assert!(toasts(&s).is_empty());
    assert_eq!(killed(&s), [json!("a1")]);

    // A plain sign-in afterwards does not sign out.
    s.accounts_sign_in(target("work"));
    start(&mut s, "a2", BROWSER);
    assert_eq!(calls(&s, WsRequestType::LogoutAgent).len(), 1);
}

#[test]
fn the_built_in_account_signs_out_after_a_confirm() {
    let mut rt = open(state(true));
    menu(&mut rt, "default");
    tap_words(&mut rt, "Sign out");
    assert!(present(&rt, "codex-sign-out-dialog"));
    assert!(calls(&rt.state, WsRequestType::StartCodexAccountLogin).is_empty());
    tap(&mut rt, "confirm");
    assert!(says(&rt, "Signing out…"));
    let s = &mut rt.state;
    let lists = calls(s, WsRequestType::ListCodexAccounts).len();
    assert_eq!(answer(s, WsRequestType::StartCodexAccountLogin, Ok(spawned("a1", &[BROWSER])))["accountId"], "default");
    answer(s, WsRequestType::LogoutAgent, Ok(json!({})));
    assert_eq!(killed(s), [json!("a1")]);
    assert_eq!(toasts(s), ["Default is signed out"]);
    assert_eq!(calls(s, WsRequestType::ListCodexAccounts).len(), lists + 1);
    assert!(calls(s, WsRequestType::AuthenticateAgent).is_empty());
}

#[test]
fn a_failed_sign_out_says_why_and_stops_the_agent() {
    let mut s = state(true);
    let ask = |s: &mut State| {
        s.accounts_ui.codex.confirm = Some(Confirm { target: target("default"), again: false, busy: false, agent: None });
        s.codex_confirmed();
    };
    ask(&mut s);
    answer(&mut s, WsRequestType::StartCodexAccountLogin, Ok(spawned("a1", &[BROWSER])));
    answer(&mut s, WsRequestType::LogoutAgent, Err(refused("LOGOUT_FAILED", "nope")));
    assert_eq!(toasts(&s), ["Could not sign out of Default"]);
    ask(&mut s);
    answer(&mut s, WsRequestType::StartCodexAccountLogin, Ok(json!({ "agentId": "a2", "capabilities": {} })));
    assert_eq!(killed(&s), [json!("a1"), json!("a2")]);
    assert!(s.accounts_ui.codex.confirm.is_none());
}

#[test]
fn a_signed_out_account_signs_in_without_a_question() {
    let mut rt = open(state(false));
    menu(&mut rt, "default");
    assert!(!says(&rt, "Sign out"));
    tap_words(&mut rt, "Sign in");
    assert_eq!(rt.state.accounts_ui.sign_in, Some(AgentSignIn::new(target("default"))));
}
