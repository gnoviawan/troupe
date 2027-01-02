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

/// The host refuses the read that asks whether a lost write landed: the change is kept, the user
/// is told, and the next change asks again.
#[test]
fn a_change_is_kept_when_the_read_after_a_lost_write_is_refused() {
    let mut s = on_a_link();
    let key = "settings/app";
    let mut record = model::settings::defaults();
    answer_last_read(&mut s, key, 3, &Value::Object(record.clone()));
    s.set_setting("terminalFontSize", json!(20));
    let write = calls(&s, WsRequestType::StoreWrite, key)[0].0;
    lose(&mut s, write);
    let read = calls(&s, WsRequestType::StoreRead, key).last().expect("a read").0;
    let refused = troupe_protocol::ws::WsError { code: "STORE".into(), message: String::new(), details: None };
    s.apply(Output::Reply { call: read, result: Err(refused) });
    assert_eq!(calls(&s, WsRequestType::StoreWrite, key).len(), 1, "nothing goes over the old revision");
    assert_eq!(s.settings.get("terminalFontSize"), &json!(20));
    assert!(s.toasts.visible().iter().any(|t| t.title == "Failed to save the setting"));

    s.set_setting("editorAutoSaveDelayMs", json!(2000));
    record.insert("terminalFontSize".into(), json!(20));
    answer_last_read(&mut s, key, 4, &Value::Object(record));
    let write = calls(&s, WsRequestType::StoreWrite, key).last().expect("a write").1.clone();
    assert_eq!((&write["terminalFontSize"], &write["editorAutoSaveDelayMs"]), (&json!(20), &json!(2000)));
}

/// The same, and the link comes back before the user changes anything else.
#[test]
fn a_kept_change_goes_out_when_the_link_comes_back() {
    let mut s = on_a_link();
    let key = "settings/app";
    let record = Value::Object(model::settings::defaults());
    answer_last_read(&mut s, key, 3, &record);
    s.set_setting("terminalFontSize", json!(20));
    let write = calls(&s, WsRequestType::StoreWrite, key)[0].0;
    lose(&mut s, write);
    let read = calls(&s, WsRequestType::StoreRead, key).last().expect("a read").0;
    let refused = troupe_protocol::ws::WsError { code: "STORE".into(), message: String::new(), details: None };
    s.apply(Output::Reply { call: read, result: Err(refused) });

    s.apply(Output::Status(client::link::Status::Reconnecting { tries: 1, delay_s: 0.0 }));
    s.apply(Output::Status(client::link::Status::Live));
    assert!(calls(&s, WsRequestType::StoreRead, key).last().expect("a read").0 > read, "asked again");
    answer_last_read(&mut s, key, 3, &record);
    let writes = calls(&s, WsRequestType::StoreWrite, key);
    assert_eq!(writes.last().expect("a write").1["terminalFontSize"], json!(20));
    assert_eq!(writes.len(), 2);
}

/// Reconnect reads the settings while a change is on its way: another device's time limit shows,
/// and is the one sent to the host.
#[test]
fn a_read_during_a_save_does_not_bring_back_an_old_time_limit() {
    let mut s = on_a_link();
    let key = "settings/app";
    let mut record = model::settings::defaults();
    record.insert("acpTurnTimeoutSecs".into(), json!(60));
    answer_last_read(&mut s, key, 3, &Value::Object(record.clone()));
    s.connect(Host::quiet());
    s.set_setting("terminalFontSize", json!(20));
    record.insert("acpTurnTimeoutSecs".into(), json!(120));
    answer_last_read(&mut s, key, 4, &Value::Object(record));
    assert_eq!(s.settings.get("acpTurnTimeoutSecs"), &json!(120));
    assert_eq!(s.settings.get("terminalFontSize"), &json!(20));
}

