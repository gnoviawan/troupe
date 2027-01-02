//! The terminal sign-in method end to end: press, spawn, exit, authenticate, read the models
//! again (`login-terminal-sign-in-store.test.ts`).

use client::terminal::{Command, Output};
use client::ws::Command as WsCommand;
use serde_json::{Value, json};
use troupe_protocol::terminal::{WebTerminalEventPayload, WebTerminalRequestType};
use troupe_protocol::ws::WsRequestType;

use crate::State;
use crate::composer::Host;
use crate::tests::showing_alpha;

const CONFIG: &str = "agent-1";
const AGENT: &str = "agent-live";
const KEY: &str = "agent-1\0/w/alpha\0project\0p-a";

/// A saved `agent-1` running as `agent-live` in `p-a`'s folder, advertising a terminal method
/// and an agent method.
fn signed_out() -> (State, Host) {
    let mut s = showing_alpha();
    // Its workspace record and terminal layout are read: the project is shown, so a spawned
    // terminal gets its tab.
    s.apply(crate::tests::read_reply(8, Value::Null));
    s.apply(crate::tests::read_reply(9, Value::Null));
    s.agents_loaded(Some(json!([{ "id": CONFIG, "name": "Devin", "command": "devin", "args": ["acp"], "env": { "HOME_HINT": "$P", "EMPTY": "" } }])));
    s.session.projects.store.projects[0].client.env_vars = Some(vec![
        model::prefs::EnvVar { key: "P".into(), value: "from-project".into(), is_secret: None },
        model::prefs::EnvVar { key: "KEEP".into(), value: "1".into(), is_secret: None },
    ]);
    s.session.chat.acp.config_to_live_agent.insert(KEY.into(), json!(AGENT));
    s.session.chat.acp.agents.insert(
        AGENT.into(),
        json!({ "id": AGENT, "capabilities": {}, "authMethods": [
            { "id": "terminal-login", "name": "Sign in in a terminal", "type": "terminal", "args": ["--login"], "env": { "KEEP": "from-method" } },
            { "id": "browser", "name": "Sign in with browser", "type": "agent" },
            { "id": "env", "name": "Set a variable", "type": "env_var" }
        ] }),
    );
    (s, Host::Launcher("p-a".into()))
}

fn spawns(s: &State) -> Vec<(u64, Value)> {
    s.session.terms
        .sent
        .iter()
        .filter_map(|c| match c {
            Command::Call { call, kind: WebTerminalRequestType::Spawn, payload, .. } => Some((*call, payload.clone())),
            _ => None,
        })
        .collect()
}

fn authenticates(s: &State) -> Vec<(u64, Value)> {
    s.session.sync
        .sent
        .iter()
        .filter_map(|c| match c {
            WsCommand::Call { call, kind: WsRequestType::AuthenticateAgent, payload, .. } => Some((*call, payload.clone())),
            _ => None,
        })
        .collect()
}

fn toasts(s: &State) -> Vec<String> {
    s.toasts.visible().iter().map(|t| t.title.clone()).collect()
}

fn spawn_reply(s: &mut State, call: u64, id: &str) {
    s.terminal_output(Output::Reply {
        call,
        result: Ok(json!({ "id": id, "shell": "/usr/bin/devin", "cwd": "/w/alpha", "pid": 7, "cols": 80, "rows": 24, "claim": "c" })),
    });
}

fn exit(s: &mut State, id: &str, code: Option<i32>) {
    s.terminal_output(Output::Event(WebTerminalEventPayload::Exit { terminal_id: id.into(), exit_code: code, signal: None }));
}

/// Presses the terminal method and answers its spawn as `pty-1`.
fn opened() -> (State, Host) {
    let (mut s, host) = signed_out();
    s.selector_sign_in(&host, CONFIG, "terminal-login", None);
    let (call, _) = spawns(&s).pop().expect("the login terminal spawns");
    spawn_reply(&mut s, call, "pty-1");
    s.login_terminal_tick();
    (s, host)
}

