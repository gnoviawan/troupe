use client::ws::Output;
use rune::Runtime;
use ui::composer::selector::SelectorAct;

use super::*;
use crate::agent_auth::cancel::DEVICE_CODE;
use crate::agent_auth::cancel::tests::*;
use crate::tests::{loaded, present, runtime_with, showing_alpha, tap};

const REFUSAL: &str = "The Codex account \"Work\" is not signed in. Sign in to it in Settings → Accounts, then retry.";

fn list(chats: Value) -> Value {
    json!({ "accounts": [
        { "id": "default", "name": "Default", "builtin": true, "signedIn": true },
        { "id": "work", "name": "Work", "builtin": false, "signedIn": false },
        { "id": "own", "name": "Own", "builtin": false, "signedIn": true }
    ], "defaultAccountId": "default", "projectAccounts": { "p-a": "work" }, "chatAccounts": chats, "autoSwitch": false })
}

fn open_for(s: &State) -> Option<&str> {
    s.accounts_ui.sign_in.as_ref().map(|sign| sign.target.id.as_str())
}

fn sign_in(s: &mut State) {
    s.accounts_pick_sign_in_method(DEVICE_CODE.into());
    answer(s, WsRequestType::StartCodexAccountLogin, Ok(spawned("login", &[DEVICE_CODE])));
    answer(s, WsRequestType::AuthenticateAgent, Ok(json!({})));
}

fn refuse(s: &mut State, host: &Host) {
    s.selector_setup_prepare(host, CODEX, true);
    s.flush_chat();
    answer(s, WsRequestType::SpawnAgent, Err(refused("codex_account_signed_out", REFUSAL)));
}

fn launcher() -> (State, Host) {
    let mut s = loaded();
    with_codex(&mut s);
    s.open_new_chat(None, None, "test");
    let host = Host::Launcher("p-a".into());
    refuse(&mut s, &host);
    s.selector_act_plain(&host, SelectorAct::Open(true));
    s.selector_act_plain(&host, SelectorAct::OpenSetup(CODEX.into()));
    (s, host)
}

fn settled(s: State) -> Runtime<State> {
    let mut rt = runtime_with(s, (1280.0, 800.0));
    rt.settle_all();
    rt.frame(0.1);
    rt
}

#[test]
fn the_picker_signs_in_to_the_refused_account_and_prepares_again() {
    let (s, host) = launcher();
    let mut rt = settled(s);
    assert!(present(&rt, &format!("{}-setup-auth-retry", host.key())), "Try again stays");
    tap(&mut rt, &format!("{}-setup-auth-troupe-account", host.key()));
    edit(&mut rt, |s| {
        answer(s, WsRequestType::ListCodexAccounts, Ok(list(json!({}))));
    });
    assert_eq!(open_for(&rt.state), Some("work"));
    assert!(present(&rt, "method-chat-gpt-device-code"), "the dialog shows over the workspace");
    let s = &mut rt.state;
    let spawns = calls(s, WsRequestType::SpawnAgent).len();
    sign_in(s);
    assert_eq!(calls(s, WsRequestType::SpawnAgent).len(), spawns + 1);
    assert_eq!(last(s, WsRequestType::SpawnAgent).1["projectId"], "p-a");
    assert!(s.accounts_ui.codex.recovery.is_none());
}

#[test]
fn closing_the_dialog_prepares_nothing() {
    let (mut s, host) = launcher();
    s.account_group_mut(Provider::Codex).snapshot = Some(list(json!({})));
    s.recover_setup_sign_in(&host, CODEX);
    s.accounts_close_sign_in();
    let spawns = calls(&s, WsRequestType::SpawnAgent).len();
    s.accounts_sign_in(Target { provider: Provider::Codex, id: "work".into(), name: "Work".into() });
    sign_in(&mut s);
    assert_eq!(calls(&s, WsRequestType::SpawnAgent).len(), spawns);
}

#[test]
fn an_unreadable_list_says_so() {
    let (mut s, host) = launcher();
    s.recover_setup_sign_in(&host, CODEX);
    answer(&mut s, WsRequestType::ListCodexAccounts, Err(refused("x", "down")));
    assert_eq!(open_for(&s), None);
    assert!(toasts(&s).contains(&"Could not open the sign-in".to_owned()));
}

#[test]
fn a_fixed_codex_home_offers_no_account_sign_in() {
    let (mut s, host) = launcher();
    assert!(s.setup_offers_account_sign_in(&host, CODEX));
    s.agents_loaded(Some(json!([{ "id": CODEX, "name": "Codex", "command": "codex-acp", "args": [], "env": { "CODEX_HOME": "/srv/codex" } }])));
    assert!(!s.setup_offers_account_sign_in(&host, CODEX));
}