/// Another device forgot a sign-in method while two saves were on their way.
#[test]
fn a_sign_in_method_another_device_removed_stays_removed() {
    for lost in [false, true] {
        let mut s = on_a_link();
        let key = "acp/auth-methods";
        s.request_read_for_test(Shared::AcpAuthMethods);
        answer_last_read(&mut s, key, 3, &json!({ "gone": "x" }));
        s.write_shared(Shared::AcpAuthMethods, json!({ "gone": "x", "a": "1" }));
        s.write_shared(Shared::AcpAuthMethods, json!({ "gone": "x", "a": "1", "b": "2" }));
        let write = calls(&s, WsRequestType::StoreWrite, key)[0].0;
        if lost {
            lose(&mut s, write);
            answer_last_read(&mut s, key, 5, &json!({ "a": "1" }));
        } else {
            let value = model::persistence::stored(json!({ "a": "1" }));
            s.apply(Output::Reply { call: write, result: Ok(Some(json!({ "revision": 5, "value": value, "merged": true }))) });
        }
        let write = calls(&s, WsRequestType::StoreWrite, key).last().expect("a write").1.clone();
        assert_eq!(write, json!({ "a": "1", "b": "2" }), "lost {lost}");
    }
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

/// The user set a value and set it back while Reconnect read the settings.
#[test]
fn a_setting_set_back_during_a_read_is_saved() {
    let mut s = on_a_link();
    let key = "settings/app";
    let mut record = model::settings::defaults();
    let before = record["terminalFontSize"].clone();
    answer_last_read(&mut s, key, 3, &Value::Object(record.clone()));
    s.connect(Host::quiet());
    s.set_setting("terminalFontSize", json!(20));
    s.set_setting("terminalFontSize", before.clone());
    record.insert("terminalFontSize".into(), json!(22));
    answer_last_read(&mut s, key, 4, &Value::Object(record.clone()));
    assert_eq!(s.settings.get("terminalFontSize"), &before);
    let write = calls(&s, WsRequestType::StoreWrite, key).last().expect("a write").0;
    let value = model::persistence::stored(Value::Object(record));
    s.apply(Output::Reply { call: write, result: Ok(Some(json!({ "revision": 4, "value": value, "merged": true }))) });
    let write = calls(&s, WsRequestType::StoreWrite, key).last().expect("a write").1.clone();
    assert_eq!(write["terminalFontSize"], before);
}

/// Another device removed the field that a lost save had changed.
#[test]
fn a_field_removed_during_a_lost_save_stays_removed() {
    let mut s = on_a_link();
    let key = "acp/auth-methods";
    s.request_read_for_test(Shared::AcpAuthMethods);
    answer_last_read(&mut s, key, 3, &json!({ "gone": "x" }));
    s.write_shared(Shared::AcpAuthMethods, json!({ "gone": "y", "a": "1" }));
    let write = calls(&s, WsRequestType::StoreWrite, key)[0].0;
    lose(&mut s, write);
    answer_last_read(&mut s, key, 5, &json!({}));
    assert_eq!(calls(&s, WsRequestType::StoreWrite, key).last().expect("a write").1, json!({ "a": "1" }));
}

#[test]
fn a_project_that_was_loading_loads_on_the_new_link() {
    for terminals in [false, true] {
        let mut s = crate::tests::showing_alpha();
        s.session.host = Some(Host::quiet());
        if terminals {
            s.apply(crate::tests::read_reply(8, Value::Null));
        }
        let key = model::persistence::key("p-a");
        let before = calls(&s, WsRequestType::StoreRead, &key).len();
        assert_eq!(s.session.workspace.project(), None, "still loading");
        s.connect(Host::quiet());
        let reads = calls(&s, WsRequestType::StoreRead, &key);
        assert_eq!(reads.len(), before + 1, "terminals {terminals}");
        s.apply(crate::tests::read_reply(reads.last().expect("a read").0, Value::Null));
        let read = calls(&s, WsRequestType::StoreRead, "terminals/p-a").last().expect("its terminals").0;
        s.apply(crate::tests::read_reply(read, Value::Null));
        assert_eq!(s.session.workspace.project(), Some("p-a"));
    }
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

/// How often the link in use was asked for `path`.
fn asked(s: &State, path: &str) -> usize {
    s.session.host.as_ref().expect("a link").asked(path).len()
}

fn folder_read(dir: &str) -> String {
    format!("/fs/ls?path={}", ui::composer::encode_query(dir))
}

#[test]
fn a_shell_list_the_replaced_link_lost_is_asked_again() {
    let mut s = on_a_link();
    s.fetch_shells();
    assert_eq!(asked(&s, "/shells"), 1);
    s.connect(Host::quiet());
    assert_eq!(asked(&s, "/shells"), 1, "asked on the new link");
    s.shells_listed(Ok(json!({ "available": [] })));
    assert!(!s.settings_ui.shells_loading);
    s.connect(Host::quiet());
    assert_eq!(asked(&s, "/shells"), 0, "a list that arrived is kept");
}

#[test]
fn skills_the_replaced_link_lost_are_asked_again() {
    let mut s = on_a_link();
    s.fetch_skills_for(String::new());
    s.fetch_skills_for("/w/alpha".into());
    s.skills_listed(String::new(), Ok(json!([])));
    s.connect(Host::quiet());
    assert_eq!(asked(&s, &format!("/skills?projectRoot={}", ui::composer::encode_query("/w/alpha"))), 1);
    assert_eq!(asked(&s, "/skills"), 0, "a list that arrived is kept");
    assert!(s.session.composer.skills_loading.contains("/w/alpha"));
}

#[test]
fn explorer_reads_the_replaced_link_lost_go_again() {
    let mut s = crate::tests::showing_alpha();
    s.session.host = Some(Host::quiet());
    s.sync_explorer();
    assert_eq!(asked(&s, &folder_read("/w/alpha")), 1);
    s.session.explorer.query = rune::TextEdit::new("main");
    s.sync_explorer();
    s.now += 5.0;
    s.sync_explorer();
    assert_eq!(asked(&s, "/search/content"), 1);

    s.connect(Host::quiet());
    s.sync_explorer();
    assert_eq!(asked(&s, &folder_read("/w/alpha")), 1, "the folder is read on the new link");
    assert_eq!(asked(&s, "/search/content"), 1, "the search runs on the new link");
}

#[test]
fn git_history_reads_the_replaced_link_lost_go_again() {
    let mut s = on_a_link();
    s.refresh_log("/w/alpha");
    s.load_commit_detail("/w/alpha", "aaaaaaa1");
    s.session.history.diffs.insert("tab".into(), crate::git_history::Read::Loading);
    s.connect(Host::quiet());
    assert_eq!(asked(&s, "/git/log"), 1);
    assert_eq!(asked(&s, "/git/commit-detail"), 1);
    assert!(!s.session.history.diffs.contains_key("tab"), "the next frame reads the diff again");
}

#[test]
fn a_factory_key_read_the_replaced_link_lost_goes_again() {
    let mut s = on_a_link();
    s.session.chat.factory_key.push(model::acp::Effect::ReadFactoryKeyStatus { retry: 1 });
    s.connect(Host::quiet());
    assert_eq!(asked(&s, "/acp/factory-key"), 1);
}

#[test]
fn a_canvas_can_be_opened_after_the_link_that_looked_for_it_was_replaced() {
    let mut s = crate::tests::showing_alpha();
    s.session.host = Some(Host::quiet());
    s.open_project_canvas();
    assert_eq!(asked(&s, &folder_read("/w/alpha")), 1);
    s.connect(Host::quiet());
    s.open_project_canvas();
    assert_eq!(asked(&s, &folder_read("/w/alpha")), 1);
}

#[test]
fn busy_flags_of_calls_the_replaced_link_lost_are_cleared() {
    let mut s = on_a_link();
    let chat = crate::composer::Host::Chat("chat-1".into());
    s.stop_comu_agent("chat-1".into());
    s.stop_browser_agent("chat-1".into());
    s.settings_ui.time_limits_reading = true;
    let draft = s.draft_mut(&chat);
    draft.factory_key_saving = true;
    draft.mention_search.root = Some("/w/alpha".into());
    draft.mention_search.query = "main".into();
    draft.mention_search.due = Some(0.0);
    s.fire_mention_search(&chat);

    s.connect(Host::quiet());
    s.stop_comu_agent("chat-1".into());
    assert_eq!(asked(&s, "/host/comu/stop"), 1, "Stop works again");
    assert!(!s.browser_stop_pending("chat-1"));
    assert!(!s.settings_ui.time_limits_reading);
    let draft = s.draft_mut(&chat);
    assert!(!draft.factory_key_saving);
    assert!(!draft.mention_search.pending);
}