#[test]
fn pressing_a_terminal_method_spawns_the_agent_with_the_methods_args_and_env() {
    let (mut s, host) = signed_out();
    s.selector_sign_in(&host, CONFIG, "terminal-login", None);

    let sent = spawns(&s);
    assert_eq!(sent.len(), 1);
    let payload = &sent[0].1;
    assert_eq!(payload["program"], "devin");
    assert_eq!(payload["args"], json!(["acp", "--login"]), "the method's args follow the configured argv");
    assert_eq!(payload["cwd"], "/w/alpha");
    assert_eq!(payload["projectId"], "p-a");
    assert_eq!(payload["kind"], "shell");
    assert_eq!(
        payload["env"],
        json!({ "P": "from-project", "KEEP": "from-method", "HOME_HINT": "from-project" }),
        "project env, then the config's ($NAME reads the project, empty drops), then the method's"
    );
    assert!(toasts(&s).is_empty(), "no \"cannot open\" toast");
    assert_eq!(s.agent_auth.login.method_of(AGENT), Some("terminal-login"));

    s.selector_sign_in(&host, CONFIG, "terminal-login", None);
    assert_eq!(spawns(&s).len(), 1, "a second press opens no second terminal");
}

#[test]
fn the_login_spawn_is_ledgered_so_the_host_accepts_its_command_id() {
    let (mut s, host) = signed_out();
    s.selector_sign_in(&host, CONFIG, "terminal-login", None);

    let ledgered: Vec<bool> = s.session.terms
        .sent
        .iter()
        .filter_map(|c| match c {
            Command::Call { kind: WebTerminalRequestType::Spawn, ledgered, .. } => Some(*ledgered),
            _ => None,
        })
        .collect();
    assert_eq!(ledgered, vec![true], "the host rejects an unledgered spawn with INVALID_COMMAND_ID");
}

#[test]
fn the_login_terminal_opens_as_a_named_tab_and_exit_zero_reconnects_then_reads_the_models_again() {
    let (mut s, host) = opened();
    assert_eq!(s.session.terms.names.get("pty-1").map(String::as_str), Some("Sign in \u{2014} Devin"));
    assert!(s.session.terms.sessions.get("pty-1").is_some());
    assert!(authenticates(&s).is_empty(), "nothing signs in while the login runs");

    // The surface that pressed it is gone: the exit still signs in.
    s.draft_mut(&host).selector.reset();
    let before = s.session.sync.sent.len();
    exit(&mut s, "pty-1", Some(0));
    s.login_terminal_tick();
    s.flush_chat();
    // ACP terminal auth (#2951): no `authenticate`; the old process is detached so a fresh
    // one initializes with the new credentials.
    assert!(authenticates(&s).is_empty(), "a terminal method is never sent to authenticate");
    assert_eq!(s.agent_auth.login.method_of(AGENT), None, "the sign-in is over");
    assert!(!s.session.chat.acp.config_to_live_agent.contains_key(KEY), "the old process is no longer reused");
    assert_eq!(
        s.session.chat.acp.credential_epoch(CONFIG, "p-a"),
        1,
        "the credential epoch moved, so a warm spawn from before the login is not joined"
    );
    assert!(
        s.session.chat.acp.config_to_live_agent.keys().any(|k| k.starts_with(KEY) && k.ends_with(AGENT)),
        "it stays resolvable under a detached key"
    );
    let again = s.session.sync.sent[before..].iter().any(|c| matches!(c, WsCommand::Call { kind: WsRequestType::CreateSession | WsRequestType::SpawnAgent, .. }));
    assert!(again, "the agent starts again to read its models");
}

#[test]
fn a_non_zero_exit_toasts_and_a_new_press_opens_a_new_terminal() {
    let (mut s, host) = opened();
    exit(&mut s, "pty-1", Some(3));
    s.login_terminal_tick();
    assert_eq!(toasts(&s), ["Devin sign-in exited with code 3."]);
    assert!(authenticates(&s).is_empty());
    assert_eq!(s.agent_auth.login.method_of(AGENT), None);
    s.selector_sign_in(&host, CONFIG, "terminal-login", None);
    assert_eq!(spawns(&s).len(), 2);
}

#[test]
fn an_exit_that_lands_before_the_spawn_is_noticed_is_still_handled() {
    let (mut s, host) = signed_out();
    s.selector_sign_in(&host, CONFIG, "terminal-login", None);
    let (call, _) = spawns(&s).pop().expect("spawn");
    spawn_reply(&mut s, call, "pty-1");
    exit(&mut s, "pty-1", Some(1));
    // The first tick that sees the new terminal finds it already exited.
    s.login_terminal_tick();
    assert_eq!(toasts(&s), ["Devin sign-in exited with code 1."]);
    assert_eq!(s.agent_auth.login.method_of(AGENT), None);
    s.selector_sign_in(&host, CONFIG, "terminal-login", None);
    assert_eq!(spawns(&s).len(), 2, "freed for another press");
}

