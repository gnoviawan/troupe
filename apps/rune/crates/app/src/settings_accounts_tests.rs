use client::ws::{Command, Output};
use rune::{Runtime, TextEdit};
use serde_json::{Value, json};
use troupe_protocol::ws::{WsError, WsRequestType, WsWatchName};

use super::PAGE;
use crate::State;
use crate::tests::{connected, present, runtime_at, runtime_with, tap};

fn edit(rt: &mut Runtime<State>, f: impl FnOnce(&mut State)) {
    rt.update_if(move |s, _| {
        f(s);
        true
    });
    rt.frame(0.016);
    rt.frame(0.032);
}

fn calls(rt: &Runtime<State>, want: WsRequestType) -> Vec<(u64, Value)> {
    rt.state
        .session.sync
        .sent
        .iter()
        .filter_map(|c| match c {
            Command::Call {
                call,
                kind,
                payload,
                ..
            } if *kind == want => Some((*call, payload.clone())),
            _ => None,
        })
        .collect()
}

fn last(rt: &Runtime<State>, want: WsRequestType) -> (u64, Value) {
    calls(rt, want)
        .pop()
        .unwrap_or_else(|| panic!("no {want:?} call"))
}

fn reply(rt: &mut Runtime<State>, call: u64, result: Result<Value, WsError>) {
    edit(rt, move |s| {
        s.apply(Output::Reply {
            call,
            result: result.map(Some),
        })
    });
}

fn refused(message: &str) -> WsError {
    WsError {
        code: "INTERNAL".into(),
        message: message.into(),
        details: None,
    }
}

fn claude() -> Value {
    json!({ "accounts": [
        { "id": "default", "name": "Default", "builtin": true, "signedIn": true },
        { "id": "work", "name": "Work", "builtin": false, "signedIn": true }
    ], "defaultAccountId": "default", "projectAccounts": { "p-a": "work" }, "chatAccounts": {}, "autoSwitch": false })
}

fn usage() -> Value {
    json!({ "usage": [
        { "accountId": "default", "status": "ok", "subscriptionType": "max", "checkedAt": 1.0, "message": null, "windows": [
            { "kind": "session", "group": "session", "scope": null, "percent": 30.0, "resetsAt": null, "severity": null },
            { "kind": "weekly_all", "group": "weekly", "scope": null, "percent": 12.0, "resetsAt": null, "severity": null }
        ] },
        { "accountId": "work", "status": "signed_out", "subscriptionType": null, "checkedAt": 1.0, "message": null, "windows": [] }
    ] })
}

/// The Accounts page with Claude's list and usage answered and the other two groups empty.
fn opened() -> Runtime<State> {
    let mut rt = runtime_at((1280.0, 800.0));
    edit(&mut rt, |s| s.open_settings(Some(PAGE)));
    let (list, _) = last(&rt, WsRequestType::ListClaudeAccounts);
    reply(&mut rt, list, Ok(claude()));
    let (read, payload) = last(&rt, WsRequestType::ListClaudeUsage);
    assert_eq!(payload, json!({ "force": false }));
    reply(&mut rt, read, Ok(usage()));
    for kind in [
        WsRequestType::ListCodexAccounts,
        WsRequestType::ListAntigravityAccounts,
    ] {
        let (call, _) = last(&rt, kind);
        reply(
            &mut rt,
            call,
            Ok(
                json!({ "accounts": [{ "id": "default", "name": "Default", "builtin": true, "signedIn": null }], "defaultAccountId": "default", "projectAccounts": {}, "chatAccounts": {}, "autoSwitch": false }),
            ),
        );
    }
    rt
}

#[test]
fn every_provider_shows_its_accounts_usage_and_switching() {
    let rt = opened();
    for key in [
        "claude-accounts",
        "codex-accounts",
        "antigravity-accounts",
        "claude-account-default",
        "claude-account-work",
        "main-meter",
        "claude-auto-switch",
        "codex-second-account-hint",
        "per-project-note",
    ] {
        assert!(present(&rt, key), "the page shows {key}");
    }
    assert!(
        !present(&rt, "default-pill"),
        "the built-in Default does not say Default twice"
    );
    let mut work = claude()["accounts"][1].clone();
    work["signedIn"] = json!(false);
    let (tone, meta) = model::settings::accounts::claude_status(
        &work,
        Some(&usage()["usage"][1]),
        false,
        1,
    );
    assert_eq!(
        (tone, meta.as_str()),
        (
            model::settings::accounts::AccountTone::SignedOut,
            "signed out"
        )
    );
}

#[test]
fn automatic_switching_asks_first_and_only_then_saves() {
    let mut rt = opened();
    tap(&mut rt, "auto-switch");
    assert_eq!(
        rt.state.accounts_ui.risk,
        Some(model::settings::accounts::Provider::Claude)
    );
    assert!(present(&rt, "risk-confirm"));
    assert!(
        calls(&rt, WsRequestType::SetClaudeAutoSwitch).is_empty(),
        "nothing is saved before the warning is accepted"
    );
    tap(&mut rt, "risk-cancel");
    assert!(calls(&rt, WsRequestType::SetClaudeAutoSwitch).is_empty());
    tap(&mut rt, "auto-switch");
    tap(&mut rt, "risk-confirm");
    let (call, payload) = last(&rt, WsRequestType::SetClaudeAutoSwitch);
    assert_eq!(payload, json!({ "enabled": true }));
    reply(&mut rt, call, Ok(json!({})));
    assert_eq!(
        calls(&rt, WsRequestType::ListClaudeAccounts).len(),
        2,
        "the list is read again after the change"
    );
}

