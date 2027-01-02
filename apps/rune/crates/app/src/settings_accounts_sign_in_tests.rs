//! The Antigravity account sign-in: confirmation, methods, the code flow, cancel, the
//! deadline, signing in again, a missing agent, and the chats a removal restarts.

use model::settings::accounts::Provider;
use rune::{Runtime, TextEdit};
use serde_json::{Value, json};
use troupe_protocol::ws::WsRequestType as W;

use super::{agents_delta, calls, edit, last, on_local_host, opened, refused, reply, spawn_reply, with_agent_configs, words};
use crate::State;
use crate::settings_accounts::{AgentSignIn, Target};
use crate::settings_accounts_dialogs::Step;
use crate::tests::{present, runtime_at, tap};

const AGY: &str = "acp-registry:antigravity-acp";
const START: W = W::StartAntigravityAccountLogin;
const LIST: W = W::ListAntigravityAccounts;
const AUTH: W = W::AuthenticateAgent;
const KILL: W = W::KillAgent;
const DELIVER: W = W::AcpDeliverAuthRedirect;

fn target() -> Target {
    Target { provider: Provider::Antigravity, id: "default".into(), name: "Default".into() }
}

fn listed(signed_in: Value) -> Value {
    json!({ "accounts": [
        { "id": "default", "name": "Default", "builtin": true, "signedIn": signed_in },
        { "id": "work", "name": "Work", "builtin": false, "signedIn": signed_in }
    ], "defaultAccountId": "default", "projectAccounts": {}, "chatAccounts": {}, "autoSwitch": false })
}

fn save(rt: &mut Runtime<State>, args: Value) {
    edit(rt, |s| s.agents_loaded(Some(json!([{ "id": AGY, "name": "Google Antigravity", "command": "agy", "args": args, "env": {} }]))));
}

fn catalog(ready: bool) -> Value {
    let agent = if ready {
        json!({ "id": "antigravity-acp", "name": "Google Antigravity", "status": "ready", "installed": { "command": "/bin/agy", "args": ["acp"] } })
    } else {
        json!({ "id": "antigravity-acp", "name": "Google Antigravity", "status": "install-required", "distribution": {} })
    };
    json!({ "host": { "os": "linux", "arch": "x86_64", "runtimes": {} }, "agents": [agent] })
}

fn answer(rt: &mut Runtime<State>, kind: W, value: Value) {
    let (call, _) = last(rt, kind);
    reply(rt, call, Ok(value));
}

fn refuse(rt: &mut Runtime<State>, kind: W, message: &str) {
    let (call, _) = last(rt, kind);
    reply(rt, call, Err(refused(message)));
}

fn sent(rt: &Runtime<State>, kind: W) -> Value {
    last(rt, kind).1
}

fn count(rt: &Runtime<State>, kind: W) -> usize {
    calls(rt, kind).len()
}

fn says(rt: &Runtime<State>, part: &str) -> bool {
    words(rt).iter().any(|w| w.contains(part))
}

fn toasted(rt: &Runtime<State>, title: &str) -> bool {
    rt.state.toasts.visible().iter().any(|t| t.title == title)
}

fn sign(rt: &Runtime<State>) -> AgentSignIn {
    rt.state.accounts_ui.sign_in.clone().expect("the sign-in dialog is open")
}

fn step(rt: &Runtime<State>) -> Step {
    rt.state.accounts_ui.add.as_ref().expect("the add flow is open").step.clone()
}

/// The row dialog of a signed-out account on a local host with the new agent.
fn dialog(local: bool, signed_in: bool) -> Runtime<State> {
    let mut rt = opened();
    if local {
        on_local_host(&mut rt);
    }
    save(&mut rt, json!(["acp"]));
    edit(&mut rt, |s| {
        s.account_group_mut(Provider::Antigravity).snapshot = Some(listed(json!(signed_in)));
        s.accounts_sign_in(target());
    });
    rt
}

fn running() -> Runtime<State> {
    let mut rt = dialog(true, false);
    tap(&mut rt, "method-oauth-personal");
    answer(&mut rt, START, spawn_reply("ag", "oauth-personal"));
    assert_eq!(sent(&rt, AUTH), json!({ "agentId": "ag", "methodId": "oauth-personal" }));
    rt
}