#[test]
fn another_terminals_exit_does_not_sign_in() {
    let (mut s, _) = opened();
    s.session.terms.sessions.spawn(90, "p-a", None);
    spawn_reply(&mut s, 90, "pty-other");
    exit(&mut s, "pty-other", Some(0));
    s.login_terminal_tick();
    assert!(authenticates(&s).is_empty());
    assert_eq!(s.agent_auth.login.method_of(AGENT), Some("terminal-login"));
}

#[test]
fn a_spawn_the_host_refused_frees_the_agent() {
    let (mut s, host) = signed_out();
    s.selector_sign_in(&host, CONFIG, "terminal-login", None);
    let (call, _) = spawns(&s).pop().expect("spawn");
    let refused = client::terminal::TermError { code: "SPAWN_FAILED".into(), message: "no such program".into() };
    s.terminal_output(Output::Reply { call, result: Err(refused) });
    s.login_terminal_tick();
    assert_eq!(s.agent_auth.login.method_of(AGENT), None);
    assert_eq!(toasts(&s), ["Couldn't open a terminal"], "the terminal link says why");
    s.selector_sign_in(&host, CONFIG, "terminal-login", None);
    assert_eq!(spawns(&s).len(), 2);
}

#[test]
fn a_failed_spawn_releases_the_sign_in_and_leaves_another_terminal_alone() {
    let (mut s, host) = signed_out();
    s.selector_sign_in(&host, CONFIG, "terminal-login", None);
    let (call, _) = spawns(&s).pop().expect("spawn");
    // The user opens another terminal in the project while the login spawn is in flight; it
    // even runs the same program.
    s.session.terms.sessions.spawn(90, "p-a", None);
    spawn_reply(&mut s, 90, "pty-other");
    let refused = client::terminal::TermError { code: "SPAWN_FAILED".into(), message: "no such program".into() };
    s.terminal_output(Output::Reply { call, result: Err(refused) });
    s.login_terminal_tick();

    assert_eq!(s.agent_auth.login.method_of(AGENT), None, "the sign-in is released");
    assert_eq!(s.session.terms.names.get("pty-other"), None, "the other terminal is not renamed");
    assert!(s.session.terms.sessions.get("pty-other").is_some());
    exit(&mut s, "pty-other", Some(0));
    s.login_terminal_tick();
    assert!(authenticates(&s).is_empty(), "the other terminal's exit does not authenticate");
    s.selector_sign_in(&host, CONFIG, "terminal-login", None);
    assert_eq!(spawns(&s).len(), 2, "freed for another press");
}

#[test]
fn a_successful_spawn_attaches_only_its_own_terminal() {
    let (mut s, _) = signed_out();
    s.selector_sign_in(&Host::Launcher("p-a".into()), CONFIG, "terminal-login", None);
    let (call, _) = spawns(&s).pop().expect("spawn");
    // Another terminal opens first and is not the login's.
    s.session.terms.sessions.spawn(90, "p-a", None);
    spawn_reply(&mut s, 90, "pty-other");
    s.login_terminal_tick();
    assert_eq!(s.agent_auth.login.method_of(AGENT), Some("terminal-login"), "still waiting for its own reply");
    assert_eq!(s.session.terms.names.get("pty-other"), None);

    spawn_reply(&mut s, call, "pty-login");
    s.login_terminal_tick();
    assert_eq!(s.session.terms.names.get("pty-login").map(String::as_str), Some("Sign in \u{2014} Devin"));
    assert_eq!(s.session.terms.names.get("pty-other"), None);
    exit(&mut s, "pty-other", Some(0));
    s.login_terminal_tick();
    assert!(authenticates(&s).is_empty());
    assert_eq!(s.agent_auth.login.method_of(AGENT), Some("terminal-login"), "another terminal's exit does not sign in");
    exit(&mut s, "pty-login", Some(0));
    s.login_terminal_tick();
    assert!(authenticates(&s).is_empty(), "a terminal method is never sent to authenticate");
    assert_eq!(s.agent_auth.login.method_of(AGENT), None, "its own exit signs in");
}

