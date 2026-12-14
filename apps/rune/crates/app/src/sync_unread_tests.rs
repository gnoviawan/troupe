use client::ws::{Command, Output};
use serde_json::{Value, json};
use troupe_protocol::ws::{WsError, WsRequestType};

use crate::sync_unread::{Unread, merge_held};
use crate::State;
use crate::sync::Shared;
use crate::tests::connected;

const SETTINGS: &str = "shared/lww/settings/app";
const SHORTCUTS: &str = "shared/lww/settings/keyboard-shortcuts";

/// The call numbers of the reads of `key`, oldest first.
fn reads(s: &State, key: &str) -> Vec<u64> {
    s.session.sync
        .sent
        .iter()
        .filter_map(|c| match c {
            Command::Call { call, kind: WsRequestType::StoreRead, payload, .. } if payload["key"] == key => Some(*call),
            _ => None,
        })
        .collect()
}

/// The `(baseRevision, data)` of each write of `key`, oldest first.
fn writes(s: &State, key: &str) -> Vec<(Value, Value)> {
    s.session.sync
        .sent
        .iter()
        .filter_map(|c| match c {
            Command::Call { kind: WsRequestType::StoreWrite, payload, .. } if payload["key"] == key => {
                Some((payload["baseRevision"].clone(), payload["value"]["data"].clone()))
            }
            _ => None,
        })
        .collect()
}

fn toasts(s: &State) -> Vec<String> {
    s.toasts.visible().iter().map(|t| t.title.clone()).collect()
}

fn fail(s: &mut State, call: u64, code: &str) {
    s.apply(Output::Reply { call, result: Err(WsError { code: code.into(), message: "store down".into(), details: None }) });
}

fn answer(s: &mut State, call: u64, revision: u64, data: Value) {
    let value = model::persistence::stored(data);
    s.apply(Output::Reply { call, result: Ok(Some(json!({ "value": value, "revision": revision }))) });
}

/// A state whose boot read of `settings/app` (call 4) failed.
fn unread_settings() -> State {
    let mut s = connected();
    assert_eq!(reads(&s, SETTINGS), [4]);
    fail(&mut s, 4, "internal");
    assert!(!s.shared_read(Shared::AppSettings));
    s
}

/// The host's record: the defaults with another device's theme.
fn hosts_record() -> Value {
    let mut record = model::settings::defaults();
    record.insert("colorTheme".into(), json!("nord"));
    Value::Object(record)
}

#[test]
fn a_write_to_an_unread_key_is_held_with_a_toast_and_a_new_read() {
    let mut s = unread_settings();
    s.set_setting("terminalFontSize", json!(17));
    assert!(writes(&s, SETTINGS).is_empty(), "never written without a base revision");
    assert_eq!(toasts(&s), ["Could not save the settings"]);
    assert_eq!(reads(&s, SETTINGS).len(), 2, "the read is asked for again");
    assert_eq!(s.session.sync.unread[&Shared::AppSettings].set_field("terminalFontSize"), Some(&json!(17)));
}

#[test]
fn the_read_landing_writes_the_held_value_over_the_fresh_revision() {
    let mut s = unread_settings();
    s.set_setting("terminalFontSize", json!(17));
    let call = reads(&s, SETTINGS)[1];
    answer(&mut s, call, 7, hosts_record());
    let sent = writes(&s, SETTINGS);
    let (base, data) = sent.last().expect("the held write goes out");
    assert_eq!(base, &json!(7), "over the revision just read");
    assert_eq!(data["terminalFontSize"], json!(17), "the user's change");
    assert_eq!(data["colorTheme"], json!("nord"), "the host's value for a field the user did not touch");
    assert_eq!(s.settings.get("colorTheme"), &json!("nord"));
    assert_eq!(s.settings.get("terminalFontSize"), &json!(17));
    assert!(s.session.sync.unread.is_empty());
}

#[test]
fn repeated_writes_keep_the_latest_one_read_and_one_toast() {
    let mut s = unread_settings();
    s.set_setting("terminalFontSize", json!(15));
    s.set_setting("terminalFontSize", json!(16));
    s.set_setting("terminalFontSize", json!(18));
    assert_eq!(reads(&s, SETTINGS).len(), 2, "one read while it is on the wire");
    assert_eq!(toasts(&s).len(), 1);
    let call = reads(&s, SETTINGS)[1];
    answer(&mut s, call, 7, hosts_record());
    let sent = writes(&s, SETTINGS);
    assert_eq!(sent.len(), 1, "only the newest value is written");
    assert_eq!(sent[0].1["terminalFontSize"], json!(18));
}

