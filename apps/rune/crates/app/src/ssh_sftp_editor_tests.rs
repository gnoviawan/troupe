use client::ws::{Command, Output};
use client::{Config, HostLocalCredential};
use model::ssh::sftp::Entry;
use rune::{Key, KeyEvent, Mods, Runtime};
use serde_json::{Value, json};
use troupe_protocol::ws::WsRequestType;

use super::path_segments;
use crate::State;
use crate::ssh::{Explorer, FILE_EDITOR, UNSAVED_FILE};
use crate::tests::{present, read_reply, runtime_with, showing_alpha, tap};

fn sent(s: &State, kind: WsRequestType) -> Vec<(u64, Value)> {
    s.session.sync
        .sent
        .iter()
        .filter_map(|c| match c {
            Command::Call { call, kind: k, payload, .. } if *k == kind => Some((*call, payload.clone())),
            _ => None,
        })
        .collect()
}

fn remote_entry(name: &str, dir: &str) -> Entry {
    serde_json::from_value(json!({
        "name": name,
        "path": format!("{dir}/{name}"),
        "entryType": "file",
        "size": 12,
        "permissions": 420,
        "modifiedAt": "",
        "owner": null
    }))
    .expect("valid SFTP entry")
}

fn sftp_runtime() -> Runtime<State> {
    let mut s = showing_alpha();
    let chat = json!({ "sessionId": "chat-1", "projectId": "p-a", "title": "alpha chat", "lastActivityAt": 0.0 });
    s.apply(Output::Reply { call: 6, result: Ok(Some(json!([chat]))) });
    s.apply(read_reply(8, Value::Null));
    s.apply(read_reply(9, Value::Null));
    let profiles: Vec<model::ssh::Profile> = serde_json::from_value(json!([
        { "id": "p1", "name": "prod", "host": "prod.example", "port": 22, "username": "deploy", "authMethod": "key", "portForwards": [] }
    ]))
    .expect("valid profile");
    s.ssh.model.set_profiles(profiles);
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
    let mut session = model::ssh::Session::connecting("c1", "p1");
    session.status = model::ssh::Status::Connected;
    session.pty_id = Some("pty-1".into());
    session.claim = Some("claim-1".into());
    session.attached = true;
    let tab = session.id.clone();
    s.ssh.model.add_session(session);
    s.ssh.model.select_profile(Some("p1"));
    s.ssh.model.set_active_tab(&tab);
    s.ssh.files_open = true;
    s.ssh.explorers.insert(
        "c1".into(),
        Explorer {
            cwd: "/home/deploy/app".into(),
            entries: vec![
                remote_entry("config.toml", "/home/deploy/app"),
                remote_entry("other.toml", "/home/deploy/app"),
            ],
            loading: false,
            error: None,
        },
    );
    runtime_with(s, (1280.0, 800.0))
}

fn open_remote_file(rt: &mut Runtime<State>, path: &str, content: &str) {
    tap(rt, &format!("sftp-entry-{path}"));
    let (call, _) = sent(&rt.state, WsRequestType::SftpReadFile).pop().expect("read sent");
    rt.update_if(|s, _| {
        s.apply(Output::Reply { call, result: Ok(Some(json!(content))) });
        true
    });
    rt.frame(0.032);
    rt.frame(0.064);
}

#[test]
fn path_segments_split_posix_paths_like_react_sftp_breadcrumb() {
    assert_eq!(
        path_segments("/"),
        vec![("/".to_owned(), "/".to_owned())],
    );
    assert_eq!(
        path_segments("/home/deploy/app"),
        vec![
            ("/".to_owned(), "/".to_owned()),
            ("home".to_owned(), "/home".to_owned()),
            ("deploy".to_owned(), "/home/deploy".to_owned()),
            ("app".to_owned(), "/home/deploy/app".to_owned()),
        ],
    );
}

#[test]
fn clean_file_closes_at_once_and_dirty_file_prompts_keep_or_discard() {
    let mut rt = sftp_runtime();
    open_remote_file(&mut rt, "/home/deploy/app/config.toml", "port = 8080\n");
    assert!(rt.state.overlays.is_open(FILE_EDITOR));

    tap(&mut rt, "sftp-file-close");
    assert!(!rt.state.overlays.is_open(FILE_EDITOR), "a clean file closes without asking");
    assert!(!rt.state.overlays.is_open(UNSAVED_FILE));
    assert!(rt.state.ssh.model.editing_file.is_none());

    open_remote_file(&mut rt, "/home/deploy/app/config.toml", "port = 8080\n");
    rt.key(KeyEvent { key: Key::Text("#".into()), mods: Mods::default() });
    rt.frame(0.1);
    assert!(rt.state.sftp_file_dirty());

    tap(&mut rt, "sftp-file-close");
    assert!(rt.state.overlays.is_open(FILE_EDITOR), "dirty editor stays mounted behind the confirm");
    assert!(rt.state.overlays.is_open(UNSAVED_FILE));
    assert!(present(&rt, "cancel"));
    assert!(present(&rt, "confirm"));
    assert!(present(&rt, "secondary"));

    tap(&mut rt, "cancel");
    assert!(!rt.state.overlays.is_open(UNSAVED_FILE));
    assert!(rt.state.overlays.is_open(FILE_EDITOR));
    assert!(rt.state.sftp_file_dirty(), "Keep editing preserves unsaved edits");

    rt.key(KeyEvent { key: Key::Escape, mods: Mods::default() });
    rt.frame(0.15);
    assert!(rt.state.overlays.is_open(UNSAVED_FILE), "Escape on a dirty SFTP editor opens Unsaved changes");

    rt.key(KeyEvent { key: Key::Escape, mods: Mods::default() });
    rt.frame(0.2);
    assert!(!rt.state.overlays.is_open(UNSAVED_FILE), "Escape on Unsaved changes chooses Keep editing");
    assert!(rt.state.overlays.is_open(FILE_EDITOR));

    tap(&mut rt, "sftp-file-close");
    tap(&mut rt, "secondary");
    assert!(!rt.state.overlays.is_open(UNSAVED_FILE));
    assert!(!rt.state.overlays.is_open(FILE_EDITOR));
    assert!(rt.state.ssh.model.editing_file.is_none());
}