#[test]
fn remove_acts_on_the_picked_account_only_after_the_confirm() {
    let mut rt = opened();
    let target = super::Target {
        provider: model::settings::accounts::Provider::Claude,
        id: "work".into(),
        name: "Work".into(),
    };
    edit(&mut rt, |s| s.accounts_open_remove(target));
    assert!(
        present(&rt, "moving"),
        "the confirm lists the projects that move"
    );
    assert!(calls(&rt, WsRequestType::RemoveClaudeAccount).is_empty());
    tap(&mut rt, "remove-confirm");
    tap(&mut rt, "remove-confirm");
    let removes = calls(&rt, WsRequestType::RemoveClaudeAccount);
    assert_eq!(removes.len(), 1, "a second press while busy sends nothing");
    assert_eq!(removes[0].1, json!({ "accountId": "work" }));
    reply(
        &mut rt,
        removes[0].0,
        Ok(json!({ "movedProjectIds": ["p-a"], "movedChatIds": [] })),
    );
    assert!(rt.state.accounts_ui.removing.is_none());
    assert!(
        rt.state
            .toasts
            .visible()
            .iter()
            .any(|t| t.title == "Work was removed")
    );
}

#[test]
fn a_refused_remove_keeps_the_confirm_and_says_why() {
    let mut rt = opened();
    let target = super::Target {
        provider: model::settings::accounts::Provider::Codex,
        id: "default".into(),
        name: "Default".into(),
    };
    edit(&mut rt, |s| s.accounts_open_remove(target));
    tap(&mut rt, "remove-confirm");
    let (call, _) = last(&rt, WsRequestType::RemoveCodexAccount);
    reply(&mut rt, call, Err(refused("busy")));
    assert!(rt.state.accounts_ui.removing.is_some());
    assert!(
        rt.state
            .toasts
            .visible()
            .iter()
            .any(|t| t.title == "Could not remove Default: busy")
    );
}

#[test]
fn add_names_the_account_then_signs_in_with_the_link_and_the_code() {
    let mut rt = opened();
    tap(&mut rt, "add-account");
    assert!(present(&rt, "account-name"));
    tap(&mut rt, "continue");
    assert_eq!(
        rt.state.accounts_ui.add.as_ref().unwrap().error.as_deref(),
        Some("Enter a name.")
    );
    edit(&mut rt, |s| {
        s.accounts_ui.add.as_mut().unwrap().name = TextEdit::new("Home")
    });
    tap(&mut rt, "continue");
    let (call, payload) = last(&rt, WsRequestType::AddClaudeAccount);
    assert_eq!(payload["name"], json!("Home"));
    reply(
        &mut rt,
        call,
        Ok(json!({ "id": "home", "name": "Home", "createdAt": 1 })),
    );
    let (start, payload) = last(&rt, WsRequestType::StartClaudeLinkLogin);
    assert_eq!(payload, json!({ "accountId": "home" }));
    reply(
        &mut rt,
        start,
        Ok(json!({ "url": "https://claude.ai/oauth/authorize?x=1" })),
    );
    assert!(present(&rt, "open-link") && present(&rt, "code"));
    edit(&mut rt, |s| {
        s.accounts_ui.add.as_mut().unwrap().code = TextEdit::new(" abc\n123 ")
    });
    tap(&mut rt, "finish");
    let (finish, payload) = last(&rt, WsRequestType::FinishClaudeLinkLogin);
    assert_eq!(
        payload["code"],
        json!("abc123"),
        "the pasted code loses its spaces"
    );
    reply(&mut rt, finish, Ok(json!({})));
    assert_eq!(
        rt.state.accounts_ui.add.as_ref().unwrap().step,
        crate::settings_accounts_dialogs::Step::Done
    );
    assert_eq!(
        rt.state.accounts_ui.add.as_ref().unwrap().code.text,
        "",
        "the code is not kept"
    );
}

fn work() -> super::Target {
    super::Target {
        provider: model::settings::accounts::Provider::Claude,
        id: "work".into(),
        name: "Work".into(),
    }
}

fn on_local_host(rt: &mut Runtime<State>) {
    edit(rt, |s| {
        s.host_switcher.active_host_id = model::remote_cache::LOCAL_HOST_ID.to_owned();
        s.host_switcher.is_local_supervised = true;
    });
}

/// On the desktop's own host the sign-in opens that host's browser: no link, no code.
#[test]
fn a_local_host_signs_in_through_its_own_browser() {
    use crate::settings_accounts_dialogs::{Link, Step};
    let mut rt = opened();
    on_local_host(&mut rt);
    edit(&mut rt, |s| s.accounts_sign_in(work()));
    assert!(calls(&rt, WsRequestType::StartClaudeLinkLogin).is_empty(), "no link is asked for");
    let (call, payload) = last(&rt, WsRequestType::ClaudeAccountLogin);
    assert_eq!(payload, json!({ "accountId": "work" }));
    assert_eq!(rt.state.accounts_ui.add.as_ref().unwrap().step, Step::Signing(Link::Browser));
    assert!(!present(&rt, "code") && !present(&rt, "open-link"), "nothing to paste or open");
    reply(&mut rt, call, Ok(json!({})));
    assert_eq!(rt.state.accounts_ui.add.as_ref().unwrap().step, Step::Done);
}

#[test]
fn a_failed_browser_sign_in_says_why_and_cancel_stops_a_waiting_one() {
    use crate::settings_accounts_dialogs::Step;
    let mut rt = opened();
    on_local_host(&mut rt);
    edit(&mut rt, |s| s.accounts_sign_in(work()));
    let (call, _) = last(&rt, WsRequestType::ClaudeAccountLogin);
    reply(&mut rt, call, Err(refused("Claude sign-in did not finish. Try again.")));
    assert_eq!(
        rt.state.accounts_ui.add.as_ref().unwrap().step,
        Step::Failed("Claude sign-in did not finish. Try again.".into())
    );
    edit(&mut rt, |s| s.accounts_ui.add = None);

    edit(&mut rt, |s| s.accounts_sign_in(work()));
    tap(&mut rt, "cancel");
    assert_eq!(last(&rt, WsRequestType::CancelClaudeLogin).1, json!({ "accountId": "work" }));
    assert!(rt.state.accounts_ui.add.is_none());
}

