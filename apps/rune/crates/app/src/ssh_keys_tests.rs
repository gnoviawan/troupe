//! The host editor's key help: the `~/.ssh` picker, the debounced inspection, the key's own
//! line and the passphrase field that shows only when there is something to unlock.

use client::ws::{Command, Output};
use client::{Config, HostLocalCredential};
use rune::TextEdit;
use serde_json::{Value, json};
use troupe_protocol::ws::{WsError, WsRequestType};

use super::*;
use crate::tests::{present, runtime_with, showing_alpha};

fn info(path: &str, status: KeyStatus, encrypted: bool, key_type: Option<&str>) -> KeyInfo {
    KeyInfo { path: path.into(), status, encrypted, key_type: key_type.map(str::to_owned) }
}

/// A desktop state: the host-local credential makes SSH available.
fn desktop() -> State {
    let mut s = showing_alpha();
    s.first_run.config = Some(Config {
        base_url: "http://localhost".into(),
        token: None,
        device_id: "device".into(),
        client_instance_id: "client".into(),
        seed: 0,
        host_local: Some(HostLocalCredential::new(|| None)),
        device: None,
        expected_host_id: None,
    });
    s
}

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

fn reply(s: &mut State, call: u64, body: Value) {
    s.apply(Output::Reply { call, result: Ok(Some(body)) });
}

#[test]
fn a_key_file_that_cannot_be_used_says_why_in_reacts_words() {
    let p = |status, path: &str| key_problem(&info(path, status, false, None));
    assert_eq!(p(KeyStatus::Ok, "/k"), None);
    assert_eq!(p(KeyStatus::NotFound, "/k"), Some("No file at this path."));
    assert_eq!(p(KeyStatus::Unreadable, "/k"), Some("Troupe cannot read this file. Check its permissions."));
    assert_eq!(p(KeyStatus::PuttyFormat, "/k.ppk"), Some("This is a PuTTY .ppk key. Convert it to OpenSSH format with PuTTYgen first."));
    assert_eq!(p(KeyStatus::NotPrivateKey, "/k.pub"), Some("This is the public key. Choose the matching file without .pub."));
    assert_eq!(p(KeyStatus::NotPrivateKey, "/notes.txt"), Some("This file is not a private key."));
}

#[test]
fn the_line_under_the_key_field_follows_what_the_host_said() {
    use KeyHelpLine::{Hint, Problem};
    assert_eq!(key_help_line(None), Hint("OpenSSH or PEM format. The key stays where it is.".into()));
    assert_eq!(key_help_line(Some(&info("/k", KeyStatus::NotFound, false, None))), Problem("No file at this path."));
    assert_eq!(key_help_line(Some(&info("/k", KeyStatus::Ok, true, Some("ssh-ed25519")))), Hint("ssh-ed25519, protected by a passphrase.".into()));
    assert_eq!(key_help_line(Some(&info("/k", KeyStatus::Ok, false, Some("ssh-rsa")))), Hint("ssh-rsa, no passphrase.".into()));
    assert_eq!(key_help_line(Some(&info("/k", KeyStatus::Ok, false, None))), Hint("Private key, no passphrase.".into()));
}

#[test]
fn picker_options_name_the_file_its_type_and_passphrase() {
    assert_eq!(key_option_label(&info("/home/a/.ssh/id_ed25519", KeyStatus::Ok, true, Some("ssh-ed25519"))), "id_ed25519 · ssh-ed25519 · passphrase");
    assert_eq!(key_option_label(&info("C:\\Users\\a\\.ssh\\id_rsa", KeyStatus::Ok, false, Some("ssh-rsa"))), "id_rsa · ssh-rsa");
    assert_eq!(key_option_label(&info("/k/id", KeyStatus::Ok, false, None)), "id");
}

#[test]
fn the_passphrase_field_shows_only_for_a_protected_key_or_a_saved_one() {
    let plain = info("/k", KeyStatus::Ok, false, None);
    let locked = info("/k", KeyStatus::Ok, true, None);
    let bad = info("/k", KeyStatus::NotFound, true, None);
    assert!(!shows_passphrase(None, false));
    assert!(!shows_passphrase(Some(&plain), false));
    assert!(shows_passphrase(Some(&locked), false));
    assert!(!shows_passphrase(Some(&bad), false), "a key that cannot be used asks for nothing");
    assert!(shows_passphrase(None, true), "a saved passphrase stays editable");
    assert_eq!(secret_copy(false), ("Optional", "Saved in your system keychain. Leave empty to be asked when you connect."));
    assert_eq!(secret_copy(true), ("Saved. Type to replace", "Saved in your system keychain. Leave empty to keep it."));
}