fn add_flow(rt: &mut Runtime<State>) {
    edit(rt, |s| {
        s.accounts_open_add(Provider::Antigravity);
        s.accounts_ui.add.as_mut().unwrap().name = TextEdit::new("Work");
    });
    tap(rt, "continue");
}

fn adding() -> Runtime<State> {
    let mut rt = opened();
    on_local_host(&mut rt);
    save(&mut rt, json!(["acp"]));
    add_flow(&mut rt);
    answer(&mut rt, W::AddAntigravityAccount, json!({ "id": "work", "name": "Work" }));
    rt
}

fn code_prompt(rt: &mut Runtime<State>) {
    let mut spawned = spawn_reply("ag", "oauth-personal");
    spawned["link"] = json!(true);
    answer(rt, START, spawned);
    agents_delta(rt, json!({ "event": "browser_open_request", "payload": { "agentId": "ag", "url": "https://accounts.google.com/o", "pasteCode": true, "agentName": "Antigravity" } }));
}

fn paste(rt: &mut Runtime<State>, text: &str) {
    edit(rt, |s| s.agent_auth.browsers.entry("ag".into()).or_default().redirect = TextEdit::new(text));
}

fn cancelled() -> Value {
    json!({ "agentId": "ag", "cancelSignIn": true })
}

#[test]
fn success_waits_for_a_list_read_after_the_reply() {
    let mut rt = running();
    edit(&mut rt, |s| s.accounts_reload(Provider::Antigravity));
    let (early, _) = last(&rt, LIST);
    answer(&mut rt, AUTH, json!({}));
    assert_eq!(sent(&rt, KILL), json!({ "agentId": "ag" }));
    assert!(says(&rt, "Confirming the sign-in"));
    reply(&mut rt, early, Ok(listed(json!(true))));
    assert!(sign(&rt).running(), "a read from before the reply confirms nothing");
    assert!(!toasted(&rt, "Default is signed in"));
    answer(&mut rt, LIST, listed(json!(true)));
    assert!(rt.state.accounts_ui.sign_in.is_none());
    assert!(toasted(&rt, "Default is signed in"));
}

#[test]
fn an_unconfirmed_sign_in_is_an_error_in_the_dialog() {
    for outcome in [Ok(listed(json!(false))), Ok(listed(Value::Null)), Err(refused("gone"))] {
        let mut rt = running();
        answer(&mut rt, AUTH, json!({}));
        let (call, _) = last(&rt, LIST);
        reply(&mut rt, call, outcome);
        let sign = sign(&rt);
        assert!(!sign.running());
        assert!(sign.error.unwrap().starts_with("Troupe could not confirm the sign-in"));
        assert!(present(&rt, "sign-in-error"));
        assert!(!toasted(&rt, "Default is signed in"));
    }
}

#[test]
fn the_add_flow_finishes_only_after_confirmation() {
    let mut rt = adding();
    tap(&mut rt, "method-oauth-personal");
    answer(&mut rt, START, spawn_reply("ag", "oauth-personal"));
    answer(&mut rt, AUTH, json!({}));
    assert!(matches!(step(&rt), Step::AgentSigning(_)));
    answer(&mut rt, LIST, listed(json!(false)));
    assert!(matches!(step(&rt), Step::Failed(why) if why.contains("could not confirm")));
    tap(&mut rt, "try-again");
    tap(&mut rt, "method-oauth-personal");
    answer(&mut rt, START, spawn_reply("ag2", "oauth-personal"));
    answer(&mut rt, AUTH, json!({}));
    answer(&mut rt, LIST, listed(json!(true)));
    assert_eq!(step(&rt), Step::Done);
}