#[test]
fn a_write_while_the_boot_read_is_still_out_waits_for_it_without_a_toast() {
    let mut s = connected();
    s.set_setting("terminalFontSize", json!(17));
    assert!(writes(&s, SETTINGS).is_empty());
    assert_eq!(reads(&s, SETTINGS), [4], "the boot read is the read that is coming");
    assert!(toasts(&s).is_empty());
    assert!(s.session.sync.unread.contains_key(&Shared::AppSettings));
    answer(&mut s, 4, 5, hosts_record());
    let sent = writes(&s, SETTINGS);
    let (base, data) = sent.last().expect("written");
    assert_eq!(data["terminalFontSize"], json!(17));
    assert_eq!(base, &json!(5));
}

#[test]
fn a_failed_reread_keeps_the_value_and_the_next_write_reads_again() {
    let mut s = unread_settings();
    s.set_setting("terminalFontSize", json!(17));
    let call = reads(&s, SETTINGS)[1];
    fail(&mut s, call, "internal");
    assert_eq!(toasts(&s).len(), 2, "the failed read is told too");
    assert_eq!(reads(&s, SETTINGS).len(), 2, "not asked again in a loop");
    s.set_setting("terminalFontSize", json!(19));
    assert_eq!(reads(&s, SETTINGS).len(), 3, "the next edit reads again");
    assert_eq!(toasts(&s).len(), 2, "without another toast for the same hold");
    let call = reads(&s, SETTINGS)[2];
    answer(&mut s, call, 8, hosts_record());
    assert_eq!(writes(&s, SETTINGS).last().expect("written").1["terminalFontSize"], json!(19));
}

#[test]
fn a_dropped_link_keeps_the_held_value_without_a_toast() {
    let mut s = unread_settings();
    s.set_setting("terminalFontSize", json!(17));
    let call = reads(&s, SETTINGS)[1];
    let before = toasts(&s).len();
    fail(&mut s, call, crate::sync::CLOSED);
    assert_eq!(toasts(&s).len(), before);
    assert!(s.session.sync.unread.contains_key(&Shared::AppSettings));
}

#[test]
fn the_shortcuts_are_held_the_same_way() {
    let mut s = connected();
    fail(&mut s, 5, "internal");
    s.rebind("sidebarToggle", "f9".to_owned());
    assert!(writes(&s, SHORTCUTS).is_empty());
    assert_eq!(reads(&s, SHORTCUTS).len(), 2);
    let call = reads(&s, SHORTCUTS)[1];
    answer(&mut s, call, 2, json!({ "zoomIn": { "customKey": "f8" } }));
    let sent = writes(&s, SHORTCUTS);
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0].0, json!(2));
    assert_eq!(sent[0].1["sidebarToggle"]["customKey"], json!("f9"), "the user's rebind");
    assert_eq!(sent[0].1["zoomIn"]["customKey"], json!("f8"), "the host's binding for a key the user did not touch");
}

#[test]
fn the_pinned_commands_and_agent_configs_keep_their_own_unread_handling() {
    let mut s = connected();
    s.write_shared(Shared::PinnedCommands, json!(["a"]));
    s.write_shared(Shared::AcpAgents, json!([]));
    assert!(s.session.sync.unread.is_empty(), "their screens queue or refuse the edit themselves");
    assert!(toasts(&s).is_empty());
}

fn held(latest: Value, baseline: Value) -> Unread {
    let mut held = Unread::new(baseline.clone(), baseline);
    held.record(&latest);
    held
}

#[test]
fn the_merge_takes_the_users_fields_and_the_hosts_for_the_rest() {
    let baseline = json!({ "a": 1, "b": 2, "c": 3 });
    let latest = json!({ "a": 1, "b": 20, "c": 3 });
    let fresh = json!({ "a": 10, "b": 2, "c": 30, "d": 4 });
    assert_eq!(merge_held(Some(&fresh), &held(latest, baseline)), json!({ "a": 10, "b": 20, "c": 30, "d": 4 }));
}

