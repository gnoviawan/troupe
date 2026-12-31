use rune::{Runtime, TextEdit};
use client::{Config, HostLocalCredential};
use client::ws::{Command, Output};
use serde_json::{Value, json};
use troupe_protocol::ws::{WsRequestType, WsWatchName};

use crate::State;
use crate::ssh::{DELETE_HOST, REMOTE_CONFIRM, RemoteConfirm};
use crate::tests::{present, read_reply, runtime_with, showing_alpha, tap};

fn sent(s: &State, kind: WsRequestType) -> Vec<(u64, Value, bool)> {
    s.session.sync
        .sent
        .iter()
        .filter_map(|c| match c {
            Command::Call { call, kind: k, payload, ledgered } if *k == kind => Some((*call, payload.clone(), *ledgered)),
            _ => None,
        })
        .collect()
}

fn hosts() -> Vec<model::ssh::Profile> {
    serde_json::from_value(json!([
        { "id": "p1", "name": "prod", "host": "prod.example", "port": 22, "username": "deploy", "authMethod": "key", "portForwards": [] },
        { "id": "p2", "name": "stage", "host": "stage.example", "port": 2222, "username": "deploy", "authMethod": "agent", "portForwards": [] }
    ]))
    .unwrap()
}

fn with_hosts() -> State {
    let mut s = showing_alpha();
    s.ssh.model.set_profiles(hosts());
    s
}

fn ssh_workspace() -> Runtime<State> {
    let mut s = showing_alpha();
    let chat = json!({ "sessionId": "chat-1", "projectId": "p-a", "title": "How does the web client decide", "lastActivityAt": 0.0 });
    s.apply(Output::Reply { call: 6, result: Ok(Some(json!([chat]))) });
    s.apply(read_reply(8, Value::Null));
    s.apply(read_reply(9, Value::Null));
    s.install_new_chat("chat-0", "agent-1");
    s.session.workspace.step(model::workspace::Event::AddAgentChatTab("chat-0".into(), None));
    s.ssh.model.set_profiles(hosts());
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
    s.ssh.model.select_profile(Some("p1"));
    let rt = runtime_with(s, (1280.0, 800.0));
    assert!(present(&rt, "ssh-workspace"), "the SSH workspace owns the main area first");
    rt
}

fn project_tabs(s: &State) -> Vec<model::workspace::Tab> {
    model::workspace::leaves(s.session.workspace.root())
        .into_iter()
        .flat_map(|leaf| leaf.tabs.iter().cloned())
        .collect()
}

fn delta(s: &mut State, delta: Value) {
    s.apply(Output::WatchDelta { watch: WsWatchName::Ssh, scope: String::new(), delta });
}

#[test]
fn a_changed_host_key_from_the_watch_is_trusted_only_by_its_fingerprint() {
    let mut s = with_hosts();
    s.ssh_connect("p1");
    let (_, open, ledgered) = sent(&s, WsRequestType::SshSessionOpen).pop().expect("open sent");
    assert!(ledgered, "an open carries a command id");
    let attempt = open["request"]["sessionId"].as_str().unwrap().to_owned();
    delta(
        &mut s,
        json!({ "event": "host_key", "sessionId": attempt, "status": "changed", "host": "prod.example", "port": 22,
                "keyType": "ssh-ed25519", "fingerprint": "SHA256:new", "previousFingerprints": ["SHA256:old"] }),
    );
    let tab = s.ssh.model.active_tab.clone();
    let prompt = s.ssh.model.session(&tab).unwrap().host_key_prompt.clone().expect("the question shows");
    assert_eq!(prompt.previous_fingerprints, ["SHA256:old"]);

    s.ssh_answer_host_key_shown(&tab, &attempt, &prompt.fingerprint, true);
    let (_, answer, ledgered) = sent(&s, WsRequestType::SshSessionRespondHostKey).pop().unwrap();
    assert_eq!(answer, json!({ "sessionId": attempt, "trust": true, "fingerprint": "SHA256:new" }));
    assert!(ledgered);
}