#[test]
fn the_new_agent_offers_one_google_sign_in() {
    let mut rt = dialog(true, false);
    edit(&mut rt, |s| {
        s.session.chat.acp.agents.insert("live".into(), json!({ "authMethods": [{ "id": "oauth-business" }] }));
        s.session.chat.acp.config_to_live_agent.insert(format!("{AGY}\0/w"), json!("live"));
    });
    assert!(says(&rt, "Continue with Google") && says(&rt, "personal and Gemini Enterprise accounts"));
    assert!(!present(&rt, "method-oauth-business"));
    assert_eq!(count(&rt, START), 0);
    edit(&mut rt, |s| s.accounts_pick_sign_in_method("oauth-business".into()));
    assert_eq!(count(&rt, START), 0, "the new agent never runs oauth-business");
    tap(&mut rt, "method-oauth-personal");
    assert!(says(&rt, "Starting Antigravity…") && !says(&rt, "on Windows"));
    assert_eq!(sent(&rt, START).get("link"), None);
}

fn old_server(methods: &[&str]) -> Value {
    let methods: Vec<Value> = methods.iter().map(|id| json!({ "id": id, "type": "agent" })).collect();
    json!({ "agentId": "old", "capabilities": {}, "authMethods": methods, "hostAuthReady": false })
}

#[test]
fn the_old_server_keeps_oauth_business_only_when_it_advertises_it() {
    let mut rt = opened();
    on_local_host(&mut rt);
    save(&mut rt, json!(["--uid="]));
    edit(&mut rt, |s| s.accounts_sign_in(target()));
    assert!(!present(&rt, "method-oauth-business") && !present(&rt, "method-code"));
    answer(&mut rt, START, old_server(&["oauth-personal", "oauth-business"]));
    tap(&mut rt, "method-oauth-business");
    assert_eq!(count(&rt, START), 1, "the waiting agent is used");
    assert_eq!(sent(&rt, AUTH), json!({ "agentId": "old", "methodId": "oauth-business" }));

    let mut rt = opened();
    save(&mut rt, json!([]));
    edit(&mut rt, |s| s.accounts_sign_in(target()));
    tap(&mut rt, "method-oauth-personal");
    assert!(says(&rt, "this can take up to a minute on Windows"));
    answer(&mut rt, START, old_server(&["oauth-personal"]));
    assert_eq!(count(&rt, START), 1);
    refuse(&mut rt, AUTH, "no");
    assert!(present(&rt, "method-oauth-personal") && !present(&rt, "method-oauth-business"));
}

#[test]
fn closing_the_dialog_stops_the_old_server_it_started() {
    let mut rt = opened();
    save(&mut rt, json!([]));
    edit(&mut rt, |s| s.accounts_sign_in(target()));
    answer(&mut rt, START, old_server(&["oauth-personal"]));
    tap(&mut rt, "cancel");
    assert_eq!(sent(&rt, KILL), json!({ "agentId": "old" }));
}

#[test]
fn without_a_saved_config_the_host_resolves_the_agent() {
    let mut rt = opened();
    on_local_host(&mut rt);
    edit(&mut rt, |s| s.accounts_check_usage("default".into()));
    assert_eq!(sent(&rt, W::CheckAntigravityUsage), json!({ "accountId": "default" }));
    edit(&mut rt, |s| s.accounts_sign_in(target()));
    tap(&mut rt, "method-oauth-personal");
    assert_eq!(sent(&rt, START), json!({ "accountId": "default" }));
    refuse(&mut rt, START, "The Antigravity agent is not installed on this host.");
    rt.settle_all();
    rt.frame(0.5);
    tap(&mut rt, "open-agents");
    assert!(rt.state.accounts_ui.sign_in.is_none());
    assert_eq!(rt.state.settings_page().id, model::settings::agents::PAGE);
}

fn with_catalog_read() -> Runtime<State> {
    let mut rt = runtime_at((1280.0, 800.0));
    edit(&mut rt, |s| {
        s.session.host = Some(crate::host::Host::quiet());
        s.open_settings(Some(crate::settings_accounts::PAGE));
    });
    assert_eq!(count(&rt, W::ListAcpCatalog), 1, "opening Accounts loads the catalog");
    rt
}

#[test]
fn add_goes_on_with_a_ready_catalog_entry() {
    let mut rt = with_catalog_read();
    add_flow(&mut rt);
    assert_eq!(count(&rt, W::AddAntigravityAccount), 0, "the catalog answers first");
    answer(&mut rt, W::ListAcpCatalog, catalog(true));
    assert_eq!(sent(&rt, W::AddAntigravityAccount), json!({ "name": "Work" }));
}