/// A remote host cannot open a browser on this computer, and the host refuses the request:
/// the link flow stays.
#[test]
fn a_remote_host_keeps_the_link_sign_in() {
    let mut rt = opened();
    edit(&mut rt, |s| {
        s.host_switcher.is_local_supervised = false;
        s.accounts_sign_in(work())
    });
    assert!(calls(&rt, WsRequestType::ClaudeAccountLogin).is_empty());
    assert_eq!(last(&rt, WsRequestType::StartClaudeLinkLogin).1, json!({ "accountId": "work" }));
}

#[test]
fn closing_a_waiting_sign_in_stops_it_on_the_host() {
    let mut rt = opened();
    let target = super::Target {
        provider: model::settings::accounts::Provider::Claude,
        id: "work".into(),
        name: "Work".into(),
    };
    edit(&mut rt, |s| s.accounts_sign_in(target));
    assert_eq!(
        last(&rt, WsRequestType::StartClaudeLinkLogin).1,
        json!({ "accountId": "work" })
    );
    tap(&mut rt, "cancel");
    assert_eq!(
        last(&rt, WsRequestType::CancelClaudeLogin).1,
        json!({ "accountId": "work" })
    );
    assert!(rt.state.accounts_ui.add.is_none());
}

#[test]
fn rename_saves_the_trimmed_name() {
    let mut rt = opened();
    let target = super::Target {
        provider: model::settings::accounts::Provider::Antigravity,
        id: "default".into(),
        name: "Default".into(),
    };
    edit(&mut rt, |s| s.accounts_open_rename(target));
    edit(&mut rt, |s| {
        s.accounts_ui.rename = TextEdit::new("  Personal ")
    });
    tap(&mut rt, "rename-save");
    let (call, payload) = last(&rt, WsRequestType::RenameAntigravityAccount);
    assert_eq!(
        payload,
        json!({ "accountId": "default", "name": "Personal" })
    );
    reply(&mut rt, call, Ok(json!({})));
    assert!(rt.state.accounts_ui.renaming.is_none());
}
fn with_agent_configs(rt: &mut Runtime<State>) {
    edit(rt, |s| {
        s.agents_loaded(Some(json!([
            { "id": "acp-registry:codex-acp", "name": "Codex", "command": "npx", "args": ["-y", "@agentclientprotocol/codex-acp"], "env": {} },
            { "id": "acp-registry:antigravity-acp", "name": "Google Antigravity", "command": "antigravity-acp", "args": [], "env": {} }
        ])));
    });
}

fn spawn_reply(agent_id: &str, method: &str) -> Value {
    json!({
        "agentId": agent_id,
        "capabilities": {},
        "authMethods": [{ "id": method, "type": "agent" }],
        "hostAuthReady": false
    })
}

#[test]
fn a_codex_row_sign_in_spawns_authenticates_and_stops_its_agent() {
    let mut rt = opened();
    with_agent_configs(&mut rt);
    let target = super::Target {
        provider: model::settings::accounts::Provider::Codex,
        id: "default".into(),
        name: "Default".into(),
    };
    edit(&mut rt, |s| s.accounts_sign_in(target));
    assert!(
        present(&rt, "method-chat-gpt") && present(&rt, "method-chat-gpt-device-code"),
        "the method pick shows React's two buttons"
    );
    assert!(
        calls(&rt, WsRequestType::StartCodexAccountLogin).is_empty(),
        "nothing starts before the user picks a method"
    );

    tap(&mut rt, "method-chat-gpt-device-code");
    let (start, payload) = last(&rt, WsRequestType::StartCodexAccountLogin);
    assert_eq!(payload["accountId"], json!("default"));
    assert_eq!(
        payload["config"]["configId"],
        json!("acp-registry:codex-acp")
    );
    assert_eq!(payload["config"]["command"], json!("npx"));
    reply(
        &mut rt,
        start,
        Ok(spawn_reply("login-agent-1", "chat-gpt-device-code")),
    );

    let (auth, payload) = last(&rt, WsRequestType::AuthenticateAgent);
    assert_eq!(
        payload,
        json!({ "agentId": "login-agent-1", "methodId": "chat-gpt-device-code" })
    );
    assert!(
        rt.state
            .accounts_ui
            .sign_in
            .as_ref()
            .is_some_and(|sign| sign.running()),
        "the wait state shows while authenticate runs"
    );
    reply(&mut rt, auth, Ok(json!({})));

    assert!(
        rt.state.accounts_ui.sign_in.is_none(),
        "success closes the sign-in dialog"
    );
    assert!(
        rt.state
            .toasts
            .visible()
            .iter()
            .any(|t| t.title == "Default is signed in")
    );
    let (_, kill) = last(&rt, WsRequestType::KillAgent);
    assert_eq!(
        kill,
        json!({ "agentId": "login-agent-1" }),
        "the temporary sign-in agent always stops"
    );
    assert_eq!(
        calls(&rt, WsRequestType::ListCodexAccounts).len(),
        2,
        "the account list refreshes after sign-in"
    );
}

#[test]
fn an_antigravity_sign_in_error_returns_to_the_method_pick_and_still_stops_the_agent() {
    let mut rt = opened();
    with_agent_configs(&mut rt);
    let target = super::Target {
        provider: model::settings::accounts::Provider::Antigravity,
        id: "default".into(),
        name: "Default".into(),
    };
    edit(&mut rt, |s| s.accounts_sign_in(target));
    let (start, _) = last(&rt, WsRequestType::StartAntigravityAccountLogin);
    reply(
        &mut rt,
        start,
        Ok(spawn_reply("login-agent-2", "oauth-business")),
    );
    tap(&mut rt, "method-oauth-business");
    let (auth, _) = last(&rt, WsRequestType::AuthenticateAgent);
    reply(
        &mut rt,
        auth,
        Err(refused("The sign-in window closed or timed out.")),
    );

    let sign = rt
        .state
        .accounts_ui
        .sign_in
        .as_ref()
        .expect("the row dialog stays open");
    assert_eq!(
        sign.method, None,
        "the failed attempt returns to the method pick"
    );
    assert_eq!(
        sign.error.as_deref(),
        Some("The sign-in window closed or timed out.")
    );
    assert_eq!(
        last(&rt, WsRequestType::KillAgent).1,
        json!({ "agentId": "login-agent-2" })
    );
    assert!(
        !rt.state
            .toasts
            .visible()
            .iter()
            .any(|toast| toast.title == "Could not send your message"),
        "the sign-in failure stays in its dialog instead of becoming a composer toast"
    );
    assert!(present(&rt, "method-oauth-personal") && present(&rt, "sign-in-error"));
    tap(&mut rt, "cancel");
    assert!(
        rt.state.accounts_ui.sign_in.is_none(),
        "cancel closes the dialog once no sign-in runs"
    );
}

