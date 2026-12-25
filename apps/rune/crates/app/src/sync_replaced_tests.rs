//! What a replaced link (Reconnect on an offline computer) leaves behind: a store call it took
//! with it must not keep later changes from being saved.

use client::ws::{Command, Output};
use serde_json::{Value, json};
use troupe_protocol::ws::WsRequestType;

use crate::State;
use crate::host::Host;
use crate::sync::{Pending, Shared};

/// The calls of `kind` for a key ending in `key`: (call number, stored value).
fn calls(s: &State, kind: WsRequestType, key: &str) -> Vec<(u64, Value)> {
    s.session
        .sync
        .sent
        .iter()
        .filter_map(|command| match command {
            Command::Call { call, kind: got, payload, .. } if *got == kind && payload["key"].as_str().is_some_and(|k| k.ends_with(key)) => {
                Some((*call, payload.get("value").cloned().map(model::persistence::unwrap_stored).unwrap_or(Value::Null)))
            }
            _ => None,
        })
        .collect()
}

fn on_a_link() -> State {
    let mut s = crate::tests::connected();
    s.session.host = Some(Host::quiet());
    s
}

#[test]
fn a_setting_changed_after_the_link_was_replaced_is_saved() {
    let mut s = on_a_link();
    s.mark_shared_read(Shared::PinnedCommands, 3);
    s.write_shared(Shared::PinnedCommands, json!(["a"]));
    s.write_shared(Shared::PinnedCommands, json!(["a", "b"]));
    let key = "settings/pinned-commands";
    assert_eq!(calls(&s, WsRequestType::StoreWrite, key).len(), 1, "the second change waits for the first");

    s.connect(Host::quiet());
    let read = calls(&s, WsRequestType::StoreRead, key).last().expect("the host is asked whether the lost write landed").0;
    s.apply(Output::Reply { call: read, result: Ok(Some(json!({ "revision": 4, "value": model::persistence::stored(json!(["a"])) }))) });
    let writes = calls(&s, WsRequestType::StoreWrite, key);
    assert_eq!(writes.last().expect("a write").1, json!(["a", "b"]), "the change that waited goes to the new link");
    s.apply(Output::Reply { call: writes.last().expect("a write").0, result: Ok(Some(json!({ "revision": 5 }))) });
    s.write_shared(Shared::PinnedCommands, json!([]));
    assert_eq!(calls(&s, WsRequestType::StoreWrite, key).last().expect("a write").1, json!([]), "and so do later ones");
}

#[test]
fn notes_are_read_again_after_the_link_was_replaced() {
    let mut s = on_a_link();
    s.ensure_notes("chat-1");
    assert_eq!(calls(&s, WsRequestType::StoreRead, "thread-notes/chat-1").len(), 1);

    s.connect(Host::quiet());
    s.apply(Output::Status(client::link::Status::Live));
    s.ensure_notes("chat-1");
    let reads = calls(&s, WsRequestType::StoreRead, "thread-notes/chat-1");
    assert_eq!(reads.len(), 2, "asked on the new link");
    assert!(!s.session.chat.notes.is_unreadable("chat-1"));
}

#[test]
fn project_settings_the_replaced_link_lost_are_saved_again() {
    let mut s = crate::tests::showing_alpha();
    s.session.host = Some(Host::quiet());
    s.session.projects.store.projects[0].client.default_shell = Some("fish".into());
    s.projects_step(model::projects::Event::PersistProjectPrefs);
    let writes = calls(&s, WsRequestType::StoreWrite, "project-prefs").len();
    assert!(writes > 0, "the change is on the wire");
    s.projects_step(model::projects::Event::PersistProjectPrefs);
    assert_eq!(calls(&s, WsRequestType::StoreWrite, "project-prefs").len(), writes, "and is not sent twice");

    s.connect(Host::quiet());
    s.projects_step(model::projects::Event::PersistProjectPrefs);
    assert_eq!(calls(&s, WsRequestType::StoreWrite, "project-prefs").len(), writes + 1, "the lost write goes again");
}