#[test]
fn add_without_an_agent_creates_nothing_and_offers_the_install() {
    let mut rt = with_catalog_read();
    add_flow(&mut rt);
    answer(&mut rt, W::ListAcpCatalog, catalog(false));
    assert!(present(&rt, "agent-missing") && !present(&rt, "continue"));
    edit(&mut rt, State::accounts_submit_name);
    assert_eq!(count(&rt, W::AddAntigravityAccount), 0);
    rt.settle_all();
    rt.frame(0.5);
    tap(&mut rt, "open-agents");
    assert!(rt.state.accounts_ui.add.is_none());
    assert_eq!(rt.state.settings_page().id, model::settings::agents::PAGE);
}

#[test]
fn add_reads_a_failed_catalog_again() {
    let mut rt = with_catalog_read();
    add_flow(&mut rt);
    refuse(&mut rt, W::ListAcpCatalog, "down");
    assert!(says(&rt, "could not check whether the Antigravity agent is installed"));
    tap(&mut rt, "continue");
    assert_eq!(count(&rt, W::ListAcpCatalog), 2);
    answer(&mut rt, W::ListAcpCatalog, catalog(true));
    assert_eq!(count(&rt, W::AddAntigravityAccount), 1);
}

#[test]
fn a_remote_host_signs_in_with_a_pasted_code_or_url() {
    for pasted in ["4/0AbCd-ef", "https://antigravity.google/oauth-callback?code=4/0AbCd"] {
        let mut rt = dialog(false, false);
        assert!(!present(&rt, "method-code"), "the code flow is the main one here");
        assert!(says(&rt, "personal Google accounts only") && !says(&rt, "personal and Gemini Enterprise"));
        tap(&mut rt, "method-oauth-personal");
        assert_eq!(sent(&rt, START)["link"], json!(true));
        code_prompt(&mut rt);
        assert!(says(&rt, "Authorization code or full URL") && says(&rt, "Cancel sign-in"));
        edit(&mut rt, |s| s.agent_auth_complete("ag".into()));
        assert_eq!(count(&rt, DELIVER), 0, "an empty code stays here");
        paste(&mut rt, &format!("  {pasted} "));
        tap(&mut rt, "complete");
        assert_eq!(sent(&rt, DELIVER), json!({ "agentId": "ag", "url": pasted }));
        refuse(&mut rt, DELIVER, "That is not a sign-in code.");
        assert!(toasted(&rt, "That is not a sign-in code.") && present(&rt, "redirect"));
        tap(&mut rt, "complete");
        answer(&mut rt, DELIVER, json!({ "status": 200 }));
        assert!(!present(&rt, "redirect") && rt.state.agent_auth.browsers.is_empty());
        assert!(says(&rt, "Checking the code"));
        answer(&mut rt, AUTH, json!({}));
        answer(&mut rt, LIST, listed(json!(true)));
        assert!(toasted(&rt, "Default is signed in"));
    }
}

#[test]
fn a_remote_host_also_offers_its_browser_for_enterprise() {
    assert!(!present(&dialog(true, false), "method-host-browser"));
    let mut rt = dialog(false, false);
    tap(&mut rt, "method-host-browser");
    assert_eq!(sent(&rt, START).get("link"), None);
    answer(&mut rt, START, spawn_reply("ag", "oauth-personal"));
    assert_eq!(sent(&rt, AUTH), json!({ "agentId": "ag", "methodId": "oauth-personal" }));
}

#[test]
fn a_local_host_offers_the_code_flow() {
    let mut rt = dialog(true, false);
    assert!(says(&rt, "Sign in with a code"));
    tap(&mut rt, "method-code");
    assert_eq!(sent(&rt, START)["link"], json!(true));
    code_prompt(&mut rt);
    paste(&mut rt, "abc");
    tap(&mut rt, "complete");
    refuse(&mut rt, AUTH, "Antigravity did not accept that code.");
    answer(&mut rt, DELIVER, json!({ "status": 200 }));
    assert_eq!(sign(&rt).error.as_deref(), Some("Antigravity did not accept that code."));
    assert!(!toasted(&rt, "Redirect delivered. Finishing sign-in."));
}