#[test]
fn the_delete_host_confirm_deletes_the_host_it_named_when_it_opened() {
    let mut s = with_hosts();
    s.ssh_request_delete("p1");
    assert!(s.overlays.is_open(DELETE_HOST));
    // The selection moves while the confirm is open; the confirm still names prod.
    s.ssh.model.select_profile(Some("p2"));
    s.ssh_confirm_delete();
    let deletes = sent(&s, WsRequestType::SshDeleteProfile);
    assert_eq!(deletes.len(), 1);
    assert_eq!(deletes[0].1, json!({ "profileId": "p1" }));
    assert!(!s.overlays.is_open(DELETE_HOST));
    s.ssh_confirm_delete();
    assert_eq!(sent(&s, WsRequestType::SshDeleteProfile).len(), 1, "one confirm, one delete");
}

#[test]
fn a_remote_delete_acts_on_the_captured_entry_and_an_upload_over_a_file_asks_first() {
    let mut s = with_hosts();
    let entry = |name: &str| -> model::ssh::sftp::Entry {
        serde_json::from_value(json!({ "name": name, "path": format!("/home/{name}"), "entryType": "file", "size": 3,
                                      "permissions": 420, "modifiedAt": "", "owner": null }))
        .unwrap()
    };
    s.ssh.explorers.insert("c1".into(), crate::ssh::Explorer { cwd: "/home".into(), entries: vec![entry("a.txt"), entry("b.txt")], ..Default::default() });

    s.sftp_request_delete("c1", &entry("a.txt"));
    assert!(s.overlays.is_open(REMOTE_CONFIRM));
    s.sftp_confirm();
    let deletes = sent(&s, WsRequestType::SftpDelete);
    assert_eq!(deletes[0].1, json!({ "request": { "connectionId": "c1", "remotePath": "/home/a.txt" } }));
    assert!(deletes[0].2, "a delete is ledgered");

    s.sftp_upload("c1", vec!["/tmp/b.txt".into(), "/tmp/new.txt".into()]);
    assert!(matches!(&s.ssh.confirm, Some(RemoteConfirm::Replace { conflicts, .. }) if conflicts == &["b.txt"]));
    assert!(sent(&s, WsRequestType::SftpUpload).is_empty(), "nothing uploads before the confirm");
    s.sftp_confirm();
    let uploads: Vec<Value> = sent(&s, WsRequestType::SftpUpload).into_iter().map(|u| u.1["request"]["remotePath"].clone()).collect();
    assert_eq!(uploads, [json!("/home/b.txt"), json!("/home/new.txt")]);
    assert_eq!(s.ssh.model.transfers.len(), 2, "the tray shows both at once");
}

#[test]
fn a_typed_password_leaves_the_form_with_its_save() {
    let mut s = with_hosts();
    s.ssh_edit_host(Some("p1"));
    s.ssh.form.auth = "password".into();
    s.ssh.form.password = rune::TextEdit::new("hunter2");
    s.ssh_save_host(false);
    let (_, save, ledgered) = sent(&s, WsRequestType::SshSaveProfile).pop().unwrap();
    assert_eq!(save["profile"]["password"], "hunter2");
    assert!(!ledgered, "a save is idempotent and never ledgered with its secret");
    assert!(s.ssh.form.password.text.is_empty());
}

#[test]
fn closing_the_ssh_editor_clears_secrets_on_cancel_and_escape() {
    for escape in [false, true] {
        let mut s = with_hosts();
        s.ssh.form.password = TextEdit::new("secret");
        s.ssh.form.passphrase = TextEdit::new("passphrase");
        s.overlays.open(crate::ssh::EDITOR);
        if escape { s.close_top(); } else { s.close(crate::ssh::EDITOR); }
        assert!(s.ssh.form.password.text.is_empty());
        assert!(s.ssh.form.passphrase.text.is_empty());
    }
}