#[test]
fn adding_a_codex_account_continues_into_chatgpt_sign_in() {
    let mut rt = opened();
    with_agent_configs(&mut rt);
    edit(&mut rt, |s| {
        s.accounts_open_add(model::settings::accounts::Provider::Codex)
    });
    edit(&mut rt, |s| {
        s.accounts_ui.add.as_mut().unwrap().name = TextEdit::new("Work")
    });
    tap(&mut rt, "continue");
    let (add, _) = last(&rt, WsRequestType::AddCodexAccount);
    reply(
        &mut rt,
        add,
        Ok(json!({ "id": "work", "name": "Work", "createdAt": 1 })),
    );

    assert!(matches!(
        rt.state.accounts_ui.add.as_ref().unwrap().step,
        crate::settings_accounts_dialogs::Step::AgentSigning(_)
    ));
    assert!(present(&rt, "method-chat-gpt"));
    tap(&mut rt, "method-chat-gpt");
    let (start, payload) = last(&rt, WsRequestType::StartCodexAccountLogin);
    assert_eq!(payload["accountId"], json!("work"));
    reply(&mut rt, start, Ok(spawn_reply("login-agent-3", "chat-gpt")));
    let (auth, _) = last(&rt, WsRequestType::AuthenticateAgent);
    reply(&mut rt, auth, Ok(json!({})));

    assert_eq!(
        rt.state.accounts_ui.add.as_ref().unwrap().step,
        crate::settings_accounts_dialogs::Step::Done
    );
    assert!(present(&rt, "make-default"));
    assert_eq!(
        last(&rt, WsRequestType::KillAgent).1,
        json!({ "agentId": "login-agent-3" })
    );
}

#[test]
fn a_missing_provider_agent_fails_the_sign_in_before_a_host_spawn() {
    let mut rt = opened();
    let target = super::Target {
        provider: model::settings::accounts::Provider::Codex,
        id: "default".into(),
        name: "Default".into(),
    };
    edit(&mut rt, |s| s.accounts_sign_in(target));
    tap(&mut rt, "method-chat-gpt");
    assert!(calls(&rt, WsRequestType::StartCodexAccountLogin).is_empty());
    let sign = rt.state.accounts_ui.sign_in.as_ref().unwrap();
    assert_eq!(
        sign.error.as_deref(),
        Some("The Codex agent is not set up on this host.")
    );
    assert_eq!(sign.method, None);
}

fn agents_delta(rt: &mut Runtime<State>, delta: Value) {
    edit(rt, move |s| {
        s.apply(Output::WatchDelta {
            watch: WsWatchName::Agents,
            scope: String::new(),
            delta,
        })
    });
}

/// A row sign-in already waiting on authenticate, with its temporary agent registered.
fn signing_in(rt: &mut Runtime<State>, agent_id: &str, method: &str) {
    with_agent_configs(rt);
    let target = super::Target {
        provider: model::settings::accounts::Provider::Codex,
        id: "default".into(),
        name: "Default".into(),
    };
    edit(rt, |s| s.accounts_sign_in(target));
    tap(rt, &format!("method-{method}"));
    let (start, _) = last(rt, WsRequestType::StartCodexAccountLogin);
    reply(rt, start, Ok(spawn_reply(agent_id, method)));
}

#[test]
fn a_settings_sign_in_receives_agent_prompts_without_a_workspace() {
    let mut rt = runtime_with(connected(), (1280.0, 800.0));
    assert!(
        rt.state.session.workspace.record().is_none(),
        "this is the no-workspace path"
    );
    assert!(
        rt.state.session.sync.sent.iter().any(|command| matches!(command, Command::Watch { watch, .. } if *watch == WsWatchName::Agents)),
        "the prompt watch is already subscribed"
    );
    edit(&mut rt, |s| s.open_settings(Some(PAGE)));
    signing_in(&mut rt, "login-agent-no-workspace", "chat-gpt-device-code");
    assert!(
        rt.state.session.workspace.record().is_none(),
        "no workspace arrived meanwhile"
    );

    agents_delta(
        &mut rt,
        json!({ "event": "agent_sign_in_request", "payload": {
            "agentId": "login-agent-no-workspace",
            "requestId": "request-no-workspace",
            "url": "https://chatgpt.example/device",
            "message": "Enter this code: MNOP-4567"
        } }),
    );

    assert!(
        present(&rt, "open-sign-in"),
        "the sign-in prompt reaches the settings dialog path"
    );
}

#[test]
fn a_browser_auth_prompt_pastes_back_only_a_loopback_redirect() {
    let mut rt = opened();
    signing_in(&mut rt, "login-agent-4", "chat-gpt");
    agents_delta(
        &mut rt,
        json!({ "event": "browser_open_request", "payload": { "agentId": "login-agent-4", "url": "https://chatgpt.example/auth" } }),
    );
    assert!(
        present(&rt, "redirect"),
        "the browser-auth paste-back dialog shows"
    );

    edit(&mut rt, |s| {
        s.agent_auth
            .browsers
            .entry("login-agent-4".into())
            .or_default()
            .redirect = TextEdit::new("https://example.com/callback")
    });
    tap(&mut rt, "complete");
    assert!(
        calls(&rt, WsRequestType::AcpDeliverAuthRedirect).is_empty(),
        "a non-loopback redirect never leaves the client"
    );
    assert!(
        rt.state.toasts.visible().iter().any(|toast| toast.title == "Paste the failed localhost address your browser landed on (http://localhost or 127.0.0.1)."),
        "the refusal is React's error toast"
    );

    edit(&mut rt, |s| {
        s.agent_auth
            .browsers
            .entry("login-agent-4".into())
            .or_default()
            .redirect = TextEdit::new("http://127.0.0.1:4321/callback?code=test");
    });
    tap(&mut rt, "complete");
    let (deliver, payload) = last(&rt, WsRequestType::AcpDeliverAuthRedirect);
    assert_eq!(
        payload,
        json!({ "agentId": "login-agent-4", "url": "http://127.0.0.1:4321/callback?code=test" })
    );
    reply(&mut rt, deliver, Ok(json!({ "status": 200 })));
    assert!(
        !rt.state
            .session.chat
            .acp
            .pending_sign_in
            .contains_key("login-agent-4"),
        "a delivered redirect completes the browser sign-in prompt"
    );
}