#[test]
fn cancel_stops_a_running_sign_in_and_ignores_its_reply() {
    for late in [Ok(json!({})), Err(refused("The sign-in was cancelled."))] {
        let mut rt = running();
        agents_delta(&mut rt, json!({ "event": "browser_open_request", "payload": { "agentId": "ag", "url": "https://accounts.google.com/o" } }));
        edit(&mut rt, |s| s.agent_auth_dismiss("ag".into()));
        tap(&mut rt, "cancel");
        assert_eq!(sent(&rt, KILL), cancelled());
        assert!(rt.state.accounts_ui.sign_in.is_none());
        agents_delta(&mut rt, json!({ "event": "browser_open_request", "payload": { "agentId": "ag", "url": "https://accounts.google.com/late" } }));
        assert!(rt.state.session.chat.acp.pending_sign_in.is_empty(), "a late prompt stays hidden");
        edit(&mut rt, |s| s.accounts_sign_in(target()));
        let (call, _) = last(&rt, AUTH);
        reply(&mut rt, call, late);
        assert_eq!(sign(&rt), AgentSignIn::new(target()), "the new dialog is untouched");
        assert!(!toasted(&rt, "Could not send your message"));
    }
}

#[test]
fn a_codex_sign_in_can_be_cancelled() {
    let mut rt = opened();
    with_agent_configs(&mut rt);
    edit(&mut rt, |s| s.accounts_sign_in(Target { provider: Provider::Codex, ..target() }));
    tap(&mut rt, "method-chat-gpt");
    assert_eq!(sent(&rt, W::StartCodexAccountLogin).get("link"), None);
    answer(&mut rt, W::StartCodexAccountLogin, spawn_reply("ag", "chat-gpt"));
    tap(&mut rt, "cancel");
    assert_eq!(sent(&rt, KILL)["agentId"], json!("ag"));
    assert!(!sign(&rt).running(), "Codex goes back to the method pick");
}

#[test]
fn a_late_start_reply_does_not_join_the_next_attempt() {
    let mut rt = adding();
    tap(&mut rt, "method-oauth-personal");
    let (first, _) = last(&rt, START);
    tap(&mut rt, "cancel");
    assert!(matches!(step(&rt), Step::AgentSigning(sign) if !sign.running()), "back at the method pick");
    tap(&mut rt, "method-oauth-personal");
    reply(&mut rt, first, Ok(spawn_reply("ag", "oauth-personal")));
    assert_eq!(sent(&rt, KILL), cancelled());
    assert_eq!(count(&rt, AUTH), 0);
    answer(&mut rt, START, spawn_reply("ag2", "oauth-personal"));
    assert_eq!(sent(&rt, AUTH)["agentId"], json!("ag2"));
}

#[test]
fn dismissing_the_code_prompt_cancels_the_sign_in() {
    let mut rt = dialog(false, false);
    tap(&mut rt, "method-oauth-personal");
    code_prompt(&mut rt);
    tap(&mut rt, "dismiss");
    assert_eq!(sent(&rt, KILL), cancelled());
    assert!(rt.state.accounts_ui.sign_in.is_none());
    assert!(rt.state.session.chat.acp.pending_sign_in.is_empty());
}

#[test]
fn the_client_gives_up_after_eleven_minutes() {
    let mut rt = running();
    let began = rt.state.now;
    edit(&mut rt, |s| {
        let (_, wake) = s.accounts_tick(began + 600.0, true);
        assert!(wake.is_some());
        assert!(s.accounts_ui.sign_in.as_ref().unwrap().running(), "the host's 10 minutes come first");
        assert!(s.accounts_tick(began + 661.0, true).0);
    });
    assert_eq!(sent(&rt, KILL), cancelled());
    assert!(sign(&rt).error.unwrap().contains("took too long"));
    answer(&mut rt, AUTH, json!({}));
    assert!(!sign(&rt).running());
}

#[test]
fn signing_in_again_signs_out_first() {
    for (pick, link) in [("method-oauth-personal", false), ("method-code", true)] {
        signs_out_first(pick, link);
    }
}