#[test]
fn an_upload_conflict_from_a_stale_listing_requires_explicit_replace() {
    let mut s = with_hosts();
    s.ssh.explorers.insert("c1".into(), crate::ssh::Explorer { cwd: "/home".into(), ..Default::default() });
    s.sftp_upload("c1", vec!["/tmp/new.txt".into()]);
    let (call, upload, _) = sent(&s, WsRequestType::SftpUpload).pop().unwrap();
    assert_eq!(upload["request"]["overwrite"], false);
    s.apply(Output::Reply { call, result: Err(troupe_protocol::ws::WsError {
        code: "SFTP_ALREADY_EXISTS".into(), message: "exists".into(), details: None,
    }) });
    assert!(s.overlays.is_open(REMOTE_CONFIRM));
    assert!(matches!(&s.ssh.confirm, Some(RemoteConfirm::Replace { conflicts, .. }) if conflicts == &["new.txt"]));
    s.sftp_confirm();
    let (_, replace, _) = sent(&s, WsRequestType::SftpUpload).pop().unwrap();
    assert_eq!(replace["request"]["overwrite"], true);
    assert_eq!(replace["request"]["remotePath"], "/home/new.txt");
}

#[test]
fn the_rails_new_chat_leaves_the_ssh_workspace_and_shows_the_launcher() {
    let mut rt = ssh_workspace();
    let pane = rt.state.session.workspace.tree().active_pane_id.clone();
    let launcher = ui::workspace::launcher_key(&pane);
    tap(&mut rt, "rail-new-chat");
    assert!(!rt.state.ssh.model.workspace_open, "the SSH workspace closes");
    assert!(!present(&rt, "ssh-workspace"), "the project workspace is visible again");
    assert!(present(&rt, &launcher), "the launcher is visible in the project pane");
}

#[test]
fn a_rail_chat_row_leaves_the_ssh_workspace_and_opens_its_tab() {
    let mut rt = ssh_workspace();
    tap(&mut rt, "rail-chat-chat-1");
    assert!(!rt.state.ssh.model.workspace_open, "the SSH workspace closes");
    assert!(!present(&rt, "ssh-workspace"), "the project workspace is visible again");
    assert!(
        project_tabs(&rt.state).iter().any(|tab| matches!(tab, model::workspace::Tab::AgentChat { session_id, .. } if session_id == "chat-1")),
        "chat-1 is open in the mounted project tree"
    );
}

#[test]
fn the_rails_canvas_leaves_the_ssh_workspace_and_opens_its_tab() {
    let mut rt = ssh_workspace();
    rt.update_if(|s, _| {
        s.new_chat.quick = Some(crate::new_chat::QuickView::Chat("chat-q".into()));
        true
    });
    tap(&mut rt, "rail-canvas");
    assert!(!rt.state.ssh.model.workspace_open, "the SSH workspace closes");
    assert_eq!(rt.state.new_chat.quick, None, "the quick chat view does not cover the canvas");
    assert!(!present(&rt, "ssh-workspace"), "the project workspace is visible again");
    assert!(
        project_tabs(&rt.state).iter().any(|tab| matches!(tab, model::workspace::Tab::Canvas { project_id, .. } if project_id == "p-a")),
        "the canvas tab is open in the mounted project tree"
    );
}

#[test]
fn the_rails_automations_leaves_the_ssh_workspace_and_opens_its_tab() {
    let mut rt = ssh_workspace();
    rt.update_if(|s, _| {
        s.new_chat.quick = Some(crate::new_chat::QuickView::Chat("chat-q".into()));
        true
    });
    tap(&mut rt, "rail-automations");
    assert!(!rt.state.ssh.model.workspace_open, "the SSH workspace closes");
    assert_eq!(rt.state.new_chat.quick, None, "the quick chat view does not cover Automations");
    assert!(!present(&rt, "ssh-workspace"), "the project workspace is visible again");
    assert!(
        project_tabs(&rt.state).iter().any(|tab| matches!(tab, model::workspace::Tab::Automations { project_id, .. } if project_id == "p-a")),
        "the Automations tab is open in the mounted project tree"
    );
}