#[test]
fn opening_the_editor_lists_the_keys_and_picking_one_fills_the_path() {
    let mut s = desktop();
    s.ssh_edit_host(None);
    let (call, payload) = sent(&s, WsRequestType::SshListKeys).pop().expect("the list is asked for");
    assert_eq!(payload, json!({}));
    reply(
        &mut s,
        call,
        json!([
            { "path": "/home/a/.ssh/id_ed25519", "status": "ok", "encrypted": true, "keyType": "ssh-ed25519" },
            { "path": "/home/a/.ssh/id_rsa", "status": "ok", "encrypted": false, "keyType": "ssh-rsa" }
        ]),
    );
    assert_eq!(s.ssh.form.keys.local.len(), 2);
    s.ssh_pick_key(1);
    assert_eq!(s.ssh.form.key_path.text, "/home/a/.ssh/id_rsa");
}

#[test]
fn a_failed_key_list_leaves_the_picker_off() {
    let mut s = desktop();
    s.ssh_edit_host(None);
    let (call, _) = sent(&s, WsRequestType::SshListKeys).pop().unwrap();
    s.apply(Output::Reply { call, result: Err(WsError { code: "SSH_INTERNAL".into(), message: "x".into(), details: None }) });
    assert!(s.ssh.form.keys.local.is_empty());
}

#[test]
fn a_web_client_without_ssh_asks_for_nothing() {
    let mut s = showing_alpha();
    s.ssh_edit_host(None);
    assert!(sent(&s, WsRequestType::SshListKeys).is_empty());
    s.ssh.form.key_path = TextEdit::new("/k");
    s.ssh_keys_tick(10.0);
    s.ssh_keys_tick(11.0);
    assert!(sent(&s, WsRequestType::SshInspectKey).is_empty());
}

#[test]
fn the_typed_path_is_inspected_after_a_quarter_second_pause() {
    let mut s = desktop();
    s.ssh_edit_host(None);
    s.ssh.form.key_path = TextEdit::new("~/.ssh/id_ed25519");
    assert_eq!(s.ssh_keys_tick(10.0), (false, Some(10.0 + INSPECT_DELAY)));
    assert!(sent(&s, WsRequestType::SshInspectKey).is_empty(), "not yet");
    // Typing on restarts the wait.
    s.ssh.form.key_path = TextEdit::new("~/.ssh/id_ed25519_2");
    assert_eq!(s.ssh_keys_tick(10.2), (false, Some(10.2 + INSPECT_DELAY)));
    assert!(sent(&s, WsRequestType::SshInspectKey).is_empty());
    s.ssh_keys_tick(10.2 + INSPECT_DELAY);
    let asked = sent(&s, WsRequestType::SshInspectKey);
    assert_eq!(asked.len(), 1);
    assert_eq!(asked[0].1, json!({ "path": "~/.ssh/id_ed25519_2" }));
    // Nothing more goes out for the same path.
    s.ssh_keys_tick(20.0);
    assert_eq!(sent(&s, WsRequestType::SshInspectKey).len(), 1);
    reply(&mut s, asked[0].0, json!({ "path": "/home/a/.ssh/id_ed25519_2", "status": "ok", "encrypted": true, "keyType": "ssh-ed25519" }));
    assert_eq!(s.ssh.form.keys.info, Some(info("/home/a/.ssh/id_ed25519_2", KeyStatus::Ok, true, Some("ssh-ed25519"))));
}

#[test]
fn an_answer_for_an_earlier_path_is_dropped() {
    let mut s = desktop();
    s.ssh_edit_host(None);
    s.ssh.form.key_path = TextEdit::new("/old");
    s.ssh_keys_tick(10.0);
    s.ssh_keys_tick(10.0 + INSPECT_DELAY);
    let (old_call, _) = sent(&s, WsRequestType::SshInspectKey).pop().unwrap();
    s.ssh.form.key_path = TextEdit::new("/new");
    s.ssh_keys_tick(11.0);
    reply(&mut s, old_call, json!({ "path": "/old", "status": "notFound", "encrypted": false, "keyType": null }));
    assert_eq!(s.ssh.form.keys.info, None, "React's `cancelled` flag");
}

#[test]
fn an_answer_from_an_earlier_editor_opening_is_dropped() {
    let mut s = desktop();
    s.ssh_edit_host(None);
    s.ssh.form.key_path = TextEdit::new("/a");
    s.ssh_keys_tick(10.0);
    s.ssh_keys_tick(10.0 + INSPECT_DELAY);
    let (old_call, _) = sent(&s, WsRequestType::SshInspectKey).pop().unwrap();
    // Reopen the editor for another host before /a's answer lands.
    s.ssh_edit_host(None);
    s.ssh.form.key_path = TextEdit::new("/b");
    s.ssh_keys_tick(11.0);
    s.ssh_keys_tick(11.0 + INSPECT_DELAY);
    reply(&mut s, old_call, json!({ "path": "/a", "status": "ok", "encrypted": true, "keyType": "ssh-ed25519" }));
    assert_eq!(s.ssh.form.keys.info, None, "/a's answer does not describe /b");
}

