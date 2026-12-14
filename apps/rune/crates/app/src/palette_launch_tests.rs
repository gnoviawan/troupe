use client::terminal::{Command as TermCommand, Output as TermOutput};
use client::{Config, HostLocalCredential};
use model::prefs::EnvVar;
use serde_json::{Value, json};
use troupe_protocol::terminal::WebTerminalRequestType;

use crate::project_secrets::SecretCall;

use crate::State;
use crate::tests::{read_reply, showing_alpha};

/// Alpha shown, with two saved terminal profiles.
fn with_profiles() -> State {
    let mut s = showing_alpha();
    s.apply(read_reply(8, Value::Null));
    s.apply(read_reply(9, Value::Null));
    s.settings_loaded(Ok(Some(json!({
        "defaultShell": "/bin/sh",
        "terminalProfiles": [
            { "id": "node", "name": "Node dev", "shell": "/bin/zsh", "args": ["-l"], "cwd": "/w/alpha/web", "env": { "NODE_ENV": "development" } },
            { "id": "plain", "name": "Plain", "shell": "", "args": [], "cwd": "", "env": {} }
        ]
    }))));
    s.session.terms.sent.clear();
    s
}

/// The spawn requests sent so far: (call, payload).
fn spawns(s: &State) -> Vec<(u64, Value)> {
    s.session.terms
        .sent
        .iter()
        .filter_map(|c| match c {
            TermCommand::Call { call, kind: WebTerminalRequestType::Spawn, payload, .. } => Some((*call, payload.clone())),
            _ => None,
        })
        .collect()
}

fn toast_titles(s: &State) -> Vec<String> {
    s.toasts.visible().iter().map(|t| t.title.clone()).collect()
}

/// Answers spawn `call` with terminal `id`; the tab title it takes.
fn spawned_name(s: &mut State, call: u64, id: &str) -> Option<String> {
    s.terminal_output(TermOutput::Reply {
        call,
        result: Ok(json!({ "id": id, "shell": "zsh", "cwd": "/w/alpha", "pid": 10, "cols": 80, "rows": 24, "claim": "c" })),
    });
    s.session.terms.names.get(id).cloned()
}

fn desktop_host(s: &mut State) {
    s.first_run.config = Some(Config {
        base_url: "http://localhost".into(),
        token: None,
        device_id: "device".into(),
        client_instance_id: "client".into(),
        seed: 0,
        expected_host_id: None,
        host_local: Some(HostLocalCredential::new(|| None)),
        device: None,
    });
}

fn ssh_hosts() -> Vec<model::ssh::Profile> {
    serde_json::from_value(json!([
        { "id": "p1", "name": "prod", "host": "prod.example", "port": 22, "username": "deploy", "authMethod": "key", "portForwards": [] }
    ]))
    .unwrap()
}

#[test]
fn a_profile_row_opens_its_shell_args_folder_and_env_under_its_name() {
    let mut s = with_profiles();
    s.run_command("terminal-profile-node");
    assert!(toast_titles(&s).is_empty(), "no placeholder toast: {:?}", toast_titles(&s));
    let sent = spawns(&s);
    assert_eq!(sent.len(), 1, "one spawn");
    let (call, payload) = &sent[0];
    assert_eq!(payload["program"], "/bin/zsh", "a shell with args spawns as a program");
    assert_eq!(payload["args"], json!(["-l"]));
    assert_eq!(payload["cwd"], "/w/alpha/web");
    assert_eq!(payload["env"], json!({ "NODE_ENV": "development" }));
    assert_eq!(payload["projectId"], "p-a");
    assert_eq!(spawned_name(&mut s, *call, "pty-9").as_deref(), Some("Node dev"), "the tab takes the profile's name");
}

#[test]
fn an_empty_profile_falls_back_to_the_default_shell_and_the_project_folder() {
    let mut s = with_profiles();
    s.run_command("terminal-profile-plain");
    let sent = spawns(&s);
    assert_eq!(sent.len(), 1);
    let payload = &sent[0].1;
    assert_eq!(payload["shell"], "/bin/sh", "the app's default shell");
    assert!(payload.get("program").is_none() && payload.get("env").is_none(), "{payload}");
    assert_eq!(payload["cwd"], "/w/alpha");
}

fn project_with_a_secret(s: &mut State) {
    let project = s.session.projects.store.projects.iter_mut().find(|p| p.id == "p-a").unwrap();
    project.client.env_vars = Some(vec![
        EnvVar { key: "PATH".into(), value: "/opt/bin".into(), is_secret: None },
        EnvVar { key: "TOKEN".into(), value: "[REDACTED]".into(), is_secret: Some(true) },
    ]);
}

