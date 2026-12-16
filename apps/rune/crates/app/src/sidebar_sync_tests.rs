//! The shared sidebar layout on the host (`sidebar_sync`): read and watched with the
//! connection, imported when the host has none, shown when it has one, and edits written with
//! compare-and-set (`sidebar-layout-sync.test.ts` covers the same cases for React).

use client::ws::{Command, Output};
use model::projects::Event as ProjectEvent;
use model::sidebar_layout::{self, Arrangement, Layout, Op, apply};
use serde_json::{Value, json};
use troupe_protocol::ws::{WsError, WsRequestType, WsWatchName};

use super::KEY;
use crate::State;
use crate::tests::{loaded, projects_frame, read_reply};

/// The calls this state sent to the sidebar layout key, newest last: `(call, kind, payload)`.
fn layout_calls(s: &State) -> Vec<(u64, WsRequestType, Value)> {
    s.session
        .sync
        .sent
        .iter()
        .filter_map(|c| match c {
            Command::Call { call, kind, payload, .. } if payload["key"] == KEY => Some((*call, *kind, payload.clone())),
            _ => None,
        })
        .collect()
}

fn last_call(s: &State, kind: WsRequestType) -> (u64, Value) {
    let (id, _, payload) = layout_calls(s).into_iter().rev().find(|(_, k, _)| *k == kind).expect("a layout call");
    (id, payload)
}

fn stored(layout: &Layout) -> Value {
    json!({ "_version": 1, "data": layout })
}

fn names(s: &State) -> Vec<String> {
    s.session.projects.store.projects.iter().map(|p| p.id.clone()).collect()
}

fn shared(arrangement: Arrangement) -> Layout {
    let mut layout = Layout::default();
    apply(&mut layout, &Op::ArrangeProjects { arrangement });
    layout
}

fn cas_failed(call: u64) -> Output {
    Output::Reply { call, result: Err(WsError { code: "STORE_CAS_FAILED".into(), message: "expected value mismatch".into(), details: None }) }
}

fn written(call: u64, value: &Value) -> Output {
    Output::Reply { call, result: Ok(Some(json!({ "revision": 4, "value": value }))) }
}

#[test]
fn the_layout_is_watched_and_read_with_the_connection() {
    let s = loaded();
    assert!(s.session.sync.sent.iter().any(|c| matches!(c, Command::Watch { watch: WsWatchName::Store, scope } if scope == KEY)));
    assert_eq!(layout_calls(&s).iter().filter(|(_, k, _)| *k == WsRequestType::StoreRead).count(), 1);
}

#[test]
fn a_host_without_a_layout_gets_this_devices_order_once_the_list_is_in() {
    let mut s = loaded();
    let (read, _) = last_call(&s, WsRequestType::StoreRead);
    s.apply(read_reply(read, Value::Null));
    let (_, write) = last_call(&s, WsRequestType::StoreWrite);
    assert_eq!(write["expected"], Value::Null, "the import asserts the key is absent");
    let imported = sidebar_layout::parse(&write["value"]["data"]);
    let ids = names(&s);
    assert_eq!(sidebar_layout::project_arrangement(&imported, &ids).ungrouped, ids);
}

#[test]
fn a_shared_layout_reorders_the_store_without_writing_it_back() {
    let mut s = loaded();
    let layout = shared(Arrangement { groups: vec![], ungrouped: vec!["p-c".into(), "p-a".into(), "p-b".into()] });
    let (read, _) = last_call(&s, WsRequestType::StoreRead);
    s.apply(read_reply(read, stored(&layout)));
    assert_eq!(names(&s), ["p-c", "p-a", "p-b"]);
    assert!(layout_calls(&s).iter().all(|(_, k, _)| *k != WsRequestType::StoreWrite));
    assert_eq!(s.session.projects.store.active_project_id, "p-a", "the selection stays");
}