#[test]
fn the_old_line_stays_until_the_new_answer_and_clears_with_the_path() {
    let mut s = desktop();
    s.ssh_edit_host(None);
    s.ssh.form.key_path = TextEdit::new("/a");
    s.ssh_keys_tick(10.0);
    s.ssh_keys_tick(10.0 + INSPECT_DELAY);
    let (call, _) = sent(&s, WsRequestType::SshInspectKey).pop().unwrap();
    reply(&mut s, call, json!({ "path": "/a", "status": "ok", "encrypted": false, "keyType": "ssh-rsa" }));
    s.ssh.form.key_path = TextEdit::new("/ab");
    assert_eq!(s.ssh_keys_tick(11.0), (false, Some(11.0 + INSPECT_DELAY)));
    assert!(s.ssh.form.keys.info.is_some(), "it stays while the next answer is out");
    s.ssh.form.key_path = TextEdit::new("  ");
    assert_eq!(s.ssh_keys_tick(12.0), (true, None));
    assert_eq!(s.ssh.form.keys.info, None);
}

#[test]
fn another_sign_in_method_inspects_nothing() {
    let mut s = desktop();
    s.ssh_edit_host(None);
    s.ssh.form.key_path = TextEdit::new("/a");
    s.ssh.form.auth = "agent".into();
    s.ssh_keys_tick(10.0);
    s.ssh_keys_tick(11.0);
    assert!(sent(&s, WsRequestType::SshInspectKey).is_empty());
}

fn editor(s: State) -> rune::Runtime<State> {
    runtime_with(s, (1280.0, 1000.0))
}

fn shows(rt: &rune::Runtime<State>, words: &str) -> bool {
    rt.elements().into_iter().filter(|e| !e.exiting).filter_map(|e| e.text).any(|t| t.contains(words))
}

#[test]
fn the_editor_draws_the_picker_the_key_line_and_the_passphrase_for_a_protected_key() {
    let mut s = desktop();
    s.ssh_edit_host(None);
    s.ssh.form.keys.local = vec![info("/home/a/.ssh/id_ed25519", KeyStatus::Ok, true, Some("ssh-ed25519"))];
    s.ssh.form.key_path = TextEdit::new("/home/a/.ssh/id_ed25519");
    s.ssh.form.keys.info = Some(info("/home/a/.ssh/id_ed25519", KeyStatus::Ok, true, Some("ssh-ed25519")));
    let rt = editor(s);
    assert!(present(&rt, "ssh-form-key-picker-trigger"), "~/.ssh has keys: the picker shows");
    assert!(present(&rt, "ssh-form-key-browse"));
    assert!(shows(&rt, "ssh-ed25519, protected by a passphrase."));
    assert!(present(&rt, "ssh-form-passphrase"), "the key has a passphrase");
    assert!(shows(&rt, "Saved in your system keychain. Leave empty to be asked when you connect."));
}

#[test]
fn the_editor_hides_the_picker_and_the_passphrase_for_a_plain_key() {
    let mut s = desktop();
    s.ssh_edit_host(None);
    s.ssh.form.key_path = TextEdit::new("/k");
    s.ssh.form.keys.info = Some(info("/k", KeyStatus::Ok, false, Some("ssh-rsa")));
    let rt = editor(s);
    assert!(!present(&rt, "ssh-form-key-picker-trigger"), "no keys found: no picker");
    assert!(!present(&rt, "ssh-form-passphrase"));
    assert!(shows(&rt, "ssh-rsa, no passphrase."));
}

#[test]
fn a_problem_shows_in_the_key_line_and_a_saved_passphrase_keeps_its_field() {
    let mut s = desktop();
    s.ssh.model.set_profiles(serde_json::from_value(json!([
        { "id": "p1", "name": "prod", "host": "prod.example", "port": 22, "username": "deploy", "authMethod": "key",
          "privateKeyPath": "/k.pub", "hasStoredPassphrase": true, "portForwards": [] }
    ])).unwrap());
    s.ssh_edit_host(Some("p1"));
    s.ssh.form.keys.info = Some(info("/k.pub", KeyStatus::NotPrivateKey, false, None));
    let rt = editor(s);
    assert!(shows(&rt, "This is the public key. Choose the matching file without .pub."));
    assert!(present(&rt, "ssh-form-passphrase"));
    assert!(shows(&rt, "Saved in your system keychain. Leave empty to keep it."));
}

