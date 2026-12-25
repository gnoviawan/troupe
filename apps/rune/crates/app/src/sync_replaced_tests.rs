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
fn the_other_store_calls_an_owner_waits_on_are_settled_too() {
    let waited_on = [
        Pending::WriteNotes("chat-1".into()),
        Pending::WriteWorkspace("p-a".into()),
        Pending::RereadPrefs,
        Pending::RereadTerminalLayout("p-a".into()),
    ];
    for pending in waited_on {
        let mut s = on_a_link();
        let call = s.next_ws_call_id(pending.clone());
        s.connect(Host::quiet());
        assert!(!s.session.sync.pending.contains_key(&call), "{pending:?}");
    }
}