#[test]
fn an_unloaded_secret_placeholder_is_not_sent_or_copied_through_a_reference() {
    let (mut s, host) = signed_out();
    s.agents_loaded(Some(json!([{ "id": CONFIG, "name": "Devin", "command": "devin", "env": { "COPIED": "$TOKEN" } }])));
    s.session.projects.store.projects[0].client.env_vars = Some(vec![
        model::prefs::EnvVar { key: "KEEP".into(), value: "1".into(), is_secret: None },
        model::prefs::EnvVar { key: "TOKEN".into(), value: "[REDACTED]".into(), is_secret: Some(true) },
    ]);
    s.selector_sign_in(&host, CONFIG, "terminal-login", None);
    let env = spawns(&s).pop().expect("spawn").1["env"].clone();
    assert_eq!(env, json!({ "KEEP": "from-method" }), "no placeholder, directly or through $TOKEN: {env}");
}

#[test]
fn a_loaded_secret_is_sent_as_its_value() {
    let (mut s, host) = signed_out();
    s.session.projects.store.projects[0].client.env_vars =
        Some(vec![model::prefs::EnvVar { key: "TOKEN".into(), value: "[REDACTED]".into(), is_secret: Some(true) }]);
    s.project_secret_replied(
        crate::project_secrets::SecretCall::Load { project_id: "p-a".into(), key: "TOKEN".into() },
        Ok(json!("raw-secret")),
    );
    s.selector_sign_in(&host, CONFIG, "terminal-login", None);
    let env = spawns(&s).pop().expect("spawn").1["env"].clone();
    assert_eq!(env["TOKEN"], "raw-secret");
}

#[test]
fn closing_the_login_tab_before_it_finishes_drops_the_sign_in_without_signing_in() {
    let (mut s, _) = opened();
    s.session.terms.sessions.close("pty-1");
    s.login_terminal_tick();
    assert_eq!(s.agent_auth.login.method_of(AGENT), None);
    assert!(authenticates(&s).is_empty());
}

#[test]
fn a_chat_with_no_project_says_a_terminal_sign_in_needs_one() {
    let (mut s, _) = signed_out();
    let host = Host::Chat("quick-chat".into());
    // Its agent is the live one for no project's folder.
    s.session.chat.acp.config_to_live_agent.insert("agent-1\0".into(), json!(AGENT));
    s.selector_sign_in(&host, CONFIG, "terminal-login", None);
    assert!(spawns(&s).is_empty());
    assert_eq!(toasts(&s), ["Devin signs in from a terminal, which needs a project. Sign in from a chat in a project first."]);
}

#[test]
fn guidance_methods_keep_the_unsupported_toast() {
    let (mut s, host) = signed_out();
    s.selector_sign_in(&host, CONFIG, "env", None);
    assert_eq!(toasts(&s), ["This sign-in method is not supported yet."]);
    assert!(spawns(&s).is_empty() && authenticates(&s).is_empty());
}

// ----- Sign in on a chat's error -----

const PI: &str = "acp-registry:pi-acp";
const SIGN_IN: &str = "chat-error-chat-1-sign-in";
const RETRY: &str = "chat-error-chat-1-retry";
const SAID: &str = "Authentication required: 401: Incorrect API key provided";

fn pi_agent(id: &str) -> Value {
    json!({ "id": id, "agentId": id, "capabilities": { "loadSession": true },
        "authMethods": [{ "id": "pi_terminal_login", "name": "Launch pi in the terminal", "type": "terminal", "args": ["--terminal-login"] }] })
}

fn waiting(s: &State, kind: WsRequestType) -> Option<(u64, Value)> {
    s.session.sync.sent.iter().rev().find_map(|c| match c {
        WsCommand::Call { call, kind: k, payload, .. } if *k == kind && s.session.sync.pending.contains_key(call) => Some((*call, payload.clone())),
        _ => None,
    })
}

fn answer(s: &mut State, kind: WsRequestType, result: Result<Value, troupe_protocol::ws::WsError>) -> Value {
    let (call, payload) = waiting(s, kind).unwrap_or_else(|| panic!("no {kind:?} waits"));
    s.apply(client::ws::Output::Reply { call, result: result.map(Some) });
    s.flush_chat();
    payload
}