#[test]
fn browser_auth_drafts_and_deliveries_stay_per_agent() {
    let mut rt = opened();
    signing_in(&mut rt, "agent-a", "chat-gpt");
    edit(&mut rt, |s| {
        s.session.chat.acp.agents.insert("agent-b".into(), json!({}));
    });
    for (agent_id, url) in [
        ("agent-a", "https://chatgpt.example/auth-a"),
        ("agent-b", "https://chatgpt.example/auth-b"),
    ] {
        agents_delta(
            &mut rt,
            json!({ "event": "browser_open_request", "payload": { "agentId": agent_id, "url": url } }),
        );
    }
    edit(&mut rt, |s| {
        s.agent_auth
            .browsers
            .entry("agent-a".into())
            .or_default()
            .redirect = TextEdit::new("http://127.0.0.1:1111/callback?code=a");
        s.agent_auth
            .browsers
            .entry("agent-b".into())
            .or_default()
            .redirect = TextEdit::new("http://127.0.0.1:2222/callback?code=b");
        s.agent_auth_complete("agent-a".into());
    });
    let (deliver, payload) = last(&rt, WsRequestType::AcpDeliverAuthRedirect);
    assert_eq!(
        payload,
        json!({ "agentId": "agent-a", "url": "http://127.0.0.1:1111/callback?code=a" }),
        "each prompt delivers only its own draft"
    );
    assert!(rt.state.agent_auth.browsers["agent-a"].delivering);
    assert!(!rt.state.agent_auth.browsers["agent-b"].delivering);

    reply(&mut rt, deliver, Ok(json!({ "status": 200 })));
    assert!(
        !rt.state.agent_auth.browsers.contains_key("agent-a"),
        "a resolved prompt drops its own draft"
    );
    assert_eq!(
        rt.state.agent_auth.browsers["agent-b"].redirect.text,
        "http://127.0.0.1:2222/callback?code=b",
        "another prompt keeps its draft"
    );

    edit(&mut rt, |s| s.agent_auth_dismiss("agent-b".into()));
    assert!(
        !rt.state.agent_auth.browsers.contains_key("agent-b"),
        "dismissing a prompt does not leave its draft for the next one"
    );
}

#[test]
fn a_failed_device_code_accept_can_be_retried_or_cancelled() {
    let mut rt = opened();
    signing_in(&mut rt, "login-agent-6", "chat-gpt-device-code");
    agents_delta(
        &mut rt,
        json!({ "event": "agent_sign_in_request", "payload": {
            "agentId": "login-agent-6",
            "requestId": "request-2",
            "url": "https://chatgpt.example/device",
            "message": "Enter this code: WXYZ-9876"
        } }),
    );
    tap(&mut rt, "open-sign-in");
    let (respond, _) = last(&rt, WsRequestType::RespondElicitation);
    reply(
        &mut rt,
        respond,
        Err(refused("the host refused the response")),
    );

    assert!(
        rt.state.toasts.visible().iter().any(|toast| toast.title
            == "Codex did not get the sign-in confirmation. Try signing in again."),
        "the failure is named as a sign-in response failure"
    );
    assert!(
        !rt.state
            .toasts
            .visible()
            .iter()
            .any(|toast| toast.title == "Could not send your message"),
        "it is not the composer's generic send failure"
    );
    assert!(
        rt.state
            .session.chat
            .acp
            .pending_sign_in
            .contains_key("login-agent-6"),
        "the prompt stays up for a retry"
    );
    assert!(
        rt.state.agent_auth.accepted.is_empty(),
        "the failed accept no longer counts as accepted"
    );

    tap(&mut rt, "open-sign-in");
    assert_eq!(
        last(&rt, WsRequestType::RespondElicitation).1,
        json!({ "agentId": "login-agent-6", "requestId": "request-2", "action": "accept" }),
        "the user can retry the accept"
    );
    let (retry, _) = last(&rt, WsRequestType::RespondElicitation);
    reply(
        &mut rt,
        retry,
        Err(refused("the host refused the response again")),
    );

    tap(&mut rt, "dismiss");
    assert_eq!(
        last(&rt, WsRequestType::KillAgent).1,
        json!({ "agentId": "login-agent-6" }),
        "the user can still cancel the sign-in the accept never reached"
    );
}

#[test]
fn a_device_code_prompt_accepts_once_and_cancels_after_opening() {
    let mut rt = opened();
    signing_in(&mut rt, "login-agent-5", "chat-gpt-device-code");
    agents_delta(
        &mut rt,
        json!({ "event": "agent_sign_in_request", "payload": {
            "agentId": "login-agent-5",
            "requestId": "request-1",
            "url": "https://chatgpt.example/device",
            "message": "Enter this code: ABCD-1234"
        } }),
    );
    assert!(present(&rt, "copy-code") && present(&rt, "open-sign-in"));

    tap(&mut rt, "open-sign-in");
    assert_eq!(
        last(&rt, WsRequestType::RespondElicitation).1,
        json!({ "agentId": "login-agent-5", "requestId": "request-1", "action": "accept" })
    );
    tap(&mut rt, "dismiss");
    assert_eq!(
        calls(&rt, WsRequestType::RespondElicitation).len(),
        1,
        "an accepted prompt takes no second answer"
    );
    assert_eq!(
        last(&rt, WsRequestType::KillAgent).1,
        json!({ "agentId": "login-agent-5" }),
        "cancelling an accepted prompt stops the sign-in"
    );
    assert!(
        !rt.state
            .session.chat
            .acp
            .pending_sign_in
            .contains_key("login-agent-5")
    );
}