fn signs_out_first(pick: &str, link: bool) {
    let mut rt = dialog(true, true);
    assert!(says(&rt, "signs out the current login"));
    tap(&mut rt, pick);
    let mut spawned = spawn_reply("ag", "oauth-personal");
    spawned["link"] = json!(link);
    answer(&mut rt, START, spawned);
    assert_eq!(sent(&rt, W::LogoutAgent), json!({ "agentId": "ag" }));
    assert_eq!(count(&rt, AUTH), 0);
    answer(&mut rt, W::LogoutAgent, json!({}));
    assert_eq!(sent(&rt, AUTH)["agentId"], json!("ag"));
    refuse(&mut rt, AUTH, "no");
    assert!(!present(&rt, "sign-out-notice"), "the old login is already gone");
}

#[test]
fn a_failed_or_cancelled_sign_out_starts_no_sign_in() {
    let mut rt = dialog(true, true);
    tap(&mut rt, "method-oauth-personal");
    answer(&mut rt, START, spawn_reply("ag", "oauth-personal"));
    refuse(&mut rt, W::LogoutAgent, "busy");
    assert!(sign(&rt).error.unwrap().contains("could not sign out the current login: busy"));
    tap(&mut rt, "method-oauth-personal");
    answer(&mut rt, START, spawn_reply("ag", "oauth-personal"));
    tap(&mut rt, "cancel");
    assert_eq!(sent(&rt, KILL), cancelled());
    answer(&mut rt, W::LogoutAgent, json!({}));
    assert_eq!(count(&rt, AUTH), 0);
}

fn open_chat(s: &mut State, config: &str, chat: &str, project: &str) {
    let launch = crate::launch::Launch {
        project_id: project.into(),
        pane: None,
        spawn: Value::Null,
        worktree_progress: None,
        worktree: None,
        handoff: None,
        replaces: None,
        config_id: config.into(),
        cwd: format!("/w/{project}"),
        send: ui::composer::Send::Text { text: String::new() },
        saved: None,
    };
    s.install_launched_chat(chat, &format!("agent-{chat}"), &launch);
    s.session.workspace.step(model::workspace::Event::AddAgentChatTab(chat.into(), None));
    s.sync_chats();
    // A busy chat keeps its restart queued, where the test can see it.
    s.session.chat.acp.sessions.get_mut(chat).unwrap().active_turn = true;
}

/// Removes "work" and returns the chats queued for a restart.
fn removed(p: Provider, default: &str, projects: Value, chats: Value, moved: Value) -> Vec<String> {
    let config = model::settings::account_chip::config_for(p);
    let mut s = crate::tests::loaded();
    s.agents_loaded(Some(json!([{ "id": config, "name": "Agent", "command": "agent" }])));
    let mut snapshot = listed(json!(true));
    snapshot["defaultAccountId"] = json!(default);
    snapshot["projectAccounts"] = projects;
    snapshot["chatAccounts"] = chats;
    s.account_group_mut(p).snapshot = Some(snapshot);
    s.sync_own_account_chats();
    for (chat, project) in [("a", "p-a"), ("a2", "p-a"), ("b", "p-b"), ("c", "p-c")] {
        open_chat(&mut s, config, chat, project);
    }
    s.accounts_open_remove(Target { provider: p, id: "work".into(), name: "Work".into() });
    s.accounts_confirm_remove();
    assert!(s.session.composer.account_chips.restarts.is_empty(), "nothing restarts before the host agrees");
    let kind = crate::settings_accounts::kind(p, crate::settings_accounts::Act::Remove);
    let call = s.session.sync.sent.iter().find_map(|c| match c {
        client::ws::Command::Call { call, kind: k, .. } if *k == kind => Some(*call),
        _ => None,
    });
    s.apply(client::ws::Output::Reply { call: call.unwrap(), result: Ok(Some(moved)) });
    s.session.composer.account_chips.restarts.keys().cloned().collect()
}