/// A Pi chat whose turn failed with `message` and `code`, as the host reports it.
fn failed_chat(message: &str, code: i32) -> (rune::Runtime<State>, String) {
    let mut s = showing_alpha();
    s.apply(crate::tests::read_reply(8, Value::Null));
    s.apply(crate::tests::read_reply(9, Value::Null));
    s.agents_loaded(Some(json!([{ "id": PI, "name": "Pi", "command": "npx", "args": ["-y", "pi-acp@0.0.36"], "env": {} }])));
    s.chats_listed(Ok(Some(json!([{ "sessionId": "chat-1", "projectId": "p-a", "cwd": "/w/alpha", "title": "Plan",
        "stableAgentNamespace": format!("config:{PI}"), "discovered": false, "lastActivityAt": 5 }]))));
    s.install_chat("chat-1", json!({ "agentId": "a1", "turnActive": false, "cwd": "/w/alpha", "projectId": "p-a", "agentConfigId": PI }));
    let acp = &mut s.session.chat.acp;
    acp.agents.insert("a1".into(), pi_agent("a1"));
    acp.agent_status.insert("a1".into(), json!("connected"));
    acp.config_to_live_agent.insert(format!("{PI}\0/w/alpha\0project\0p-a"), json!("a1"));
    s.session.workspace.step(model::workspace::Event::AddAgentChatTab("chat-1".into(), None));
    s.sync_chats();
    s.acp_step(model::acp::Event::SendPrompt("chat-1".into(), "hello".into()));
    s.flush_chat();
    let turn = waiting(&s, WsRequestType::SendPrompt).expect("the prompt goes").1["turnId"].as_str().unwrap().to_owned();
    s.apply_chat_event(troupe_protocol::ws::WsEvent {
        sid: Some("chat-1".into()),
        seq: 3,
        kind: troupe_protocol::ws::WsEventType::PromptComplete,
        payload: json!({ "agentId": "a1", "sessionId": "chat-1", "stopReason": "error", "turnId": turn, "error": { "message": message, "code": code } }),
    });
    answer(&mut s, WsRequestType::SendPrompt, Err(troupe_protocol::ws::WsError { code: "not_implemented".into(), message: message.into(), details: None }));
    let mut rt = crate::tests::runtime_with(s, (1280.0, 800.0));
    rt.settle_all();
    rt.frame(0.1);
    (rt, turn)
}

fn act(rt: &mut rune::Runtime<State>, f: impl FnOnce(&mut State)) {
    rt.update(|s, _| {
        f(s);
        s.login_terminal_tick();
        s.flush_chat();
    });
    rt.settle_all();
    rt.frame(0.1);
}

fn end_login(rt: &mut rune::Runtime<State>, code: i32) {
    act(rt, |s| {
        let (call, _) = spawns(s).pop().expect("the login terminal spawns");
        spawn_reply(s, call, "pty-1");
        s.login_terminal_tick();
        exit(s, "pty-1", Some(code));
    });
}

#[test]
fn a_chats_auth_error_signs_in_through_the_terminal_and_reloads_the_chat() {
    use crate::tests::{present, tap};
    // The code alone says it is an auth error.
    let (mut rt, turn) = failed_chat("Configure a provider", -32000);
    assert!(present(&rt, RETRY), "Retry stays");
    tap(&mut rt, SIGN_IN);
    let sent = spawns(&rt.state);
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0].1["program"], "npx");
    assert_eq!(sent[0].1["args"], json!(["-y", "pi-acp@0.0.36", "--terminal-login"]));
    assert_eq!(sent[0].1["projectId"], "p-a");
    tap(&mut rt, SIGN_IN);
    assert_eq!(spawns(&rt.state).len(), 1, "a second press opens no second terminal");

    end_login(&mut rt, 0);
    assert_eq!(rt.state.session.chat.acp.credential_epoch(PI, "p-a"), 1);
    assert!(rt.state.session.chat.acp.is_reloading("chat-1"));
    assert!(waiting(&rt.state, WsRequestType::SpawnAgent).is_none(), "only the reload starts a process");
    act(&mut rt, |s| {
        assert_eq!(answer(s, WsRequestType::KillAgent, Ok(json!({})))["agentId"], "a1");
        let history = json!({
            "metadata": { "id": "chat-1", "agentId": "a1", "agentConfigId": PI, "cwd": "/w/alpha", "projectId": "p-a", "lastSeq": 3,
                "lastTurnError": { "stopReason": "error", "message": "Configure a provider", "code": -32000 } },
            "messages": [{ "id": format!("turn:{turn}"), "role": "user", "seq": 1, "timestamp": 1, "streaming": false, "blocks": [{ "type": "text", "text": "hello" }] }],
            "toolCalls": []
        });
        answer(s, WsRequestType::GetSessionPayloadTail, Ok(history));
        answer(s, WsRequestType::SpawnAgent, Ok(pi_agent("a2")));
        answer(s, WsRequestType::LoadSession, Ok(json!({})));
        s.session.workspace.step(model::workspace::Event::AddAgentChatTab("chat-1".into(), None));
    });
    assert_eq!(rt.state.session.chat.acp.sessions["chat-1"].agent_id, "a2");
    assert!(!present(&rt, SIGN_IN));
    assert!(waiting(&rt.state, WsRequestType::SendPrompt).is_none(), "the prompt waits for Retry");
    tap(&mut rt, RETRY);
    act(&mut rt, |_| {});
    assert_eq!(waiting(&rt.state, WsRequestType::SendPrompt).expect("Retry sends").1["agentId"], "a2");
}

