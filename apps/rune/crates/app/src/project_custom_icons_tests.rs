use client::ws::{Command, Output};
use model::projects::Project;
use serde_json::{Value, json};
use troupe_protocol::ws::{WsRequestType, WsWatchName};

use super::{as_custom_icon, key, update_for};
use crate::State;
use crate::tests::loaded;

const CUSTOM: &str = "data:image/png;base64,Q1VTVE9N";

fn custom() -> Value {
    json!({ "dataUri": CUSTOM, "mime": "image/png", "source": "custom" })
}

fn project(icon: Option<Value>) -> Project {
    let mut value = json!({ "id": "p", "name": "p", "color": "blue" });
    if let Some(icon) = icon {
        value["icon"] = icon;
    }
    serde_json::from_value(value).expect("a project")
}

fn icon_of(s: &State, id: &str) -> Option<Value> {
    s.session.projects.store.projects.iter().find(|p| p.id == id).and_then(|p| p.client.icon.clone())
}

/// The newest call sent for `key` of `kind`.
fn call_for(s: &State, kind: WsRequestType, key: &str) -> Option<(u64, Value)> {
    s.session.sync.sent.iter().rev().find_map(|c| match c {
        Command::Call { call, kind: k, payload, .. } if *k == kind && payload["key"] == key => Some((*call, payload.clone())),
        _ => None,
    })
}

fn watched(s: &State) -> usize {
    s.session.sync.sent.iter().filter(|c| matches!(c, Command::Watch { watch: WsWatchName::Store, scope } if scope.starts_with(super::PREFIX))).count()
}

/// `loaded()` with every project's custom-icon key read: `p-b` holds `icon`, the rest none.
fn with_keys(icon: Option<Value>) -> State {
    let mut s = loaded();
    s.custom_icons_tick();
    for id in ["p-a", "p-b", "p-c"] {
        let (call, _) = call_for(&s, WsRequestType::StoreRead, &key(id)).expect("a read per project");
        let value = if id == "p-b" { icon.clone().map(model::persistence::stored).unwrap_or(Value::Null) } else { Value::Null };
        let revision = if value.is_null() { 0 } else { 4 };
        s.apply(Output::Reply { call, result: Ok(Some(json!({ "value": value, "revision": revision }))) });
    }
    s
}

#[test]
fn every_listed_project_key_is_watched_and_read_once_per_link() {
    let mut s = loaded();
    s.custom_icons_tick();
    assert_eq!(watched(&s), 3);
    for id in ["p-a", "p-b", "p-c"] {
        assert!(call_for(&s, WsRequestType::StoreRead, &key(id)).is_some(), "{id} is read");
    }
    s.custom_icons_tick();
    assert_eq!(watched(&s), 3, "a second poll asks nothing again");
    s.begin();
    s.apply(Output::Status(client::link::Status::Live));
    s.custom_icons_tick();
    assert_eq!(watched(&s), 6, "a new link watches every key again");
}

#[test]
fn a_stored_custom_icon_lands_on_its_project_and_is_never_resolved() {
    let s = with_keys(Some(custom()));
    assert_eq!(icon_of(&s, "p-b"), Some(custom()));
    assert_eq!(icon_of(&s, "p-a"), None, "a project without a key keeps what it has");
    let mut attempts = crate::project_icons::Attempts::default();
    let due = crate::project_icons::due(&s.session.projects.store.projects, &mut attempts, &s.rail.custom_icons, 1.0);
    assert!(due.iter().all(|(id, _)| id != "p-b"), "the resolver leaves a custom icon alone: {due:?}");
}

#[test]
fn another_devices_change_arrives_through_the_watch() {
    let mut s = with_keys(None);
    let frame = |state: Value| Output::WatchState { watch: WsWatchName::Store, scope: key("p-c"), state };
    s.apply(frame(json!({ "exists": true, "value": model::persistence::stored(custom()) })));
    assert_eq!(icon_of(&s, "p-c"), Some(custom()));
    s.apply(frame(json!({ "exists": false })));
    assert_eq!(icon_of(&s, "p-c"), Some(Value::Null), "a removed key clears the custom icon back to the default");
}

#[test]
fn upload_writes_over_the_read_revision_and_reset_deletes() {
    let mut s = with_keys(Some(custom()));
    let next = json!({ "dataUri": "data:image/png;base64,TkVX", "mime": "image/png", "source": "custom" });
    s.set_project_custom_icon("p-a", Some(next.clone()));
    let (_, write) = call_for(&s, WsRequestType::StoreWrite, &key("p-a")).expect("a write");
    assert_eq!(write["baseRevision"], 0);
    assert_eq!(model::persistence::unwrap_stored(write["value"].clone()), next);
    assert_eq!(icon_of(&s, "p-a"), Some(next), "shown at once");

    s.set_project_custom_icon("p-b", None);
    let (_, delete) = call_for(&s, WsRequestType::StoreDelete, &key("p-b")).expect("a delete");
    assert_eq!(delete["baseRevision"], 4);
    assert_eq!(icon_of(&s, "p-b"), Some(Value::Null), "Reset to default clears it for the resolver");
}

#[test]
fn a_key_never_read_is_not_written_and_the_field_says_why() {
    let mut s = loaded();
    s.set_project_custom_icon("p-a", Some(custom()));
    assert!(call_for(&s, WsRequestType::StoreWrite, &key("p-a")).is_none());
    assert!(s.session.project_ui.icon_error.is_some());
}

#[test]
fn a_failed_write_shows_inline_and_reads_the_key_again() {
    let mut s = with_keys(None);
    s.set_project_custom_icon("p-a", Some(custom()));
    let (call, _) = call_for(&s, WsRequestType::StoreWrite, &key("p-a")).expect("a write");
    let reads = |s: &State| s.session.sync.sent.iter().filter(|c| matches!(c, Command::Call { kind: WsRequestType::StoreRead, payload, .. } if payload["key"] == key("p-a"))).count();
    let before = reads(&s);
    s.apply(Output::Reply { call, result: Err(troupe_protocol::ws::WsError { code: "STORE_IO".into(), message: "disk full".into(), details: None }) });
    assert_eq!(s.session.project_ui.icon_error.as_deref(), Some("Could not save the icon. Try again."));
    assert_eq!(reads(&s), before + 1);
}

#[test]
fn the_update_follows_the_key() {
    let custom = custom();
    assert_eq!(update_for(&project(None), None), None, "an unread key changes nothing");
    assert_eq!(update_for(&project(Some(custom.clone())), None), None);
    assert_eq!(update_for(&project(None), Some(Some(&custom))), Some(custom.clone()));
    assert_eq!(update_for(&project(Some(custom.clone())), Some(Some(&custom))), None, "already shown");
    assert_eq!(update_for(&project(Some(custom.clone())), Some(None)), Some(Value::Null), "a removed key clears a custom icon");
    let resolved = json!({ "dataUri": "data:image/png;base64,AA", "source": "file" });
    assert_eq!(update_for(&project(Some(resolved)), Some(None)), None, "a resolved icon stays");
}

#[test]
fn only_a_data_image_uri_is_a_custom_icon() {
    assert_eq!(as_custom_icon(&json!({ "dataUri": CUSTOM, "source": "file" })), Some(json!({ "dataUri": CUSTOM, "mime": "image/png", "source": "custom" })));
    assert_eq!(as_custom_icon(&json!({ "dataUri": "javascript:alert(1)" })), None);
    assert_eq!(as_custom_icon(&Value::Null), None);
}