#[test]
fn a_project_row_leaves_the_ssh_workspace() {
    let mut rt = ssh_workspace();
    tap(&mut rt, "project-item-p-b");
    assert!(!rt.state.ssh.model.workspace_open, "the SSH workspace closes");
    assert!(!present(&rt, "ssh-workspace"), "the project workspace is visible again");
    assert_eq!(rt.state.active_project().map(|p| p.id.as_str()), Some("p-b"));
}

#[test]
fn a_needs_you_mark_leaves_the_ssh_workspace_and_opens_its_chat() {
    let mut rt = ssh_workspace();
    rt.update_if(|s, _| {
        s.open_needs_you("p-a", Some("chat-1"));
        true
    });
    rt.frame(0.1);
    assert!(!rt.state.ssh.model.workspace_open, "the SSH workspace closes");
    assert!(
        project_tabs(&rt.state).iter().any(|tab| matches!(tab, model::workspace::Tab::AgentChat { session_id, .. } if session_id == "chat-1")),
        "chat-1 is open in the mounted project tree"
    );
}

#[test]
fn chat_menu_project_actions_leave_the_ssh_workspace() {
    let mut rt = ssh_workspace();
    rt.update_if(|s, _| {
        s.open_chat_in_split("chat-1");
        true
    });
    rt.frame(0.1);
    assert!(!rt.state.ssh.model.workspace_open, "Open in split closes the SSH workspace");
    assert!(
        project_tabs(&rt.state).iter().any(|tab| matches!(tab, model::workspace::Tab::AgentChat { session_id, .. } if session_id == "chat-1")),
        "chat-1 is open in the mounted project tree"
    );

    let mut rt = ssh_workspace();
    rt.update_if(|s, _| {
        s.open_terminal_at("p-a", "/w/alpha".into());
        true
    });
    rt.frame(0.1);
    assert!(!rt.state.ssh.model.workspace_open, "Open terminal here closes the SSH workspace");
    assert_eq!(rt.state.session.terms.sessions.spawning.len(), 1, "the terminal spawn targets the mounted project tree");
}

#[test]
fn the_quick_chats_plus_leaves_the_ssh_workspace_and_shows_the_launcher() {
    let mut rt = ssh_workspace();
    tap(&mut rt, "rail-new-quick-chat");
    assert!(
        !rt.state.ssh.model.workspace_open,
        "the SSH workspace closes"
    );
    assert!(
        !present(&rt, "ssh-workspace"),
        "the quick view is not covered by SSH"
    );
    assert!(
        present(&rt, "quick-chat-main"),
        "the quick chat launcher is visible"
    );
    assert_eq!(
        rt.state.new_chat.quick,
        Some(crate::new_chat::QuickView::Launcher)
    );
}

#[test]
fn the_palettes_new_quick_chat_leaves_the_ssh_workspace_and_shows_the_launcher() {
    let mut rt = ssh_workspace();
    rt.update_if(|s, _| {
        s.run_command("new-quick-chat");
        true
    });
    rt.frame(0.1);
    assert!(
        !rt.state.ssh.model.workspace_open,
        "the SSH workspace closes"
    );
    assert!(
        !present(&rt, "ssh-workspace"),
        "the quick view is not covered by SSH"
    );
    assert!(
        present(&rt, "quick-chat-main"),
        "the quick chat launcher is visible"
    );
}

#[test]
fn the_palettes_new_terminal_leaves_the_ssh_workspace_before_spawning() {
    let mut rt = ssh_workspace();
    rt.update_if(|s, _| {
        s.run_command("new-terminal");
        true
    });
    rt.frame(0.1);
    assert!(
        !rt.state.ssh.model.workspace_open,
        "the SSH workspace closes"
    );
    assert!(
        !present(&rt, "ssh-workspace"),
        "the project workspace is visible again"
    );
    assert_eq!(
        rt.state.session.terms.sessions.spawning.len(),
        1,
        "the terminal spawn targets the mounted project tree"
    );
}