#[test]
fn a_failed_login_from_a_chat_keeps_the_offer() {
    let (mut rt, _) = failed_chat(SAID, -32603);
    crate::tests::tap(&mut rt, SIGN_IN);
    end_login(&mut rt, 1);
    assert!(toasts(&rt.state).contains(&"Pi sign-in exited with code 1.".to_owned()));
    assert!(!rt.state.session.chat.acp.is_reloading("chat-1"));
    assert!(rt.state.chat_offers_terminal_sign_in("chat-1"));
}

#[test]
fn other_errors_of_a_chat_keep_only_retry() {
    let (rt, _) = failed_chat("Internal error", -32603);
    assert!(crate::tests::present(&rt, RETRY));
    assert!(!crate::tests::present(&rt, SIGN_IN));
}

#[test]
fn a_reload_after_sign_in_asks_first_while_background_work_runs() {
    let (mut rt, _) = failed_chat(SAID, -32000);
    let s = &mut rt.state;
    s.chat_terminal_sign_in_begin("chat-1");
    s.session.chat.acp.sessions.get_mut("chat-1").unwrap().background_commands = Some(json!({ "agentId": "a1", "commands": [{ "state": "running" }] }));
    let (call, _) = spawns(s).pop().unwrap();
    spawn_reply(s, call, "pty-1");
    exit(s, "pty-1", Some(0));
    s.login_terminal_tick();
    assert_eq!(s.agent_auth.login.confirming.as_deref(), Some("chat-1"));
    s.settle_reload_confirm(false);
    s.login_terminal_tick();
    assert_eq!(s.agent_auth.login.confirming, None);
    assert!(!s.session.chat.acp.is_reloading("chat-1"));
}

#[test]
fn chats_that_share_a_sign_in_ask_to_reload_one_at_a_time() {
    let (mut rt, _) = failed_chat(SAID, -32000);
    let s = &mut rt.state;
    s.install_chat("chat-2", json!({ "agentId": "a1", "turnActive": false, "cwd": "/w/alpha", "projectId": "p-a", "agentConfigId": PI }));
    s.chat_terminal_sign_in_begin("chat-1");
    s.agent_auth.login.runs.get_mut("a1").unwrap().chats.push("chat-2".into());
    for id in ["chat-1", "chat-2"] {
        s.session.chat.acp.sessions.get_mut(id).unwrap().background_commands = Some(json!({ "agentId": "a1", "commands": [{ "state": "running" }] }));
    }
    let (call, _) = spawns(s).pop().unwrap();
    spawn_reply(s, call, "pty-1");
    exit(s, "pty-1", Some(0));
    let asked = |s: &State| s.session.chat.lifecycle.reload_confirm.as_ref().map(|c| c.session_id.clone());
    s.login_terminal_tick();
    s.login_terminal_tick();
    assert_eq!(asked(s).as_deref(), Some("chat-1"));
    s.settle_reload_confirm(false);
    s.login_terminal_tick();
    assert_eq!(asked(s).as_deref(), Some("chat-2"));
    assert_eq!(s.agent_auth.login.confirming.as_deref(), Some("chat-2"));
    s.settle_reload_confirm(true);
    s.login_terminal_tick();
    assert!(s.session.chat.acp.is_reloading("chat-2"));
    assert!(!s.session.chat.acp.is_reloading("chat-1"));
}
