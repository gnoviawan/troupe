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
fn the_login_terminal_opens_as_a_named_tab_and_exit_zero_authenticates_then_reads_the_models_again() {
    let (mut s, host) = opened();
    assert_eq!(s.session.terms.names.get("pty-1").map(String::as_str), Some("Sign in \u{2014} Devin"));
    assert!(s.session.terms.sessions.get("pty-1").is_some());
    assert!(authenticates(&s).is_empty(), "nothing signs in while the login runs");

    // The surface that pressed it is gone: the exit still signs in.
    s.draft_mut(&host).selector.reset();
    exit(&mut s, "pty-1", Some(0));
    s.login_terminal_tick();
    s.flush_chat();
    let auth = authenticates(&s);
    assert_eq!(auth.len(), 1);
    assert_eq!(auth[0].1, json!({ "agentId": AGENT, "methodId": "terminal-login" }));
    assert_eq!(s.agent_auth.login.method_of(AGENT), Some("terminal-login"), "busy until authenticate settles");
    s.selector_sign_in(&host, CONFIG, "terminal-login", None);
    assert_eq!(spawns(&s).len(), 1, "a press while authenticate runs opens nothing");

    let before = s.session.sync.sent.len();
    s.apply(client::ws::Output::Reply { call: auth[0].0, result: Ok(Some(json!({}))) });
    s.flush_chat();
    assert_eq!(s.agent_auth.login.method_of(AGENT), None, "the sign-in is over");
    let again = s.session.sync.sent[before..].iter().any(|c| matches!(c, WsCommand::Call { kind: WsRequestType::CreateSession | WsRequestType::SpawnAgent, .. }));
    assert!(again, "the agent starts again to read its models");
}

#[test]
fn a_failed_authenticate_after_exit_zero_still_reads_the_models_again() {
    let (mut s, _) = opened();
    exit(&mut s, "pty-1", Some(0));
    s.login_terminal_tick();
    let (call, _) = authenticates(&s).pop().expect("authenticate");
    let before = s.session.sync.sent.len();
    let refused = troupe_protocol::ws::WsError { code: "auth".into(), message: "refused".into(), details: None };
    s.apply(client::ws::Output::Reply { call, result: Err(refused) });
    s.flush_chat();
    assert_eq!(s.agent_auth.login.method_of(AGENT), None);
    let again = s.session.sync.sent[before..].iter().any(|c| matches!(c, WsCommand::Call { kind: WsRequestType::CreateSession | WsRequestType::SpawnAgent, .. }));
    assert!(again, "the credentials are already written, so the agent is prepared again");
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
    exit(&mut s, "pty-login", Some(0));
    s.login_terminal_tick();
    assert_eq!(authenticates(&s).len(), 1);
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