#[test]
fn the_palettes_new_browser_tab_leaves_the_ssh_workspace_before_adding_the_tab() {
    let mut rt = ssh_workspace();
    rt.update_if(|s, _| {
        s.run_command("new-browser-tab");
        true
    });
    rt.frame(0.1);
    assert!(
        !rt.state.ssh.model.workspace_open,
        "the SSH workspace closes"
    );
    assert!(
        !present(&rt, "ssh-workspace"),
        "the project workspace is visible again"
    );
    assert!(
        project_tabs(&rt.state)
            .iter()
            .any(|tab| matches!(tab, model::workspace::Tab::Browser { .. })),
        "the browser tab is in the mounted project tree"
    );
}

#[test]
fn the_palettes_new_terminal_leaves_the_quick_chat_view_as_classic_does() {
    let mut rt = ssh_workspace();
    rt.update_if(|s, _| {
        s.new_chat.quick = Some(crate::new_chat::QuickView::Chat("chat-q".into()));
        s.run_command("new-terminal");
        true
    });
    rt.frame(0.1);
    assert!(!rt.state.ssh.model.workspace_open, "the SSH workspace closes");
    assert_eq!(
        rt.state.new_chat.quick, None,
        "the quick chat view does not cover the new terminal"
    );
    assert_eq!(
        rt.state.session.terms.sessions.spawning.len(),
        1,
        "the terminal spawn targets the mounted project tree"
    );
}

#[test]
fn the_palettes_new_browser_tab_leaves_the_quick_chat_view_as_classic_does() {
    let mut rt = ssh_workspace();
    rt.update_if(|s, _| {
        s.new_chat.quick = Some(crate::new_chat::QuickView::Chat("chat-q".into()));
        s.run_command("new-browser-tab");
        true
    });
    rt.frame(0.1);
    assert!(!rt.state.ssh.model.workspace_open, "the SSH workspace closes");
    assert_eq!(
        rt.state.new_chat.quick, None,
        "the quick chat view does not cover the new browser tab"
    );
    assert!(
        project_tabs(&rt.state)
            .iter()
            .any(|tab| matches!(tab, model::workspace::Tab::Browser { .. })),
        "the browser tab is in the mounted project tree"
    );
}

#[test]
fn the_terminal_and_browser_shortcuts_leave_the_ssh_workspace_before_adding_tabs() {
    for id in ["worktreeOpenTerminal", "newBrowserTab"] {
        let mut rt = ssh_workspace();
        rt.update_if(|s, tx| {
            s.fire(id, tx);
            true
        });
        rt.frame(0.1);
        assert!(
            !rt.state.ssh.model.workspace_open,
            "{id} closes the SSH workspace"
        );
        assert!(
            !present(&rt, "ssh-workspace"),
            "{id} shows the project workspace again"
        );
        match id {
            "worktreeOpenTerminal" => assert_eq!(
                rt.state.session.terms.sessions.spawning.len(),
                1,
                "a terminal spawn starts"
            ),
            _ => assert!(
                project_tabs(&rt.state)
                    .iter()
                    .any(|tab| matches!(tab, model::workspace::Tab::Browser { .. })),
                "a browser tab opens"
            ),
        }
    }
}

#[test]
fn a_terminal_notification_click_for_the_active_project_leaves_the_ssh_workspace() {
    let mut rt = ssh_workspace();
    rt.update_if(|s, _| {
        s.session.terms.sessions.spawn(42, "p-a", None);
        s.session.terms.sessions.spawned(
            42,
            model::terminal::Spawned {
                id: "pty-1".into(),
                shell: "/bin/bash".into(),
                cwd: "/w/alpha".into(),
                pid: 7,
                cols: 80,
                rows: 24,
                claim: "c".into(),
            },
        );
        s.session.workspace.step(model::workspace::Event::AddTerminalTab(
            "pty-1".into(),
            None,
        ));
        s.notification_clicked(&model::notify::Target::Terminal("pty-1".into()).encode());
        true
    });
    rt.frame(0.1);
    assert!(
        !rt.state.ssh.model.workspace_open,
        "the SSH workspace closes"
    );
    assert!(
        !present(&rt, "ssh-workspace"),
        "the terminal tab is visible in the project workspace"
    );
    let pane = rt.state.session.workspace.tree().active_pane_id.clone();
    let leaf =
        model::workspace::find_leaf(rt.state.session.workspace.root(), &pane).expect("the active pane");
    let active = leaf
        .tabs
        .iter()
        .find(|tab| Some(tab.id()) == leaf.active_tab_id.as_deref());
    assert!(
        matches!(active, Some(model::workspace::Tab::Terminal { terminal_id, .. }) if terminal_id == "pty-1"),
        "the clicked terminal tab is selected"
    );
}