#[test]
fn a_launch_gets_the_loaded_secret_and_not_the_placeholder() {
    let mut s = with_profiles();
    project_with_a_secret(&mut s);
    s.run_command("launch-agent");
    let payload = spawns(&s).remove(0).1;
    assert_eq!(payload["env"]["PATH"], "/opt/bin");
    assert!(
        payload["env"].get("TOKEN").is_none(),
        "an unloaded secret is not passed as the placeholder: {}",
        payload["env"]
    );
    s.session.terms.sent.clear();
    s.project_secret_replied(
        SecretCall::Load { project_id: "p-a".into(), key: "TOKEN".into() },
        Ok(json!("raw-secret")),
    );
    s.run_command("launch-agent");
    let payload = spawns(&s).remove(0).1;
    assert_eq!(payload["env"]["TOKEN"], "raw-secret", "a loaded secret is the keychain value");
    assert_eq!(payload["env"]["PATH"], "/opt/bin");
    s.session.terms.sent.clear();
    s.run_command("terminal-profile-plain");
    let payload = spawns(&s).remove(0).1;
    assert_eq!(payload["env"]["TOKEN"], "raw-secret", "a profile terminal gets the same value");
}

#[test]
fn launch_agent_starts_the_first_cli_agent_in_the_active_pane() {
    let mut s = with_profiles();
    s.run_command("launch-agent");
    assert!(toast_titles(&s).is_empty(), "no placeholder toast: {:?}", toast_titles(&s));
    let sent = spawns(&s);
    assert_eq!(sent.len(), 1, "one spawn");
    let (call, payload) = &sent[0];
    assert_eq!(payload["program"], "claude");
    assert_eq!(payload["args"], json!([]));
    assert_eq!(payload["kind"], "agent");
    assert_eq!(payload["cwd"], "/w/alpha");
    assert_eq!(spawned_name(&mut s, *call, "pty-7").as_deref(), Some("Claude Code"));
}

#[test]
fn saved_ssh_hosts_are_palette_rows_on_the_desktop_app_and_open_a_session() {
    let mut s = showing_alpha();
    s.ssh.model.set_profiles(ssh_hosts());
    let ids = |s: &State| crate::palette::rows(s, false).into_iter().map(|r| r.id).collect::<Vec<_>>();
    assert!(!ids(&s).contains(&"ssh-p1".to_owned()), "a server the client is not local to has no SSH rows");
    desktop_host(&mut s);
    let row = crate::palette::rows(&s, false).into_iter().find(|r| r.id == "ssh-p1").expect("the SSH row");
    assert_eq!((row.label.as_str(), row.description.as_deref()), ("SSH: prod", Some("deploy@prod.example")));
    assert_eq!(row.category, model::settings::palette::Category::Tools);
    s.run_command("ssh-p1");
    assert!(toast_titles(&s).is_empty(), "no placeholder toast: {:?}", toast_titles(&s));
    assert_eq!(s.ssh.model.sessions.iter().map(|x| x.profile_id.as_str()).collect::<Vec<_>>(), ["p1"], "a session opens for the host");
}

#[test]
fn new_browser_tab_is_a_desktop_row_only() {
    let mut s = showing_alpha();
    let has = |s: &State| crate::palette::rows(s, false).iter().any(|r| r.id == "new-browser-tab");
    assert!(has(&s), "the desktop app offers it");
    s.shortcuts.platform.desktop = false;
    assert!(!has(&s), "the web client cannot open browser tabs");
}

/// Fails spawn `call` with `message`.
fn spawn_fails(s: &mut State, call: u64, message: &str) {
    s.terminal_output(TermOutput::Reply {
        call,
        result: Err(client::terminal::TermError { code: "SPAWN_FAILED".into(), message: message.into() }),
    });
}

fn toast_descriptions(s: &State) -> Vec<Option<String>> {
    s.toasts.visible().iter().map(|t| t.description.clone()).collect()
}

#[test]
fn a_failed_launch_agent_toasts_the_error_as_react_does() {
    let mut s = with_profiles();
    s.run_command("launch-agent");
    let call = spawns(&s)[0].0;
    spawn_fails(&mut s, call, "claude: command not found");
    assert_eq!(toast_titles(&s), ["claude: command not found"]);
    assert_eq!(toast_descriptions(&s), [None]);

    let mut s = with_profiles();
    s.run_command("launch-agent");
    let call = spawns(&s)[0].0;
    spawn_fails(&mut s, call, "");
    assert_eq!(toast_titles(&s), ["Failed to launch agent"], "an empty error falls back");
}

#[test]
fn a_failed_profile_says_it_could_not_open_the_profile() {
    let mut s = with_profiles();
    s.run_command("terminal-profile-node");
    let call = spawns(&s)[0].0;
    spawn_fails(&mut s, call, "no such shell");
    assert_eq!(toast_titles(&s), ["Could not open Node dev"]);
    assert_eq!(toast_descriptions(&s), [Some("no such shell".to_owned())]);
    assert!(s.session.terms.spawn_failures.is_empty(), "the failure is forgotten once shown");
}

#[test]
fn a_plain_new_terminal_keeps_the_generic_failure_toast() {
    let mut s = with_profiles();
    let call = s.spawn_terminal_with(None, None, None).expect("a spawn");
    spawn_fails(&mut s, call, "pty exhausted");
    assert_eq!(toast_titles(&s), ["Couldn't open a terminal"]);
}