#[test]
fn a_note_save_the_replaced_link_lost_is_reported() {
    let mut s = on_a_link();
    s.next_ws_call_id(Pending::WriteNotes("chat-1".into()));
    s.connect(Host::quiet());
    assert!(s.toasts.visible().iter().any(|t| t.title == "Failed to save notes"));
}

#[test]
fn a_workspace_the_replaced_link_lost_is_saved_again() {
    let mut s = crate::tests::showing_alpha();
    s.apply(crate::tests::read_reply(8, Value::Null));
    s.apply(crate::tests::read_reply(9, Value::Null));
    s.session.host = Some(Host::quiet());
    s.session.workspace.step(model::workspace::Event::AddAgentChatTab("chat-1".into(), None));
    s.persist_workspace();
    let key = model::persistence::key("p-a");
    let writes = calls(&s, WsRequestType::StoreWrite, &key).len();
    assert!(writes > 0, "the new tab is on the wire");
    s.session.workspace.revision += 1;
    s.persist_workspace();
    assert_eq!(calls(&s, WsRequestType::StoreWrite, &key).len(), writes, "the same record is not sent twice");

    s.connect(Host::quiet());
    s.session.workspace.revision += 1;
    s.persist_workspace();
    assert_eq!(calls(&s, WsRequestType::StoreWrite, &key).len(), writes + 1, "the lost one goes again");
}

/// The socket dropped, then Reconnect: the read that asks whether the write landed was on the
/// old link. The palette is closed, so nothing else reads its pins.
#[test]
fn a_replaced_link_asks_again_whether_a_lost_write_landed() {
    let mut s = on_a_link();
    s.mark_shared_read(Shared::PinnedCommands, 3);
    s.write_shared(Shared::PinnedCommands, json!(["a"]));
    let key = "settings/pinned-commands";
    let write = calls(&s, WsRequestType::StoreWrite, key)[0].0;
    let closed = troupe_protocol::ws::WsError { code: crate::sync::CLOSED.into(), message: String::new(), details: None };
    s.apply(Output::Reply { call: write, result: Err(closed) });
    assert_eq!(calls(&s, WsRequestType::StoreRead, key).len(), 1);

    s.connect(Host::quiet());
    assert_eq!(calls(&s, WsRequestType::StoreRead, key).len(), 2, "asked on the new link");
}

/// The host refuses the read that asks whether a lost write landed: the change still goes out.
#[test]
fn a_change_goes_out_when_the_read_after_a_lost_write_is_refused() {
    let mut s = on_a_link();
    s.mark_shared_read(Shared::PinnedCommands, 3);
    s.write_shared(Shared::PinnedCommands, json!(["a"]));
    s.connect(Host::quiet());
    let key = "settings/pinned-commands";
    let read = calls(&s, WsRequestType::StoreRead, key).last().expect("a read").0;
    let refused = troupe_protocol::ws::WsError { code: "STORE".into(), message: String::new(), details: None };
    s.apply(Output::Reply { call: read, result: Err(refused) });
    let writes = calls(&s, WsRequestType::StoreWrite, key);
    assert_eq!(writes.len(), 2, "sent again");
    assert_eq!(writes[1].1, json!(["a"]));
}

fn lose(s: &mut State, call: u64) {
    let closed = troupe_protocol::ws::WsError { code: crate::sync::CLOSED.into(), message: String::new(), details: None };
    s.apply(Output::Reply { call, result: Err(closed) });
}

fn answer_last_read(s: &mut State, key: &str, revision: u64, value: &Value) {
    let read = calls(s, WsRequestType::StoreRead, key).last().expect("a read").0;
    let value = model::persistence::stored(value.clone());
    s.apply(Output::Reply { call: read, result: Ok(Some(json!({ "revision": revision, "value": value }))) });
}