#[test]
fn a_reorder_is_written_against_what_the_host_holds_and_retried_after_a_lost_race() {
    let mut s = loaded();
    let layout = shared(Arrangement { groups: vec![], ungrouped: vec!["p-a".into(), "p-b".into(), "p-c".into()] });
    let (read, _) = last_call(&s, WsRequestType::StoreRead);
    s.apply(read_reply(read, stored(&layout)));
    s.projects_step(ProjectEvent::ReorderProjects(vec!["p-b".into(), "p-a".into(), "p-c".into()]));
    let (write, payload) = last_call(&s, WsRequestType::StoreWrite);
    assert_eq!(payload["expected"], stored(&layout), "the precondition is the value read");

    // Another device pinned a chat first: read again and apply the reorder to its record.
    s.apply(cas_failed(write));
    let mut theirs = layout.clone();
    apply(&mut theirs, &Op::SetPinned { id: "chat".into(), pinned: true, lower: None, upper: None });
    let (reread, _) = last_call(&s, WsRequestType::StoreRead);
    s.apply(read_reply(reread, stored(&theirs)));
    let (retry, payload) = last_call(&s, WsRequestType::StoreWrite);
    assert_ne!(retry, write);
    assert_eq!(payload["expected"], stored(&theirs));
    let next = sidebar_layout::parse(&payload["value"]["data"]);
    assert!(next.chats.contains_key("chat"), "the other device's pin is kept");
    assert_eq!(sidebar_layout::project_arrangement(&next, &names(&s)).ungrouped, ["p-b", "p-a", "p-c"]);
    s.apply(written(retry, &payload["value"]));
    assert_eq!(s.session.sidebar.layout.as_ref(), Some(&next));
}

#[test]
fn an_edit_made_while_a_write_is_out_goes_next() {
    let mut s = loaded();
    let (read, _) = last_call(&s, WsRequestType::StoreRead);
    s.apply(read_reply(read, stored(&shared(Arrangement { groups: vec![], ungrouped: vec!["p-a".into(), "p-b".into(), "p-c".into()] }))));
    s.projects_step(ProjectEvent::ReorderProjects(vec!["p-b".into(), "p-a".into(), "p-c".into()]));
    s.projects_step(ProjectEvent::ReorderProjects(vec!["p-c".into(), "p-b".into(), "p-a".into()]));
    let writes = || layout_calls(&s).into_iter().filter(|(_, k, _)| *k == WsRequestType::StoreWrite).count();
    assert_eq!(writes(), 1, "one write on the wire at a time");
    let (first, payload) = last_call(&s, WsRequestType::StoreWrite);
    s.apply(written(first, &payload["value"]));
    let (second, payload) = last_call(&s, WsRequestType::StoreWrite);
    assert_ne!(second, first);
    let next = sidebar_layout::parse(&payload["value"]["data"]);
    assert_eq!(sidebar_layout::project_arrangement(&next, &names(&s)).ungrouped, ["p-c", "p-b", "p-a"]);
}

#[test]
fn another_devices_write_reorders_the_store() {
    let mut s = loaded();
    let (read, _) = last_call(&s, WsRequestType::StoreRead);
    s.apply(read_reply(read, Value::Null));
    let (import, payload) = last_call(&s, WsRequestType::StoreWrite);
    s.apply(written(import, &payload["value"]));
    let theirs = shared(Arrangement { groups: vec![], ungrouped: vec!["p-b".into(), "p-c".into(), "p-a".into()] });
    s.apply(Output::WatchState { watch: WsWatchName::Store, scope: KEY.into(), state: json!({ "exists": true, "value": stored(&theirs) }) });
    assert_eq!(names(&s), ["p-b", "p-c", "p-a"]);
}

#[test]
fn a_lost_import_shows_the_other_devices_order() {
    let mut s = loaded();
    let (read, _) = last_call(&s, WsRequestType::StoreRead);
    s.apply(read_reply(read, Value::Null));
    let (import, _) = last_call(&s, WsRequestType::StoreWrite);
    s.apply(cas_failed(import));
    let theirs = shared(Arrangement { groups: vec![], ungrouped: vec!["p-c".into(), "p-b".into(), "p-a".into()] });
    let (reread, _) = last_call(&s, WsRequestType::StoreRead);
    s.apply(read_reply(reread, stored(&theirs)));
    assert_eq!(names(&s), ["p-c", "p-b", "p-a"]);
    assert_eq!(layout_calls(&s).iter().filter(|(_, k, _)| *k == WsRequestType::StoreWrite).count(), 1);
}

#[test]
fn a_read_that_lands_before_the_first_list_waits_for_it() {
    let mut s = State::default();
    s.begin();
    s.apply(Output::Status(client::link::Status::Live));
    let (read, _) = last_call(&s, WsRequestType::StoreRead);
    let layout = shared(Arrangement { groups: vec![], ungrouped: vec!["p-b".into(), "p-a".into(), "p-c".into()] });
    s.apply(read_reply(read, stored(&layout)));
    for call in 1..=5 {
        s.apply(read_reply(call, Value::Null));
    }
    s.apply(projects_frame());
    assert_eq!(names(&s), ["p-b", "p-a", "p-c"], "the list follows the shared order, not this device's");
    assert!(layout_calls(&s).iter().all(|(_, k, _)| *k != WsRequestType::StoreWrite));
}