fn open_two_sessions(s: &mut State) -> Vec<String> {
    s.ssh_connect("p1");
    s.ssh_connect("p1");
    s.ssh
        .model
        .sessions
        .iter()
        .map(|session| session.id.clone())
        .collect()
}

#[test]
fn the_close_tab_shortcut_closes_the_active_ssh_tab_not_a_hidden_project_tab() {
    let mut rt = ssh_workspace();
    rt.update_if(|s, _| {
        open_two_sessions(s);
        true
    });
    rt.frame(0.1);
    let project_before = project_tabs(&rt.state).len();
    let active = rt.state.ssh.model.active_tab.clone();
    assert_ne!(active, model::ssh::HOSTS_TAB);

    rt.update_if(|s, tx| {
        s.fire("closeTab", tx);
        true
    });
    rt.frame(0.1);
    assert!(
        rt.state.ssh.model.workspace_open,
        "the remaining SSH tab keeps the workspace open"
    );
    assert!(
        present(&rt, "ssh-workspace"),
        "the SSH workspace is still what is drawn"
    );
    assert_eq!(
        rt.state.ssh.model.sessions.len(),
        1,
        "one SSH session tab closes"
    );
    assert!(
        !rt.state
            .ssh
            .model
            .sessions
            .iter()
            .any(|session| session.id == active),
        "the active SSH tab closed"
    );
    assert_eq!(
        project_tabs(&rt.state).len(),
        project_before,
        "no hidden project tab closes"
    );
    assert_eq!(
        sent(&rt.state, WsRequestType::SshSessionCancel).len(),
        1,
        "the connecting SSH session is cancelled"
    );
}

#[test]
fn the_close_tab_shortcut_on_the_hosts_tab_leaves_every_tab_alone() {
    let mut rt = ssh_workspace();
    rt.update_if(|s, _| {
        open_two_sessions(s);
        s.ssh.model.set_active_tab(model::ssh::HOSTS_TAB);
        true
    });
    rt.frame(0.1);
    let project_before = project_tabs(&rt.state).len();
    rt.update_if(|s, tx| {
        s.fire("closeTab", tx);
        true
    });
    rt.frame(0.1);
    assert_eq!(rt.state.ssh.model.active_tab, model::ssh::HOSTS_TAB);
    assert_eq!(
        rt.state.ssh.model.sessions.len(),
        2,
        "Hosts has no close action"
    );
    assert_eq!(
        project_tabs(&rt.state).len(),
        project_before,
        "no hidden project tab closes"
    );
    assert!(sent(&rt.state, WsRequestType::SshSessionCancel).is_empty());
}