/// The lost save landed, and then another device changed the same setting.
#[test]
fn another_devices_newer_value_stands_over_a_lost_save() {
    let mut s = on_a_link();
    let mut record = model::settings::defaults();
    answer_last_read(&mut s, "settings/app", 3, &Value::Object(record.clone()));
    s.set_setting("terminalFontSize", json!(20));
    let writes = calls(&s, WsRequestType::StoreWrite, "settings/app");
    lose(&mut s, writes.last().expect("a write").0);

    record.insert("terminalFontSize".into(), json!(22));
    answer_last_read(&mut s, "settings/app", 5, &Value::Object(record));
    assert_eq!(s.settings.get("terminalFontSize"), &json!(22));
    assert_eq!(calls(&s, WsRequestType::StoreWrite, "settings/app").len(), writes.len(), "nothing goes over it");
}

#[test]
fn a_sign_in_method_another_device_changed_shows_after_a_lost_save() {
    let mut s = on_a_link();
    let key = "acp/auth-methods";
    s.request_read_for_test(Shared::AcpAuthMethods);
    answer_last_read(&mut s, key, 3, &json!({ "a": "old" }));
    s.session.chat.acp.book.remembered_auth_methods.insert("b".into(), "mine".into());
    s.write_shared(Shared::AcpAuthMethods, json!({ "a": "old", "b": "mine" }));
    let write = calls(&s, WsRequestType::StoreWrite, key).last().expect("a write").0;
    lose(&mut s, write);

    answer_last_read(&mut s, key, 4, &json!({ "a": "theirs" }));
    let book = &s.session.chat.acp.book.remembered_auth_methods;
    assert_eq!(serde_json::to_value(book).expect("a record"), json!({ "a": "theirs", "b": "mine" }));
    let write = calls(&s, WsRequestType::StoreWrite, key).last().expect("a write").1.clone();
    assert_eq!(write, json!({ "a": "theirs", "b": "mine" }), "the lost change goes out over it");
}

/// Set, then set back while the first save is in doubt. The first one had landed.
#[test]
fn a_setting_set_back_during_a_lost_save_is_saved() {
    let mut s = on_a_link();
    let mut record = model::settings::defaults();
    let before = record["terminalFontSize"].clone();
    answer_last_read(&mut s, "settings/app", 3, &Value::Object(record.clone()));
    s.set_setting("terminalFontSize", json!(20));
    let write = calls(&s, WsRequestType::StoreWrite, "settings/app").last().expect("a write").0;
    s.set_setting("terminalFontSize", before.clone());
    lose(&mut s, write);

    record.insert("terminalFontSize".into(), json!(20));
    answer_last_read(&mut s, "settings/app", 4, &Value::Object(record));
    let write = calls(&s, WsRequestType::StoreWrite, "settings/app").last().expect("a write").1.clone();
    assert_eq!(write["terminalFontSize"], before);
    assert_eq!(s.settings.get("terminalFontSize"), &before);
}

/// The host's record lacks a field: the record written after a lost save has its default, as
/// every other write does. Without it, the host would take the field as removed.
#[test]
fn a_record_written_after_a_lost_save_has_every_field() {
    let mut s = on_a_link();
    let mut record = model::settings::defaults();
    record.remove("acpTurnTimeoutSecs");
    answer_last_read(&mut s, "settings/app", 3, &Value::Object(record.clone()));
    s.set_setting("terminalFontSize", json!(20));
    let writes = calls(&s, WsRequestType::StoreWrite, "settings/app");
    lose(&mut s, writes[0].0);
    answer_last_read(&mut s, "settings/app", 3, &Value::Object(record));
    let after = calls(&s, WsRequestType::StoreWrite, "settings/app");
    assert!(after.len() > writes.len(), "it is sent again");
    assert!(after[writes.len()].1.as_object().expect("a record").contains_key("acpTurnTimeoutSecs"));
}