#[test]
fn making_an_account_default_restarts_follower_project_chats_only() {
    let mut rt = opened();
    edit(&mut rt, |s| {
        s.agents_loaded(Some(json!([
            { "id": "acp-registry:claude-acp", "name": "Claude Code", "command": "claude-acp" }
        ])));
        let launch_in = |project_id: &str, cwd: &str| crate::launch::Launch {
            project_id: project_id.into(),
            pane: None,
            spawn: Value::Null,
            worktree_progress: None,
            worktree: None,
            handoff: None,
            replaces: None,
            config_id: "acp-registry:claude-acp".into(),
            cwd: cwd.into(),
            send: ui::composer::Send::Text {
                text: String::new(),
            },
            saved: None,
        };
        // p-a is pinned to "work" in claude(); p-b and p-c follow the global default.
        s.install_launched_chat(
            "chat-pinned-project",
            "agent-a",
            &launch_in("p-a", "/w/alpha"),
        );
        s.install_launched_chat("chat-follower", "agent-b", &launch_in("p-b", "/w/beta"));
        s.install_launched_chat(
            "chat-own-account",
            "agent-b-own",
            &launch_in("p-b", "/w/beta"),
        );
        s.install_launched_chat("chat-busy", "agent-c", &launch_in("p-c", "/w/gamma"));
        for id in [
            "chat-pinned-project",
            "chat-follower",
            "chat-own-account",
            "chat-busy",
        ] {
            s.session.workspace
                .step(model::workspace::Event::AddAgentChatTab(id.into(), None));
        }
        s.sync_chats();
        // Pin chat-own-account to its own account; mark chat-busy as running a turn.
        s.acp_step(model::acp::Event::SetOwnAccountChats(vec![
            "chat-own-account".into(),
        ]));
        if let Some(session) = s.session.chat.acp.sessions.get_mut("chat-busy") {
            session.active_turn = true;
        }
    });

    let target = super::Target {
        provider: model::settings::accounts::Provider::Claude,
        id: "work".into(),
        name: "Work".into(),
    };
    edit(&mut rt, |s| s.accounts_make_default(target));
    let (call, payload) = last(&rt, WsRequestType::SetDefaultClaudeAccount);
    assert_eq!(payload, json!({ "accountId": "work" }));

    // Before the host replies, follower projects already bumped their credential epoch,
    // while the pinned project did not.
    assert!(
        rt.state
            .session.chat
            .acp
            .credential_epoch("acp-registry:claude-acp", "p-b")
            >= 1,
        "follower project p-b renews credentials before the write"
    );
    assert!(
        rt.state
            .session.chat
            .acp
            .credential_epoch("acp-registry:claude-acp", "p-c")
            >= 1,
        "follower project p-c renews credentials before the write"
    );
    assert_eq!(
        rt.state
            .session.chat
            .acp
            .credential_epoch("acp-registry:claude-acp", "p-a"),
        0,
        "pinned project p-a does not renew credentials"
    );

    reply(&mut rt, call, Ok(json!({})));
    edit(&mut rt, |s| {
        s.account_chips_tick(s.now);
        s.flush_chat();
    });

    // Idle follower chat restarted immediately (its old agent was killed); busy follower chat
    // is queued for restart (WaitIdle) without killing its agent mid-turn; pinned project
    // chat and own-account chat are untouched.
    let killed: Vec<String> = calls(&rt, WsRequestType::KillAgent)
        .into_iter()
        .filter_map(|(_, p)| p["agentId"].as_str().map(str::to_owned))
        .collect();
    assert!(
        killed.contains(&"agent-b".to_owned()),
        "idle follower chat restarts on new default"
    );
    assert!(
        !killed.contains(&"agent-a".to_owned()),
        "pinned project chat is not restarted"
    );
    assert!(
        !killed.contains(&"agent-b-own".to_owned()),
        "chat with its own account is not restarted"
    );
    assert!(
        !killed.contains(&"agent-c".to_owned()),
        "busy follower chat waits for its turn to finish"
    );
    assert!(
        rt.state
            .session.composer
            .account_chips
            .restarts
            .contains_key("chat-busy"),
        "busy follower chat is deferred for restart after its turn"
    );
    assert!(
        !rt.state
            .session.composer
            .account_chips
            .restarts
            .contains_key("chat-pinned-project"),
        "pinned project chat has no restart scheduled"
    );
    assert!(
        !rt.state
            .session.composer
            .account_chips
            .restarts
            .contains_key("chat-own-account"),
        "own-account chat has no restart scheduled"
    );
}

#[test]
fn a_failed_make_default_does_not_restart_follower_chats() {
    let mut rt = opened();
    edit(&mut rt, |s| {
        s.agents_loaded(Some(json!([
            { "id": "acp-registry:claude-acp", "name": "Claude Code", "command": "claude-acp" }
        ])));
        let launch = crate::launch::Launch {
            project_id: "p-b".into(),
            pane: None,
            spawn: Value::Null,
            worktree_progress: None,
            worktree: None,
            handoff: None,
            replaces: None,
            config_id: "acp-registry:claude-acp".into(),
            cwd: "/w/beta".into(),
            send: ui::composer::Send::Text {
                text: String::new(),
            },
            saved: None,
        };
        s.install_launched_chat("chat-follower", "agent-b", &launch);
        s.session.workspace.step(model::workspace::Event::AddAgentChatTab(
            "chat-follower".into(),
            None,
        ));
        s.sync_chats();
    });

    let target = super::Target {
        provider: model::settings::accounts::Provider::Claude,
        id: "work".into(),
        name: "Work".into(),
    };
    edit(&mut rt, |s| s.accounts_make_default(target));
    let (call, _) = last(&rt, WsRequestType::SetDefaultClaudeAccount);
    reply(&mut rt, call, Err(refused("signed out")));
    edit(&mut rt, |s| {
        s.account_chips_tick(s.now);
        s.flush_chat();
    });

    assert!(
        !rt.state
            .session.composer
            .account_chips
            .restarts
            .contains_key("chat-follower"),
        "a refused default change never restarts open chats"
    );
    assert!(calls(&rt, WsRequestType::KillAgent).is_empty());
}