#[test]
fn the_password_field_says_what_leaving_it_empty_does() {
    let mut s = desktop();
    s.ssh.model.set_profiles(serde_json::from_value(json!([
        { "id": "p1", "name": "prod", "host": "prod.example", "port": 22, "username": "deploy", "authMethod": "password",
          "hasStoredPassword": true, "portForwards": [] }
    ])).unwrap());
    s.ssh_edit_host(Some("p1"));
    let rt = editor(s);
    assert!(present(&rt, "ssh-form-password"));
    assert!(shows(&rt, "Saved in your system keychain. Leave empty to keep it."));
}

fn info_of(rt: &rune::Runtime<State>, key: &str) -> rune::ElementInfo {
    rt.elements().into_iter().find(|e| e.key.as_deref() == Some(key) && !e.exiting).unwrap_or_else(|| panic!("no {key}"))
}

#[test]
fn the_password_field_has_a_show_hide_button() {
    let mut s = desktop();
    s.ssh_edit_host(None);
    s.ssh.form.auth = "password".into();
    s.ssh.form.password = TextEdit::new("hunter2");
    let mut rt = editor(s);
    assert_eq!(info_of(&rt, "ssh-form-password-toggle").label.as_deref(), Some("Show"));
    assert!(!rt.state.ssh.form.show_password);
    crate::tests::tap(&mut rt, "ssh-form-password-toggle");
    assert!(rt.state.ssh.form.show_password);
    assert_eq!(info_of(&rt, "ssh-form-password-toggle").label.as_deref(), Some("Hide"));
    crate::tests::tap(&mut rt, "ssh-form-password-toggle");
    assert!(!rt.state.ssh.form.show_password, "Hide goes back");
    assert_eq!(rt.state.ssh.form.password.text, "hunter2", "toggling never touches the secret");
}

#[test]
fn the_passphrase_field_toggles_on_its_own() {
    let mut s = desktop();
    s.ssh_edit_host(None);
    s.ssh.form.key_path = TextEdit::new("/k");
    s.ssh.form.keys.info = Some(info("/k", KeyStatus::Ok, true, None));
    let mut rt = editor(s);
    crate::tests::tap(&mut rt, "ssh-form-passphrase-toggle");
    assert!(rt.state.ssh.form.show_passphrase && !rt.state.ssh.form.show_password);
    assert_eq!(info_of(&rt, "ssh-form-passphrase-toggle").label.as_deref(), Some("Hide"));
}

#[test]
fn reopening_the_editor_hides_the_secrets_again() {
    let mut s = desktop();
    s.ssh_edit_host(None);
    s.ssh.form.show_password = true;
    s.ssh.form.show_passphrase = true;
    s.ssh_edit_host(None);
    assert!(!s.ssh.form.show_password && !s.ssh.form.show_passphrase);
}

#[test]
fn a_key_chosen_from_the_open_picker_list_reaches_the_form() {
    let mut s = desktop();
    s.ssh_edit_host(None);
    s.ssh.form.keys.local = vec![
        info("/home/a/.ssh/id_ed25519", KeyStatus::Ok, false, Some("ssh-ed25519")),
        info("/home/a/.ssh/id_rsa", KeyStatus::Ok, false, Some("ssh-rsa")),
    ];
    s.ssh.form.keys.picker_open = true;
    let mut rt = editor(s);
    // The list sits above the editor's card, so a press on an option lands on it.
    crate::tests::tap(&mut rt, "option1");
    assert_eq!(rt.state.ssh.form.key_path.text, "/home/a/.ssh/id_rsa");
}

#[test]
fn a_typed_passphrase_stays_visible_after_switching_to_a_plain_key() {
    let mut s = desktop();
    s.ssh_edit_host(None);
    s.ssh.form.key_path = TextEdit::new("/plain");
    s.ssh.form.passphrase = TextEdit::new("typed for the old key");
    s.ssh.form.keys.info = Some(info("/plain", KeyStatus::Ok, false, Some("ssh-rsa")));
    let rt = editor(s);
    // Save still sends what is typed, so the field that holds it stays on screen.
    assert!(present(&rt, "ssh-form-passphrase"));
}

#[test]
fn a_save_that_tidies_the_address_and_fails_keeps_the_form_guarded() {
    let mut s = desktop();
    s.ssh_edit_host(None);
    assert!(!s.ssh.form.typed(), "a fresh form closes on a press outside");
    s.ssh.form.host.insert("example.com ");
    s.ssh_save_host(false);
    assert!(s.ssh.form.error.is_some(), "no username");
    assert_eq!(s.ssh.form.host.text, "example.com");
    assert!(s.ssh.form.typed(), "the host is still the user's");
}