#[test]
fn mod_s_and_confirm_save_write_the_buffer_and_keep_edits_typed_in_flight() {
    let mut rt = sftp_runtime();
    open_remote_file(&mut rt, "/home/deploy/app/config.toml", "v = 1");
    rt.update_if(|s, _| {
        s.ssh.file_text.replace_text("v = 2");
        true
    });
    rt.frame(0.1);

    rt.key(KeyEvent { key: Key::Command('s'), mods: Mods { ctrl: true, ..Mods::default() } });
    rt.frame(0.12);
    let writes = sent(&rt.state, WsRequestType::SftpWriteFile);
    assert_eq!(writes.len(), 1, "Mod+S dispatches SftpWriteFile");
    assert_eq!(writes[0].1["request"]["content"], json!("v = 2"));
    assert!(rt.state.ssh.file_saving, "save is marked in flight");

    // Typing while the write is in flight keeps the newer text dirty after the write settles.
    rt.update_if(|s, _| {
        s.ssh.file_text.replace_text("v = 3");
        s.apply(Output::Reply { call: writes[0].0, result: Ok(Some(Value::Null)) });
        true
    });
    rt.frame(0.15);
    assert!(!rt.state.ssh.file_saving);
    assert!(rt.state.sftp_file_dirty(), "edits typed during an in-flight write stay dirty");
    assert!(rt.state.toasts.visible().iter().any(|t| t.title == "Saved config.toml"));

    tap(&mut rt, "sftp-file-close");
    assert!(rt.state.overlays.is_open(UNSAVED_FILE));
    tap(&mut rt, "confirm");
    let writes = sent(&rt.state, WsRequestType::SftpWriteFile);
    assert_eq!(writes.len(), 2);
    let second_call = writes[1].0;
    assert_eq!(writes[1].1["request"]["content"], json!("v = 3"));
    rt.update_if(|s, _| {
        s.apply(Output::Reply { call: second_call, result: Ok(Some(Value::Null)) });
        true
    });
    rt.frame(0.2);
    assert!(!rt.state.overlays.is_open(UNSAVED_FILE), "settling Save dismisses the confirm");
    assert!(!rt.state.sftp_file_dirty());
}

#[test]
fn dirty_editor_blocks_opening_another_remote_file_and_breadcrumbs_navigate() {
    let mut rt = sftp_runtime();
    open_remote_file(&mut rt, "/home/deploy/app/config.toml", "a = 1");
    rt.update_if(|s, _| {
        s.ssh.file_text = rune::TextEdit::new("a = 2");
        // Close the modal visual layer without discarding to click the explorer behind it, or call activate directly.
        s.sftp_activate("c1", &remote_entry("other.toml", "/home/deploy/app"));
        true
    });
    assert_eq!(sent(&rt.state, WsRequestType::SftpReadFile).len(), 1, "no second SftpReadFile while dirty");
    assert!(
        rt.state
            .toasts
            .visible()
            .iter()
            .any(|t| t.title == "Save or discard your changes to config.toml first."),
    );

    // Discard edits, then click parent breadcrumb segment `/home/deploy`.
    tap(&mut rt, "sftp-file-close");
    tap(&mut rt, "secondary");
    tap(&mut rt, "sftp-crumb-/home/deploy");
    let (_, list_payload) = sent(&rt.state, WsRequestType::SftpListDir).pop().expect("breadcrumb listed parent");
    assert_eq!(list_payload["request"]["remotePath"], json!("/home/deploy"));
}

#[test]
fn a_late_save_reply_leaves_the_file_opened_since_alone() {
    let mut s = showing_alpha();
    let open = |s: &mut State, name: &str| {
        s.sftp_open_file("c1", &remote_entry(name, "/srv"));
        let (call, _) = sent(s, WsRequestType::SftpReadFile).pop().expect("read sent");
        s.apply(Output::Reply { call, result: Ok(Some(json!("v = 1"))) });
        s.ssh.file_text.replace_text("v = 2");
    };
    let save = |s: &mut State| {
        s.sftp_save_file();
        sent(s, WsRequestType::SftpWriteFile).pop().expect("write sent").0
    };
    open(&mut s, "a.toml");
    let first = save(&mut s);
    s.sftp_discard_file();
    open(&mut s, "b.toml");
    let second = save(&mut s);
    s.sftp_close_file();
    assert!(s.overlays.is_open(UNSAVED_FILE));

    s.apply(Output::Reply { call: first, result: Ok(Some(Value::Null)) });
    assert!(s.ssh.file_saving, "the save of the open file is still out");
    assert!(s.overlays.is_open(UNSAVED_FILE), "its question stays");
    assert!(s.toasts.visible().iter().any(|t| t.title == "Saved a.toml"));

    s.apply(Output::Reply { call: second, result: Ok(Some(Value::Null)) });
    assert!(!s.ssh.file_saving);
    assert!(!s.overlays.is_open(UNSAVED_FILE));
}