#[test]
fn removing_an_account_restarts_the_chats_it_moved() {
    // Codex has its own path (`codex_removal`).
    for p in [Provider::Claude, Provider::Antigravity] {
        let got = removed(p, "default", json!({ "p-a": "work" }), json!({ "a2": "work", "b": "work" }), json!({ "movedProjectIds": ["p-a"], "movedChatIds": ["a2", "b", "closed"] }));
        assert_eq!(got, ["a", "a2", "b"], "{p:?}");
    }
}

#[test]
fn removing_the_default_account_restarts_its_followers() {
    // Codex has its own path (`codex_removal`).
    for p in [Provider::Claude, Provider::Antigravity] {
        let got = removed(p, "work", json!({ "p-a": "default" }), json!({ "c": "default" }), json!({ "movedProjectIds": [], "movedChatIds": [] }));
        assert_eq!(got, ["b"], "{p:?}");
    }
}

/// Not a check: renders the Antigravity sign-in dialogs to `antigravity-sign-in-*.png` in
/// the temp dir, for the PR.
/// `RUST_MIN_STACK=33554432 cargo test -p troupe-app antigravity_sign_in_png -- --ignored --nocapture`
#[test]
#[ignore]
fn antigravity_sign_in_png() {
    fn shoot(rt: &mut Runtime<State>, key: &str, name: &str) {
        rt.pointer_move(0.0, 0.0);
        rt.frame(rt.state.now + 2.0);
        rt.frame(rt.state.now + 4.0);
        let px = rt.capture_subtree_pixels(key).unwrap_or_else(|e| panic!("{key}: {e:?}"));
        let (w, h) = px.size();
        let path = std::env::temp_dir().join(format!("antigravity-sign-in-{name}.png"));
        image::save_buffer(&path, &px.rgba(), w, h, image::ColorType::Rgba8).unwrap();
        println!("{}", path.display());
    }
    for (size_name, size) in [("desktop", (1280.0, 800.0)), ("phone", (390.0, 844.0))] {
        let page = || {
            let mut rt = runtime_at(size);
            rt.set_touch_controls(size_name == "phone");
            edit(&mut rt, |s| s.open_settings(Some(crate::settings_accounts::PAGE)));
            on_local_host(&mut rt);
            rt
        };
        let open = |signed_in: bool| {
            let mut rt = page();
            save(&mut rt, json!(["acp"]));
            answer(&mut rt, LIST, listed(json!(signed_in)));
            edit(&mut rt, |s| s.accounts_sign_in(target()));
            rt
        };
        shoot(&mut open(false), "account-sign-in-dialog", &format!("{size_name}-methods"));
        shoot(&mut open(true), "account-sign-in-dialog", &format!("{size_name}-again"));

        let mut rt = runtime_at(size);
        rt.set_touch_controls(size_name == "phone");
        edit(&mut rt, |s| s.open_settings(Some(crate::settings_accounts::PAGE)));
        save(&mut rt, json!(["acp"]));
        answer(&mut rt, LIST, listed(json!(false)));
        edit(&mut rt, |s| s.accounts_sign_in(target()));
        shoot(&mut rt, "account-sign-in-dialog", &format!("{size_name}-remote"));

        let mut rt = open(false);
        edit(&mut rt, State::accounts_pick_code_sign_in);
        let mut spawned = spawn_reply("ag", "oauth-personal");
        spawned["link"] = json!(true);
        answer(&mut rt, START, spawned);
        agents_delta(&mut rt, json!({ "event": "browser_open_request", "payload": {
            "agentId": "ag", "pasteCode": true, "agentName": "Antigravity",
            "url": "https://accounts.google.com/o/oauth2/auth?access_type=offline&client_id=example&response_type=code" } }));
        paste(&mut rt, "4/0Aexample-code");
        shoot(&mut rt, "agent-auth-browser-ag-dialog", &format!("{size_name}-code"));

        let mut rt = page();
        answer(&mut rt, LIST, listed(json!(false)));
        edit(&mut rt, |s| {
            s.acp_catalog_fetched(Ok(catalog(false)));
            s.accounts_open_add(Provider::Antigravity);
            s.accounts_ui.add.as_mut().unwrap().name = TextEdit::new("Home");
        });
        shoot(&mut rt, "account-add-dialog", &format!("{size_name}-missing-agent"));
    }
}