#[test]
fn the_merge_drops_a_field_the_user_removed_and_starts_from_the_baseline_when_the_key_is_absent() {
    let baseline = json!({ "a": 1, "b": 2 });
    let latest = json!({ "a": 5 });
    let fresh = json!({ "a": 1, "b": 2, "c": 3 });
    assert_eq!(merge_held(Some(&fresh), &held(latest.clone(), baseline.clone())), json!({ "a": 5, "c": 3 }));
    assert_eq!(merge_held(None, &held(latest, baseline)), json!({ "a": 5 }));
}

#[test]
fn a_failed_read_that_resets_the_screen_keeps_an_earlier_held_edit() {
    let mut s = unread_settings();
    s.set_setting("terminalFontSize", json!(17));
    let call = reads(&s, SETTINGS)[1];
    fail(&mut s, call, "internal");
    // The failed read leaves the screen on the defaults; the next edit's record carries them.
    s.set_setting("editorAutoSave", json!(true));
    let call = *reads(&s, SETTINGS).last().expect("read again");
    answer(&mut s, call, 9, hosts_record());
    let (_, data) = writes(&s, SETTINGS).last().cloned().expect("written");
    assert_eq!(data["terminalFontSize"], json!(17), "the earlier edit survives the reset screen");
    assert_eq!(data["editorAutoSave"], json!(true));
}

#[test]
fn a_change_back_to_a_default_value_still_counts() {
    let mut s = unread_settings();
    let default = model::settings::defaults()["terminalFontSize"].clone();
    s.set_setting("terminalFontSize", json!(20));
    s.set_setting("terminalFontSize", default.clone());
    let call = reads(&s, SETTINGS)[1];
    let mut host = model::settings::defaults();
    host.insert("terminalFontSize".into(), json!(22));
    answer(&mut s, call, 7, Value::Object(host));
    let (_, data) = writes(&s, SETTINGS).last().cloned().expect("the pick of the default goes out");
    assert_eq!(data["terminalFontSize"], default, "not the host's 22");
}

#[test]
fn the_held_write_is_what_the_screen_holds_after_the_loader_ran() {
    let mut s = unread_settings();
    s.set_setting("terminalFontSize", json!(17));
    let call = reads(&s, SETTINGS)[1];
    answer(&mut s, call, 7, hosts_record());
    let (_, data) = writes(&s, SETTINGS).last().cloned().expect("written");
    assert_eq!(data, Value::Object(s.settings.settings.clone()), "the normalized record, not the raw merge");
}

#[test]
fn a_held_key_is_read_again_when_the_link_comes_back() {
    let mut s = unread_settings();
    s.set_setting("terminalFontSize", json!(17));
    let call = reads(&s, SETTINGS)[1];
    fail(&mut s, call, crate::sync::CLOSED);
    let before = reads(&s, SETTINGS).len();
    s.unread_reconnected();
    assert_eq!(reads(&s, SETTINGS).len(), before + 1, "the dropped read is asked again");
    s.unread_reconnected();
    assert_eq!(reads(&s, SETTINGS).len(), before + 1, "not while that read is on the wire");
}

#[test]
fn a_record_that_is_not_an_object_still_takes_the_held_fields() {
    let defaults = Value::Object(model::settings::defaults());
    let mut latest = model::settings::defaults();
    latest.insert("terminalFontSize".into(), json!(17));
    let merged = merge_held(Some(&json!([])), &held(Value::Object(latest), defaults));
    assert_eq!(merged["terminalFontSize"], json!(17));
}

#[test]
fn after_a_host_switch_only_the_users_edit_is_held_not_the_previous_hosts_values() {
    let mut s = unread_settings();
    // The previous computer's font size is on screen when the reads are reset.
    s.set_setting("terminalFontSize", json!(20));
    s.session.sync = Default::default();
    s.unread_note_screens();
    s.set_setting("editorAutoSave", json!(true));
    let held = &s.session.sync.unread[&Shared::AppSettings];
    assert_eq!(held.set_field("editorAutoSave"), Some(&json!(true)));
    assert_eq!(held.set_field("terminalFontSize"), None, "the previous host's value is not an edit");
}