fn chat(config: &str, error: &str, chats: Value) -> Runtime<State> {
    let mut s = showing_alpha();
    s.apply(Output::Reply { call: 8, result: Ok(None) });
    s.apply(Output::Reply { call: 9, result: Ok(None) });
    with_codex(&mut s);
    s.account_group_mut(Provider::Codex).snapshot = Some(list(chats));
    s.install_new_chat("chat-1", "agent-1");
    s.session.composer.namespaces.insert("chat-1".into(), format!("config:{config}"));
    s.session.workspace.step(model::workspace::Event::AddAgentChatTab("chat-1".into(), None));
    let asked = json!({ "_onUserPrompt": [{ "agentId": "agent-1", "sessionId": "chat-1", "turnId": "t1", "content": [{ "type": "text", "text": "hello" }] }, 2] });
    s.acp_step(serde_json::from_value(asked).unwrap());
    let session = s.session.chat.acp.sessions.get_mut("chat-1").unwrap();
    session.rest.insert("projectId".into(), json!("p-a"));
    session.rest.insert("cwd".into(), json!("/w/alpha"));
    session.last_error = Some(Some(error.into()));
    session.active_turn = false;
    session.open_turn_id = None;
    settled(s)
}

#[test]
fn a_failed_turn_signs_in_to_the_chats_own_account_and_reopens_the_chat() {
    let mut rt = chat(CODEX, "Authentication required", json!({ "chat-1": "own" }));
    assert!(present(&rt, "chat-error-chat-1-retry"), "Retry stays");
    tap(&mut rt, "chat-error-chat-1-sign-in");
    assert_eq!(open_for(&rt.state), Some("own"));
    assert!(present(&rt, "method-chat-gpt-device-code"));
    let s = &mut rt.state;
    sign_in(s);
    assert!(s.session.chat.acp.is_reloading("chat-1"));
    assert!(calls(s, WsRequestType::KillAgent).iter().any(|(_, p)| p["agentId"] == "agent-1"));
    assert!(calls(s, WsRequestType::SendPrompt).is_empty(), "the prompt is not sent again");
}

#[test]
fn other_errors_and_other_agents_keep_only_retry() {
    for (config, error) in [(CODEX, "Internal error"), ("other", "Authentication required")] {
        let rt = chat(config, error, json!({}));
        assert!(present(&rt, "chat-error-chat-1-retry"));
        assert!(!present(&rt, "chat-error-chat-1-sign-in"));
    }
}

#[test]
fn a_stopped_chat_signs_in_and_resumes() {
    for error in [format!("Resume failed: {REFUSAL}"), crate::chat_lifecycle::CODEX_SIGNED_OUT.to_owned()] {
        let mut rt = chat(CODEX, &error, json!({}));
        edit(&mut rt, |s| {
            s.session.chat.loaded.insert("chat-1".into());
            s.session.chat.acp.sessions.get_mut("chat-1").unwrap().status = SessionStatus::Closed;
        });
        assert!(says(&rt, "Sign in"), "{error}");
        tap(&mut rt, "chat-stopped-chat-1-action");
        let s = &mut rt.state;
        assert_eq!(open_for(s), Some("work"));
        sign_in(s);
        assert!(s.session.chat.lifecycle_resume_for_test("chat-1").is_some(), "{error}");
    }
}

#[test]
fn the_picker_of_a_chat_takes_the_account_the_refusal_names() {
    let mut rt = chat(CODEX, "x", json!({ "chat-1": "own" }));
    let s = &mut rt.state;
    let host = Host::Chat("chat-1".into());
    s.session.composer.launched.insert("chat-1".into(), crate::composer::Launched { project_id: "p-a".into(), cwd: "/w/alpha".into() });
    refuse(s, &host);
    s.recover_setup_sign_in(&host, CODEX);
    assert_eq!(open_for(s), Some("work"));

    let recovery = Recovery { then: Then::Prepare { host, config_id: CODEX.into() }, project: "p-a".into(), chat: Some("chat-1".into()), named: None, target: None };
    assert_eq!(resolve(&list(json!({ "chat-1": "own" })), &recovery).unwrap().id, "own");
}

#[test]
fn auth_failures_are_told_from_other_errors() {
    for error in [
        "Authentication required",
        "Error: ACP_AUTH_REQUIRED: workspace routing discovery unauthorized (401)",
        "This agent requires sign-in. Start a new chat for this agent to choose a sign-in method, then retry.",
        "Your access token could not be refreshed because your refresh token was already used. Please log out and sign in again.",
        REFUSAL,
    ] {
        assert!(is_auth_failure(error, None), "{error}");
    }
    for error in ["Internal error", "unknown author", "Signed in to the agent again. Select Retry to send your message.", "The provider rejected the request. (unauthorized)", "The Codex profile set by CODEX_HOME in the project environment is not signed in."] {
        assert!(!is_auth_failure(error, Some(-32603.0)), "{error}");
    }
    assert!(is_auth_failure("whatever", Some(AUTH_REQUIRED)));
}

#[test]
fn a_launch_refused_for_a_signed_out_account_starts_again() {
    let mut s = loaded();
    with_codex(&mut s);
    s.account_group_mut(Provider::Codex).snapshot = Some(list(json!({})));
    let failed = json!({ "sessionId": "launch-1", "configId": CODEX, "cwd": "/w/alpha", "projectId": "p-a",
        "displayBlocks": [{ "type": "text", "text": "hello" }], "message": REFUSAL, "code": "codex_account_signed_out" });
    s.acp_step(model::acp::Event::FailChatLaunch(serde_json::from_value(failed).unwrap()));
    assert!(s.recover_chat_sign_in("launch-1"));
    assert_eq!(open_for(&s), Some("work"));
    sign_in(&mut s);
    assert_eq!(last(&s, WsRequestType::SpawnAgent).1["config"]["configId"], CODEX);
}