fn words(rt: &Runtime<State>) -> Vec<String> {
    rt.elements()
        .into_iter()
        .filter(|e| !e.exiting)
        .filter_map(|e| e.text)
        .collect()
}

#[test]
fn an_antigravity_sign_in_says_it_is_starting_until_the_agent_is_up() {
    let mut rt = opened();
    with_agent_configs(&mut rt);
    edit(&mut rt, |s| {
        s.accounts_sign_in(super::Target {
            provider: model::settings::accounts::Provider::Antigravity,
            id: "default".into(),
            name: "Default".into(),
        });
    });
    tap(&mut rt, "method-oauth-personal");
    assert!(
        words(&rt)
            .iter()
            .any(|w| w.contains("Starting Antigravity")),
        "{:?}",
        words(&rt)
    );
    assert!(
        rt.state
            .accounts_ui
            .sign_in
            .as_ref()
            .is_some_and(|sign| !sign.started)
    );
    let (start, _) = last(&rt, WsRequestType::StartAntigravityAccountLogin);
    reply(
        &mut rt,
        start,
        Ok(spawn_reply("login-agent-ag", "oauth-personal")),
    );
    assert!(
        rt.state
            .accounts_ui
            .sign_in
            .as_ref()
            .is_some_and(|sign| sign.started)
    );
    assert!(
        words(&rt)
            .iter()
            .any(|w| w.contains("Waiting for the sign-in in your browser"))
    );
}

#[test]
fn check_usage_asks_the_host_and_shows_the_time() {
    let mut rt = opened();
    with_agent_configs(&mut rt);
    edit(&mut rt, |s| {
        let g = s.account_group_mut(model::settings::accounts::Provider::Antigravity);
        g.snapshot = Some(json!({
            "accounts": [{ "id": "personal", "name": "Personal", "builtin": false, "signedIn": true }],
            "defaultAccountId": "personal",
            "projectAccounts": {},
            "chatAccounts": {},
            "autoSwitch": false
        }));
        g.usage.insert(
            "personal".into(),
            json!({ "accountId": "personal", "status": "not_checked", "windows": [] }),
        );
    });
    assert!(present(&rt, "check-usage-personal"));
    tap(&mut rt, "check-usage-personal");
    let (call, payload) = last(&rt, WsRequestType::CheckAntigravityUsage);
    assert_eq!(payload["accountId"], json!("personal"));
    assert_eq!(
        payload["config"]["configId"],
        json!("acp-registry:antigravity-acp")
    );
    assert!(words(&rt).iter().any(|w| w.contains("Reading usage")));
    // The host's own envelope (`handle_check_antigravity_usage`).
    let checked = json!({ "usage": { "accountId": "personal", "status": "ok", "checkedAt": 1_700_000_000_000.0, "message": "Google AI Pro",
        "windows": [{ "kind": "model", "label": "Gemini Models", "modelId": "g", "percent": 37.0, "resetsAt": null }] } });
    reply(&mut rt, call, Ok(checked));
    assert!(words(&rt).iter().any(|w| w == "37%"), "the meter shows: {:?}", words(&rt));
    assert!(
        words(&rt).iter().any(|w| w.starts_with("Checked ")),
        "{:?}",
        words(&rt)
    );
    assert!(words(&rt).iter().any(|w| w == "Google AI Pro"));
}

/// A Codex group with one signed-in account and this usage read.
fn codex_with(usage: Value) -> Runtime<State> {
    let mut rt = opened();
    edit(&mut rt, |s| {
        let g = s.account_group_mut(model::settings::accounts::Provider::Codex);
        g.snapshot.as_mut().unwrap()["accounts"][0]["signedIn"] = json!(true);
        g.usage.insert("default".into(), usage);
    });
    rt
}

#[test]
fn a_codex_row_says_why_it_has_no_meters() {
    let failed = json!({ "accountId": "default", "status": "error", "checkedAt": 1.0, "message": "Codex usage timed out", "windows": [] });
    let rt = codex_with(failed);
    assert!(words(&rt).iter().any(|w| w == "Codex usage timed out."), "{:?}", words(&rt));
    let good = json!({ "accountId": "default", "status": "ok", "checkedAt": 1.0, "message": null, "windows": [
        { "kind": "monthly", "percent": 12.0, "resetsAt": null, "windowDurationMins": 43_200 }] });
    let rt = codex_with(good);
    assert!(!present(&rt, "usage-problem"));
    assert!(words(&rt).iter().any(|w| w == "Monthly"));
}

#[test]
fn a_failed_usage_read_says_so_and_keeps_the_rows() {
    let mut rt = opened();
    edit(&mut rt, |s| s.accounts_usage(model::settings::accounts::Provider::Claude, true));
    let (call, _) = last(&rt, WsRequestType::ListClaudeUsage);
    reply(&mut rt, call, Err(refused("gone")));
    assert!(words(&rt).iter().any(|w| w == "Usage could not be updated"));
    assert!(present(&rt, "main-meter"));
}

#[test]
fn a_running_codex_agent_moves_the_meter_and_a_slow_reply_does_not_undo_it() {
    let window = |percent: f64, at: f64| json!({ "accountId": "default", "status": "ok", "checkedAt": at, "message": null, "planType": "plus", "windows": [
        { "kind": "session", "percent": percent, "resetsAt": null, "windowDurationMins": 300 }] });
    let mut rt = codex_with(window(40.0, 10.0));
    let (slow, _) = last(&rt, WsRequestType::ListCodexUsage);
    edit(&mut rt, |s| {
        s.apply(Output::WatchDelta {
            watch: WsWatchName::Agents,
            scope: String::new(),
            delta: json!({ "event": "codex_usage_update", "payload": { "usage": window(61.0, 20.0) } }),
        });
    });
    assert!(words(&rt).iter().any(|w| w == "61%"), "{:?}", words(&rt));
    reply(&mut rt, slow, Ok(json!({ "usage": [window(40.0, 15.0)] })));
    assert!(words(&rt).iter().any(|w| w == "61%"));
}