#[test]
fn a_failed_read_before_the_first_edit_after_a_host_switch_refreshes_the_snapshot() {
    let mut s = connected();
    answer(&mut s, 4, 3, hosts_record());
    s.set_setting("terminalFontSize", json!(20));
    // An in-place switch: the reads reset with host A's 20 on screen.
    s.session.sync = Default::default();
    s.unread_note_screens();
    s.request_read_for_test(Shared::AppSettings);
    let call = *reads(&s, SETTINGS).last().expect("host B's read");
    fail(&mut s, call, "internal");
    // The failed read put the screen back on the defaults; then the user edits autosave.
    s.set_setting("editorAutoSave", json!(true));
    let held = &s.session.sync.unread[&Shared::AppSettings];
    assert_eq!(held.set_field("terminalFontSize"), None, "the reset font size is not an edit");
    let call = *reads(&s, SETTINGS).last().expect("read again");
    let mut host_b = model::settings::defaults();
    host_b.insert("terminalFontSize".into(), json!(18));
    answer(&mut s, call, 4, Value::Object(host_b));
    let (_, data) = writes(&s, SETTINGS).last().cloned().expect("written");
    assert_eq!(data["terminalFontSize"], json!(18), "host B keeps its font size");
    assert_eq!(data["editorAutoSave"], json!(true));
}

#[test]
fn a_reset_all_before_the_read_lands_replaces_the_hosts_values_but_keeps_its_kept_fields() {
    let mut s = unread_settings();
    s.reset_all_settings_for_test();
    let call = *reads(&s, SETTINGS).last().expect("read again");
    let mut host = model::settings::defaults();
    host.insert("terminalFontSize".into(), json!(22));
    host.insert("onboardingCompletedAt".into(), json!("2026-11-01T09:00:00Z"));
    answer(&mut s, call, 7, Value::Object(host));
    let (_, data) = writes(&s, SETTINGS).last().cloned().expect("the reset goes out");
    assert_eq!(data["terminalFontSize"], model::settings::defaults()["terminalFontSize"], "not the host's 22");
    assert_eq!(data["onboardingCompletedAt"], json!("2026-11-01T09:00:00Z"), "a Reset keeps what the host had for its kept fields");
}

#[test]
fn a_reset_of_all_shortcuts_before_the_read_lands_drops_the_hosts_bindings() {
    let mut s = connected();
    fail(&mut s, 5, "internal");
    s.reset_all_shortcuts();
    let call = *reads(&s, SHORTCUTS).last().expect("read again");
    answer(&mut s, call, 2, json!({ "zoomIn": { "customKey": "f8" } }));
    let sent = writes(&s, SHORTCUTS);
    let (_, data) = sent.last().expect("the reset goes out");
    assert_ne!(data["zoomIn"]["customKey"], json!("f8"), "the host's binding does not come back");
}

#[test]
fn a_reset_of_a_read_key_is_not_held() {
    let mut s = connected();
    answer(&mut s, 4, 3, hosts_record());
    s.unread_note_reset(Shared::AppSettings);
    assert!(s.session.sync.unread_resetting.is_empty());
}

#[test]
fn a_reset_all_keeps_an_earlier_held_edit_to_a_field_the_reset_keeps() {
    let mut s = unread_settings();
    s.set_setting("onboardingCompletedAt", json!("2026-12-01T10:00:00Z"));
    s.set_setting("terminalFontSize", json!(19));
    s.reset_all_settings_for_test();
    let held = &s.session.sync.unread[&Shared::AppSettings];
    assert_eq!(held.set_field("onboardingCompletedAt"), Some(&json!("2026-12-01T10:00:00Z")));
    assert_eq!(held.set_field("terminalFontSize"), None, "the reset replaces the other edit");
    let call = *reads(&s, SETTINGS).last().expect("read again");
    let mut host = model::settings::defaults();
    host.insert("onboardingCompletedAt".into(), json!("2026-11-01T09:00:00Z"));
    answer(&mut s, call, 7, Value::Object(host));
    let (_, data) = writes(&s, SETTINGS).last().cloned().expect("written");
    assert_eq!(data["onboardingCompletedAt"], json!("2026-12-01T10:00:00Z"), "the user's edit, not the host's");
}