#[test]
fn the_tab_cycle_shortcuts_move_through_the_ssh_tabs() {
    let mut rt = ssh_workspace();
    rt.update_if(|s, _| {
        open_two_sessions(s);
        true
    });
    let ids = rt
        .state
        .ssh
        .model
        .sessions
        .iter()
        .map(|session| session.id.clone())
        .collect::<Vec<_>>();
    assert_eq!(ids.len(), 2);
    assert_eq!(rt.state.ssh.model.active_tab, ids[1]);

    rt.update_if(|s, tx| {
        s.fire("nextTerminal", tx);
        true
    });
    assert_eq!(
        rt.state.ssh.model.active_tab,
        model::ssh::HOSTS_TAB,
        "next wraps from the last session to Hosts"
    );
    rt.update_if(|s, tx| {
        s.fire("prevTerminal", tx);
        true
    });
    assert_eq!(
        rt.state.ssh.model.active_tab, ids[1],
        "previous wraps from Hosts to the last session"
    );
    rt.update_if(|s, tx| {
        s.fire("prevTerminal", tx);
        true
    });
    assert_eq!(
        rt.state.ssh.model.active_tab, ids[0],
        "previous moves to the neighbouring session"
    );
    rt.frame(0.1);
    assert!(
        present(&rt, "ssh-workspace"),
        "the SSH workspace stays on screen"
    );
}

#[test]
fn the_new_chat_shortcut_selects_the_ssh_hosts_tab() {
    let mut rt = ssh_workspace();
    rt.update_if(|s, _| {
        open_two_sessions(s);
        true
    });
    rt.frame(0.1);
    rt.update_if(|s, tx| {
        s.fire("newTerminal", tx);
        true
    });
    rt.frame(0.1);
    assert_eq!(
        rt.state.ssh.model.active_tab,
        model::ssh::HOSTS_TAB,
        "New tab picks a host while SSH is open"
    );
    assert!(
        rt.state.ssh.model.workspace_open,
        "the SSH workspace stays open"
    );
    assert_eq!(
        rt.state.session.workspace.launcher_pane(),
        None,
        "the hidden project launcher does not open"
    );
    assert!(
        present(&rt, "ssh-workspace"),
        "the SSH workspace stays on screen"
    );
}

#[test]
fn the_desktop_launch_config_makes_ssh_available_only_with_its_host_local_credential() {
    let config = |own: bool| client::Config {
        base_url: "http://127.0.0.1:1".into(),
        token: None,
        device_id: "d".into(),
        client_instance_id: "i".into(),
        seed: 0,
        expected_host_id: None,
        host_local: own.then(|| client::HostLocalCredential::new(|| Some("t".to_owned()))),
        device: None,
    };
    let mut s = State::default();
    assert!(!s.ssh_available(), "no launch config yet");
    s.remember_launch_config(&config(false));
    assert!(!s.ssh_available(), "an attached server is not the app's own");
    s.remember_launch_config(&config(true));
    assert!(s.ssh_available(), "the app's own server carries the host-local credential");
}

/// A host that could not be deleted is still there: it stays in the list and selected, and the user hears that it failed.
#[test]
fn a_host_stays_listed_and_selected_until_the_delete_worked() {
    let mut s = with_hosts();
    s.ssh.model.select_profile(Some("p1"));
    let listed = |s: &State| s.ssh.model.profiles.iter().map(|p| p.id.clone()).collect::<Vec<_>>();
    let ask = |s: &mut State| {
        s.ssh_request_delete("p1");
        s.ssh_confirm_delete();
        sent(s, WsRequestType::SshDeleteProfile).pop().expect("a delete").0
    };
    let call = ask(&mut s);
    assert_eq!((listed(&s), s.ssh.model.selected_profile_id.as_deref()), (vec!["p1".to_owned(), "p2".into()], Some("p1")), "still asked for");
    let error = troupe_protocol::ws::WsError { code: "INTERNAL".into(), message: "disk full".into(), details: None };
    s.apply(Output::Reply { call, result: Err(error) });
    assert_eq!((listed(&s), s.ssh.model.selected_profile_id.as_deref()), (vec!["p1".to_owned(), "p2".into()], Some("p1")), "refused");
    let toasts: Vec<String> = s.toasts.visible().iter().map(|t| t.title.clone()).collect();
    assert_eq!(toasts, ["Could not delete “prod”. Try again."]);

    let call = ask(&mut s);
    s.apply(Output::Reply { call, result: Ok(None) });
    assert_eq!((listed(&s), s.ssh.model.selected_profile_id.as_deref()), (vec!["p2".to_owned()], None), "deleted");
}