#[test]
fn use_ahead_of_the_window_is_marked_and_named() {
    let iso = |minutes: i64| {
        let at = chrono::DateTime::from_timestamp_millis(crate::ids::now_ms() as i64).unwrap() + chrono::TimeDelta::minutes(minutes);
        at.to_rfc3339()
    };
    // Four of five hours left, and 60% is gone.
    let fast = json!({ "accountId": "default", "status": "ok", "checkedAt": 1.0, "message": null, "windows": [
        { "kind": "session", "percent": 60.0, "resetsAt": iso(241), "windowDurationMins": 300 }] });
    let rt = codex_with(fast);
    assert!(present(&rt, "pace"));
    assert!(words(&rt).iter().any(|w| w.starts_with("ahead of pace · resets in 4h")), "{:?}", words(&rt));
    let calm = json!({ "accountId": "default", "status": "ok", "checkedAt": 1.0, "message": null, "windows": [
        { "kind": "session", "percent": 10.0, "resetsAt": iso(61), "windowDurationMins": 300 }] });
    let rt = codex_with(calm);
    assert!(words(&rt).iter().any(|w| w.starts_with("resets in 1h")), "{:?}", words(&rt));
}

#[test]
fn a_spent_window_starts_again_at_its_reset() {
    let spent = json!({ "accountId": "default", "status": "ok", "checkedAt": 1.0, "message": null, "windows": [
        { "kind": "session", "percent": 100.0, "resetsAt": "2020-01-01T00:00:00Z", "windowDurationMins": 300 }] });
    let mut rt = codex_with(spent);
    assert!(words(&rt).iter().any(|w| w == "5-hour limit reached"));
    edit(&mut rt, |s| {
        let (settled, _) = s.accounts_tick(s.now, true);
        assert!(settled, "the tick asks for a redraw");
    });
    assert!(words(&rt).iter().any(|w| w == "0%"), "{:?}", words(&rt));
}

#[test]
fn the_page_tries_a_failed_first_list_and_usage_again() {
    let mut rt = runtime_at((1280.0, 800.0));
    edit(&mut rt, |s| s.open_settings(Some(PAGE)));
    for (kind, wait) in [(WsRequestType::ListCodexAccounts, 5.5), (WsRequestType::ListClaudeUsage, 5.5)] {
        let sent = calls(&rt, kind).len();
        let (call, _) = last(&rt, kind);
        reply(&mut rt, call, Err(refused("gone")));
        edit(&mut rt, |s| {
            s.accounts_tick(s.now + 1.0, true);
        });
        assert_eq!(calls(&rt, kind).len(), sent, "{kind:?} waits first");
        edit(&mut rt, move |s| {
            s.accounts_tick(s.now + wait, true);
        });
        assert_eq!(calls(&rt, kind).len(), sent + 1, "{kind:?} is asked again");
    }
}

#[test]
fn a_reply_from_before_an_account_was_added_keeps_its_reading() {
    let mut rt = opened();
    let (old, _) = last(&rt, WsRequestType::ListCodexUsage);
    let read = |id: &str| json!({ "accountId": id, "status": "ok", "checkedAt": 5.0, "message": null, "windows": [] });
    edit(&mut rt, |s| {
        let g = s.account_group_mut(model::settings::accounts::Provider::Codex);
        g.snapshot.as_mut().unwrap()["accounts"].as_array_mut().unwrap().push(json!({ "id": "new", "name": "New", "builtin": false, "signedIn": true }));
        g.usage.insert("new".into(), read("new"));
        g.usage.insert("gone".into(), read("gone"));
    });
    reply(&mut rt, old, Ok(json!({ "usage": [read("default")] })));
    let held: Vec<String> = rt.state.account_group(model::settings::accounts::Provider::Codex).usage.keys().cloned().collect();
    assert_eq!(held, ["default", "new"]);
}

/// The host answers with the lowercase wire codes; both keep the sign-in open.
#[test]
fn a_refused_code_that_the_host_can_retry_keeps_the_sign_in_open() {
    use crate::settings_accounts_dialogs::{Link, Step};
    let mut rt = opened();
    edit(&mut rt, |s| {
        s.host_switcher.is_local_supervised = false;
        s.accounts_sign_in(work())
    });
    let url = "https://claude.ai/oauth/authorize?x=1";
    let (start, _) = last(&rt, WsRequestType::StartClaudeLinkLogin);
    reply(&mut rt, start, Ok(json!({ "url": url })));
    let submit = |rt: &mut Runtime<State>, code: &str, message: &str| {
        edit(rt, |s| s.accounts_ui.add.as_mut().unwrap().code = TextEdit::new("abc"));
        tap(rt, "finish");
        let (finish, _) = last(rt, WsRequestType::FinishClaudeLinkLogin);
        reply(rt, finish, Err(WsError { code: code.into(), message: message.into(), details: None }));
        rt.state.accounts_ui.add.as_ref().unwrap().step.clone()
    };
    assert_eq!(
        submit(&mut rt, "claude_login_code_incomplete", "That code is incomplete."),
        Step::Signing(Link::Awaiting { url: url.into(), error: Some("That code is incomplete.".into()) })
    );
    assert!(matches!(
        submit(&mut rt, "claude_login_busy", "busy"),
        Step::Signing(Link::Awaiting { error: Some(e), .. }) if e.starts_with("Still checking")
    ));
    assert_eq!(submit(&mut rt, "unsupported", "Over."), Step::Failed("Over.".into()));
}

#[test]
fn a_confirmed_claude_login_outranks_a_signed_out_usage_read() {
    // `work` is confirmed signed in, and its usage read says signed out.
    let rt = opened();
    assert!(present(&rt, "usage-unavailable"), "the row says usage is unavailable");
}

#[path = "settings_accounts_sign_in_tests.rs"]
mod sign_in;
