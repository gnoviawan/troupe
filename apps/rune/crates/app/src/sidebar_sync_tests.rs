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

/// The watch's first frame: the key's state, as the host answers a `watch`.
fn first_frame(value: Option<&Layout>) -> Output {
    let state = match value {
        Some(layout) => json!({ "exists": true, "value": stored(layout) }),
        None => json!({ "exists": false }),
    };
    Output::WatchState { watch: WsWatchName::Store, scope: KEY.into(), state }
}

#[test]
fn the_layout_is_watched_with_the_connection_and_takes_no_call() {
    let s = loaded();
    assert!(s.session.sync.sent.iter().any(|c| matches!(c, Command::Watch { watch: WsWatchName::Store, scope } if scope == KEY)));
    assert!(layout_calls(&s).is_empty(), "the boot calls keep their numbers");
}

#[test]
fn a_host_without_a_layout_gets_this_devices_order_once_the_list_is_in() {
    let mut s = loaded();
    s.apply(first_frame(None));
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
    s.apply(first_frame(Some(&layout)));
    assert_eq!(names(&s), ["p-c", "p-a", "p-b"]);
    assert!(layout_calls(&s).iter().all(|(_, k, _)| *k != WsRequestType::StoreWrite));
    assert_eq!(s.session.projects.store.active_project_id, "p-a", "the selection stays");
}

#[test]
fn a_reorder_is_written_against_what_the_host_holds_and_retried_after_a_lost_race() {
    let mut s = loaded();
    let layout = shared(Arrangement { groups: vec![], ungrouped: vec!["p-a".into(), "p-b".into(), "p-c".into()] });
    s.apply(first_frame(Some(&layout)));
    s.projects_step(ProjectEvent::ReorderProjects(vec!["p-b".into(), "p-a".into(), "p-c".into()]));
    let (write, payload) = last_call(&s, WsRequestType::StoreWrite);
    assert_eq!(payload["expected"], stored(&layout), "the precondition is the value read");

    // Another device reordered first: its order is shown, and this one is not written over it.
    s.apply(cas_failed(write));
    let theirs = shared(Arrangement { groups: vec![], ungrouped: vec!["p-c".into(), "p-a".into(), "p-b".into()] });
    let (reread, _) = last_call(&s, WsRequestType::StoreRead);
    s.apply(read_reply(reread, stored(&theirs)));
    assert_eq!(names(&s), ["p-c", "p-a", "p-b"]);
    assert_eq!(last_call(&s, WsRequestType::StoreWrite).0, write, "no second write");
}

/// The host's `is_valid_command_id`: 1-128 characters of `[A-Za-z0-9_-]`.
fn valid_command_id(id: &Value) -> bool {
    id.as_str().is_some_and(|id| (1..=128).contains(&id.len()) && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_'))
}

#[test]
fn writes_carry_a_command_id_through_the_ledgered_path() {
    let mut s = loaded();
    s.apply(first_frame(None));
    let ledgered = s.session.sync.sent.iter().any(|c| {
        matches!(c, Command::Call { kind: WsRequestType::StoreWrite, payload, ledgered: true, .. } if payload["key"] == KEY)
    });
    assert!(ledgered, "a resend after a dropped socket reuses the write's frame");
}

#[test]
fn each_write_carries_its_own_command_id_in_the_payload_the_host_checks() {
    let mut s = loaded();
    s.apply(first_frame(None));
    let (import_call, import) = last_call(&s, WsRequestType::StoreWrite);
    assert!(valid_command_id(&import["commandId"]), "the import is refused without one: {import}");
    s.apply(written(import_call, &import["value"]));
    assert!(s.sidebar_apply(Op::FoldProjects { ids: vec!["p-a".into()], collapsed: Some(true) }));
    let (fold_call, fold) = last_call(&s, WsRequestType::StoreWrite);
    assert_ne!(fold_call, import_call);
    assert!(valid_command_id(&fold["commandId"]), "the fold is refused without one: {fold}");
    assert_ne!(fold["commandId"], import["commandId"], "a fold is not a resend of the import");
}

#[test]
fn a_failed_import_is_tried_again_on_the_next_frame() {
    let mut s = loaded();
    s.apply(first_frame(None));
    let (import, _) = last_call(&s, WsRequestType::StoreWrite);
    s.apply(Output::Reply { call: import, result: Err(WsError { code: "closed".into(), message: "socket closed".into(), details: None }) });
    assert!(!s.session.sidebar.settled);
    s.apply(first_frame(None));
    let (again, _) = last_call(&s, WsRequestType::StoreWrite);
    assert_ne!(again, import);
}

#[test]
fn a_new_project_from_the_registry_takes_the_shared_arrangement_instead_of_writing() {
    let mut s = loaded();
    let layout = shared(Arrangement {
        groups: vec![model::sidebar_layout::ArrangedGroup { id: "g".into(), name: "G".into(), color: None, collapsed: false, project_ids: vec!["p-d".into()] }],
        ungrouped: vec!["p-a".into(), "p-b".into(), "p-c".into()],
    });
    s.apply(first_frame(Some(&layout)));
    let writes_before = layout_calls(&s).iter().filter(|(_, k, _)| *k == WsRequestType::StoreWrite).count();
    let project = |id: &str| json!({ "id": id, "name": id, "color": "blue", "path": format!("/w/{id}"), "isArchived": false, "isDefault": false });
    s.apply(Output::WatchState {
        watch: WsWatchName::Projects,
        scope: String::new(),
        state: json!({ "projects": [project("p-a"), project("p-b"), project("p-c"), project("p-d")], "defaultProjectId": "p-a" }),
    });
    let writes_after = layout_calls(&s).iter().filter(|(_, k, _)| *k == WsRequestType::StoreWrite).count();
    assert_eq!(writes_after, writes_before, "a registry refresh is not an edit");
    let group = s.session.projects.store.groups.iter().find(|g| g.id == "g").expect("the shared group");
    assert_eq!(group.project_ids, ["p-d"], "the other device's grouping holds");
}

#[test]
fn a_frame_missed_while_writing_is_read_after_the_write() {
    let mut s = loaded();
    let layout = shared(Arrangement { groups: vec![], ungrouped: vec!["p-a".into(), "p-b".into(), "p-c".into()] });
    s.apply(first_frame(Some(&layout)));
    s.projects_step(ProjectEvent::ReorderProjects(vec!["p-b".into(), "p-a".into(), "p-c".into()]));
    let (write, payload) = last_call(&s, WsRequestType::StoreWrite);
    let reads_before = layout_calls(&s).iter().filter(|(_, k, _)| *k == WsRequestType::StoreRead).count();
    s.apply(Output::WatchDelta { watch: WsWatchName::Store, scope: KEY.into(), delta: json!({ "exists": true, "value": payload["value"] }) });
    s.apply(written(write, &payload["value"]));
    let reads_after = layout_calls(&s).iter().filter(|(_, k, _)| *k == WsRequestType::StoreRead).count();
    assert_eq!(reads_after, reads_before + 1, "the host is read once the write settles");
}

#[test]
fn a_missed_frame_read_waits_for_the_edit_sent_after_the_import() {
    let mut s = loaded();
    s.apply(first_frame(None));
    let (import, payload) = last_call(&s, WsRequestType::StoreWrite);
    s.projects_step(ProjectEvent::ReorderProjects(vec!["p-b".into(), "p-a".into(), "p-c".into()]));
    s.apply(Output::WatchDelta { watch: WsWatchName::Store, scope: KEY.into(), delta: json!({ "exists": true, "value": payload["value"] }) });
    let reads = |s: &State| layout_calls(s).iter().filter(|(_, k, _)| *k == WsRequestType::StoreRead).count();
    let reads_before = reads(&s);
    s.apply(written(import, &payload["value"]));
    let (edit, edit_payload) = last_call(&s, WsRequestType::StoreWrite);
    assert_ne!(edit, import, "the edit made during the import goes out");
    assert_eq!(reads(&s), reads_before, "no read while the edit's write is out");
    s.apply(written(edit, &edit_payload["value"]));
    assert_eq!(reads(&s), reads_before + 1, "the missed frame is read once the edit settles");
}

#[test]
fn an_edit_made_while_a_write_is_out_goes_next() {
    let mut s = loaded();
    s.apply(first_frame(Some(&shared(Arrangement { groups: vec![], ungrouped: vec!["p-a".into(), "p-b".into(), "p-c".into()] }))));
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
    s.apply(first_frame(None));
    let (import, payload) = last_call(&s, WsRequestType::StoreWrite);
    s.apply(written(import, &payload["value"]));
    let theirs = shared(Arrangement { groups: vec![], ungrouped: vec!["p-b".into(), "p-c".into(), "p-a".into()] });
    s.apply(Output::WatchState { watch: WsWatchName::Store, scope: KEY.into(), state: json!({ "exists": true, "value": stored(&theirs) }) });
    assert_eq!(names(&s), ["p-b", "p-c", "p-a"]);
}

#[test]
fn a_lost_import_shows_the_other_devices_order() {
    let mut s = loaded();
    s.apply(first_frame(None));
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
    let layout = shared(Arrangement { groups: vec![], ungrouped: vec!["p-b".into(), "p-a".into(), "p-c".into()] });
    s.apply(first_frame(Some(&layout)));
    for call in 1..=5 {
        s.apply(read_reply(call, Value::Null));
    }
    s.apply(projects_frame());
    assert_eq!(names(&s), ["p-b", "p-a", "p-c"], "the list follows the shared order, not this device's");
    assert!(layout_calls(&s).iter().all(|(_, k, _)| *k != WsRequestType::StoreWrite));
}

#[test]
fn arrangements_queued_behind_a_lost_one_are_dropped_too() {
    let mut s = loaded();
    let layout = shared(Arrangement { groups: vec![], ungrouped: vec!["p-a".into(), "p-b".into(), "p-c".into()] });
    s.apply(first_frame(Some(&layout)));
    s.projects_step(ProjectEvent::ReorderProjects(vec!["p-b".into(), "p-a".into(), "p-c".into()]));
    let (write, _) = last_call(&s, WsRequestType::StoreWrite);
    // A second reorder, taken before the other device's edit reached this one, waits behind it.
    s.projects_step(ProjectEvent::ReorderProjects(vec!["p-b".into(), "p-c".into(), "p-a".into()]));
    s.apply(cas_failed(write));
    let theirs = shared(Arrangement {
        groups: vec![model::sidebar_layout::ArrangedGroup { id: "g".into(), name: "G".into(), color: None, collapsed: false, project_ids: vec!["p-c".into()] }],
        ungrouped: vec!["p-a".into(), "p-b".into()],
    });
    let (reread, _) = last_call(&s, WsRequestType::StoreRead);
    s.apply(read_reply(reread, stored(&theirs)));
    assert_eq!(last_call(&s, WsRequestType::StoreWrite).0, write, "the queued snapshot is not written over their group");
    assert_eq!(s.session.projects.store.groups.iter().map(|g| g.id.as_str()).collect::<Vec<_>>(), ["g"]);
}

#[test]
fn a_frame_missed_while_a_dropped_arrangement_is_reread_is_read_again() {
    let mut s = loaded();
    let layout = shared(Arrangement { groups: vec![], ungrouped: vec!["p-a".into(), "p-b".into(), "p-c".into()] });
    s.apply(first_frame(Some(&layout)));
    s.projects_step(ProjectEvent::ReorderProjects(vec!["p-b".into(), "p-a".into(), "p-c".into()]));
    let (write, _) = last_call(&s, WsRequestType::StoreWrite);
    s.apply(cas_failed(write));
    let (reread, _) = last_call(&s, WsRequestType::StoreRead);
    let sampled = shared(Arrangement {
        groups: vec![model::sidebar_layout::ArrangedGroup { id: "g".into(), name: "G".into(), color: None, collapsed: false, project_ids: vec!["p-c".into()] }],
        ungrouped: vec!["p-a".into(), "p-b".into()],
    });
    let newer = shared(Arrangement { groups: vec![], ungrouped: vec!["p-c".into(), "p-b".into(), "p-a".into()] });
    // The host commits a newer order after it samples the read, and the watch frame arrives first.
    s.apply(Output::WatchDelta { watch: WsWatchName::Store, scope: KEY.into(), delta: json!({ "exists": true, "value": stored(&newer) }) });
    s.apply(read_reply(reread, stored(&sampled)));
    let (second, _) = last_call(&s, WsRequestType::StoreRead);
    assert_ne!(second, reread, "the dropped arrangement leaves no write, so the missed frame is read");
    s.apply(read_reply(second, stored(&newer)));
    assert_eq!(names(&s), ["p-c", "p-b", "p-a"]);
    assert_eq!(last_call(&s, WsRequestType::StoreWrite).0, write, "the dropped arrangement is not written");
}

#[test]
fn a_frame_missed_during_a_read_is_read_again() {
    let mut s = loaded();
    s.apply(first_frame(None));
    let (import, _) = last_call(&s, WsRequestType::StoreWrite);
    s.apply(cas_failed(import));
    let (first, _) = last_call(&s, WsRequestType::StoreRead);
    let theirs = shared(Arrangement { groups: vec![], ungrouped: vec!["p-c".into(), "p-b".into(), "p-a".into()] });
    let newer = shared(Arrangement { groups: vec![], ungrouped: vec!["p-b".into(), "p-c".into(), "p-a".into()] });
    // A newer write lands after the host took the read's snapshot but before its reply.
    s.apply(Output::WatchDelta { watch: WsWatchName::Store, scope: KEY.into(), delta: json!({ "exists": true, "value": stored(&newer) }) });
    s.apply(read_reply(first, stored(&theirs)));
    let (second, _) = last_call(&s, WsRequestType::StoreRead);
    assert_ne!(second, first, "the missed frame is read");
    s.apply(read_reply(second, stored(&newer)));
    assert_eq!(names(&s), ["p-b", "p-c", "p-a"]);
}

#[test]
fn unreadable_prefs_hold_the_import_until_a_record_exists() {
    let mut s = crate::tests::connected();
    s.apply(first_frame(None));
    for call in 1..=5 {
        if call == 3 {
            s.apply(Output::Reply { call, result: Err(WsError { code: "closed".into(), message: "socket closed".into(), details: None }) });
        } else {
            s.apply(read_reply(call, Value::Null));
        }
    }
    s.apply(projects_frame());
    assert!(layout_calls(&s).iter().all(|(_, k, _)| *k != WsRequestType::StoreWrite), "no groupless import");
    let theirs = shared(Arrangement { groups: vec![], ungrouped: vec!["p-c".into(), "p-a".into(), "p-b".into()] });
    s.apply(Output::WatchDelta { watch: WsWatchName::Store, scope: KEY.into(), delta: json!({ "exists": true, "value": stored(&theirs) }) });
    assert_eq!(names(&s), ["p-c", "p-a", "p-b"]);
}

fn read_failed(call: u64) -> Output {
    Output::Reply { call, result: Err(WsError { code: "closed".into(), message: "socket closed".into(), details: None }) }
}

fn reads(s: &State) -> usize {
    layout_calls(s).iter().filter(|(_, k, _)| *k == WsRequestType::StoreRead).count()
}

#[test]
fn a_failed_read_is_read_again_before_the_next_write() {
    let mut s = loaded();
    s.apply(first_frame(None));
    let (import, _) = last_call(&s, WsRequestType::StoreWrite);
    s.apply(cas_failed(import));
    let (read, _) = last_call(&s, WsRequestType::StoreRead);
    s.apply(read_failed(read));
    // Another device's record came with the lost import; the next link reads it.
    s.apply(Output::Status(client::link::Status::Reconnecting { tries: 1, delay_s: 1.0 }));
    s.apply(Output::Status(client::link::Status::Live));
    let (again, _) = last_call(&s, WsRequestType::StoreRead);
    assert_ne!(again, read, "the link reads the record again");
    let theirs = shared(Arrangement { groups: vec![], ungrouped: vec!["p-c".into(), "p-b".into(), "p-a".into()] });
    s.apply(read_reply(again, stored(&theirs)));
    assert_eq!(names(&s), ["p-c", "p-b", "p-a"]);
}

#[test]
fn a_record_gone_from_the_host_is_confirmed_then_imported_again() {
    let mut s = loaded();
    let layout = shared(Arrangement { groups: vec![], ungrouped: vec!["p-a".into(), "p-b".into(), "p-c".into()] });
    s.apply(first_frame(Some(&layout)));
    let writes = |s: &State| layout_calls(s).iter().filter(|(_, k, _)| *k == WsRequestType::StoreWrite).count();
    let before = writes(&s);
    s.apply(Output::WatchDelta { watch: WsWatchName::Store, scope: KEY.into(), delta: json!({ "exists": false }) });
    assert_eq!(writes(&s), before, "an absent frame alone writes nothing");
    let (read, _) = last_call(&s, WsRequestType::StoreRead);
    s.apply(read_reply(read, Value::Null));
    let (_, payload) = last_call(&s, WsRequestType::StoreWrite);
    assert_eq!(writes(&s), before + 1, "confirmed gone: this device imports again");
    assert_eq!(payload["expected"], Value::Null);
}

#[test]
fn a_record_of_a_later_version_is_never_written_over() {
    let mut s = loaded();
    s.apply(Output::WatchState {
        watch: WsWatchName::Store,
        scope: KEY.into(),
        state: json!({ "exists": true, "value": { "_version": 1, "data": { "version": 2, "everything": "new" } } }),
    });
    s.projects_step(ProjectEvent::ReorderProjects(vec!["p-b".into(), "p-a".into(), "p-c".into()]));
    assert!(layout_calls(&s).iter().all(|(_, k, _)| *k != WsRequestType::StoreWrite));
    assert!(s.session.sidebar.shown().is_none(), "the rail keeps its device-only behaviour");
    assert_eq!(names(&s), ["p-b", "p-a", "p-c"]);
}

#[test]
fn prefs_unreadable_at_boot_are_read_again_on_the_next_link_and_then_imported() {
    let mut s = crate::tests::connected();
    s.apply(first_frame(None));
    for call in 1..=5 {
        if call == 3 {
            s.apply(read_failed(call));
        } else {
            s.apply(read_reply(call, Value::Null));
        }
    }
    s.apply(projects_frame());
    assert!(layout_calls(&s).iter().all(|(_, k, _)| *k != WsRequestType::StoreWrite));
    s.apply(Output::Status(client::link::Status::Reconnecting { tries: 1, delay_s: 1.0 }));
    s.apply(Output::Status(client::link::Status::Live));
    let prefs_read = s.session.sync.sent.iter().rev().find_map(|c| match c {
        Command::Call { call, kind: WsRequestType::StoreRead, payload, .. }
            if payload["key"].as_str().is_some_and(|k| k.ends_with(crate::sync::PREFS_KEY)) => Some(*call),
        _ => None,
    });
    let call = prefs_read.expect("the prefs are read again");
    let prefs = json!({ "_version": 1, "data": { "projects": {}, "groups": [{ "id": "g", "name": "Saved", "projectIds": ["p-b"] }], "order": [] } });
    s.apply(Output::Reply { call, result: Ok(Some(json!({ "value": prefs, "revision": 2 }))) });
    let (_, payload) = last_call(&s, WsRequestType::StoreWrite);
    let imported = sidebar_layout::parse(&payload["value"]["data"]);
    assert!(imported.groups.contains_key("g"), "the saved group is imported");
}

#[test]
fn a_refused_arrangement_leaves_the_store_once_the_read_shows_another_order() {
    let mut s = loaded();
    let layout = shared(Arrangement { groups: vec![], ungrouped: vec!["p-a".into(), "p-b".into(), "p-c".into()] });
    s.apply(first_frame(Some(&layout)));
    s.projects_step(ProjectEvent::ReorderProjects(vec!["p-b".into(), "p-a".into(), "p-c".into()]));
    let (write, _) = last_call(&s, WsRequestType::StoreWrite);
    s.apply(cas_failed(write));
    // The read says whether the race was lost to an arrangement (the reorder goes) or to a chat
    // edit (it goes again): until then the store keeps it.
    assert_eq!(names(&s), ["p-b", "p-a", "p-c"]);
    // A project selected before the read lands queues nothing.
    s.projects_step(ProjectEvent::SelectProject("p-b".into()));
    let (reread, _) = last_call(&s, WsRequestType::StoreRead);
    let theirs = shared(Arrangement {
        groups: vec![model::sidebar_layout::ArrangedGroup { id: "g".into(), name: "G".into(), color: None, collapsed: false, project_ids: vec!["p-c".into()] }],
        ungrouped: vec!["p-a".into(), "p-b".into()],
    });
    s.apply(read_reply(reread, stored(&theirs)));
    assert_eq!(last_call(&s, WsRequestType::StoreWrite).0, write, "nothing is written over their group");
    assert_eq!(names(&s), ["p-a", "p-b", "p-c"]);
    assert_eq!(s.session.projects.store.groups.iter().map(|g| g.id.as_str()).collect::<Vec<_>>(), ["g"]);
}

#[test]
fn a_lost_race_reread_that_finds_a_later_version_writes_nothing_over_it() {
    let mut s = loaded();
    let layout = shared(Arrangement { groups: vec![], ungrouped: vec!["p-a".into(), "p-b".into(), "p-c".into()] });
    s.apply(first_frame(Some(&layout)));
    s.sidebar_apply(Op::SetFocusMode { on: false });
    let (write, _) = last_call(&s, WsRequestType::StoreWrite);
    s.apply(cas_failed(write));
    let (reread, _) = last_call(&s, WsRequestType::StoreRead);
    s.apply(read_reply(reread, json!({ "_version": 1, "data": { "version": 2, "new": true } })));
    assert_eq!(last_call(&s, WsRequestType::StoreWrite).0, write, "nothing is written over the later version");
    assert!(s.session.sidebar.shown().is_none());
}

#[test]
fn an_edit_reads_again_after_a_lost_imports_read_failed() {
    let mut s = loaded();
    s.apply(first_frame(None));
    let (import, _) = last_call(&s, WsRequestType::StoreWrite);
    s.apply(cas_failed(import));
    let (read, _) = last_call(&s, WsRequestType::StoreRead);
    s.apply(read_failed(read));
    s.projects_step(ProjectEvent::ReorderProjects(vec!["p-b".into(), "p-a".into(), "p-c".into()]));
    let (again, _) = last_call(&s, WsRequestType::StoreRead);
    assert_ne!(again, read, "the edit reads the record again");
    let theirs = shared(Arrangement { groups: vec![], ungrouped: vec!["p-c".into(), "p-b".into(), "p-a".into()] });
    s.apply(read_reply(again, stored(&theirs)));
    assert_eq!(names(&s), ["p-c", "p-b", "p-a"]);
}

#[test]
fn a_queued_arrangement_is_not_written_over_another_devices_arrangement_change() {
    let mut s = loaded();
    let layout = shared(Arrangement { groups: vec![], ungrouped: vec!["p-a".into(), "p-b".into(), "p-c".into()] });
    s.apply(first_frame(Some(&layout)));
    s.projects_step(ProjectEvent::ReorderProjects(vec!["p-b".into(), "p-a".into(), "p-c".into()]));
    let (write, payload) = last_call(&s, WsRequestType::StoreWrite);
    // A second reorder waits; another device reorders while the first write is out.
    s.projects_step(ProjectEvent::ReorderProjects(vec!["p-a".into(), "p-c".into(), "p-b".into()]));
    let theirs = shared(Arrangement { groups: vec![], ungrouped: vec!["p-c".into(), "p-a".into(), "p-b".into()] });
    s.apply(Output::WatchDelta { watch: WsWatchName::Store, scope: KEY.into(), delta: json!({ "exists": true, "value": stored(&theirs) }) });
    s.apply(written(write, &payload["value"]));
    let (read, _) = last_call(&s, WsRequestType::StoreRead);
    s.apply(read_reply(read, stored(&theirs)));
    assert_eq!(last_call(&s, WsRequestType::StoreWrite).0, write, "the queued reorder is not written");
    assert_eq!(names(&s), ["p-c", "p-a", "p-b"]);
}

/// The prefs reads sent since `after` (call ids), oldest first.
fn prefs_reads(s: &State, after: u64) -> Vec<u64> {
    s.session
        .sync
        .sent
        .iter()
        .filter_map(|c| match c {
            Command::Call { call, kind: WsRequestType::StoreRead, payload, .. }
                if *call > after && payload["key"].as_str().is_some_and(|k| k.ends_with(crate::sync::PREFS_KEY)) =>
            {
                Some(*call)
            }
            _ => None,
        })
        .collect()
}

/// A connected state whose boot prefs read failed (call 3), with the first list in.
fn prefs_unread_state() -> State {
    let mut s = crate::tests::connected();
    s.apply(first_frame(None));
    for call in 1..=5 {
        if call == 3 {
            s.apply(read_failed(call));
        } else {
            s.apply(read_reply(call, Value::Null));
        }
    }
    s.apply(projects_frame());
    assert!(s.session.sidebar.prefs_unread);
    s
}

fn saved_prefs(order: &[&str]) -> Value {
    json!({ "_version": 1, "data": { "projects": {}, "groups": [{ "id": "g", "name": "Saved", "projectIds": ["p-b"] }], "order": order } })
}

fn last_call_id(s: &State) -> u64 {
    s.session.sync.sent.iter().filter_map(|c| match c { Command::Call { call, .. } => Some(*call), _ => None }).max().unwrap_or(0)
}

#[test]
fn unreadable_prefs_are_read_again_on_a_timer_then_imported_with_their_order() {
    let mut s = prefs_unread_state();
    let before = last_call_id(&s);
    assert_eq!(s.sidebar_prefs_tick(100.0), Some(101.0), "the first read again is a second away");
    assert!(prefs_reads(&s, before).is_empty());
    assert_eq!(s.sidebar_prefs_tick(101.0), None);
    let reads = prefs_reads(&s, before);
    assert_eq!(reads.len(), 1, "the prefs are read again without a new link");
    s.apply(Output::Reply { call: reads[0], result: Ok(Some(json!({ "value": saved_prefs(&["p-c", "p-a", "p-b"]), "revision": 2 }))) });
    assert_eq!(names(&s), ["p-c", "p-a", "p-b"], "the saved order is back");
    let (_, payload) = last_call(&s, WsRequestType::StoreWrite);
    let imported = sidebar_layout::parse(&payload["value"]["data"]);
    assert!(imported.groups.contains_key("g"), "the saved group is imported");
    assert_eq!(sidebar_layout::project_arrangement(&imported, &names(&s)).ungrouped, ["p-c", "p-a"]);
}

#[test]
fn a_reorder_made_while_the_prefs_were_unreadable_stays_when_they_read() {
    let mut s = prefs_unread_state();
    s.projects_step(ProjectEvent::ReorderProjects(vec!["p-b".into(), "p-a".into(), "p-c".into()]));
    let before = last_call_id(&s);
    s.sidebar_prefs_tick(100.0);
    s.sidebar_prefs_tick(101.0);
    let reads = prefs_reads(&s, before);
    s.apply(Output::Reply { call: reads[0], result: Ok(Some(json!({ "value": saved_prefs(&["p-c", "p-a", "p-b"]), "revision": 2 }))) });
    assert_eq!(names(&s), ["p-b", "p-a", "p-c"]);
}

#[test]
fn prefs_read_by_a_new_links_boot_read_join_the_store_before_the_import() {
    let mut s = prefs_unread_state();
    let before = last_call_id(&s);
    s.apply(Output::Status(client::link::Status::Reconnecting { tries: 1, delay_s: 1.0 }));
    s.apply(Output::Status(client::link::Status::Live));
    let reads = prefs_reads(&s, before);
    assert!(!reads.is_empty());
    // Whichever prefs read answers first (the link's boot read or the read again) carries them.
    s.apply(Output::Reply { call: reads[0], result: Ok(Some(json!({ "value": saved_prefs(&[]), "revision": 2 }))) });
    let (_, payload) = last_call(&s, WsRequestType::StoreWrite);
    let imported = sidebar_layout::parse(&payload["value"]["data"]);
    assert!(imported.groups.contains_key("g"), "the saved group is imported");
}

#[test]
fn an_unreadable_record_that_goes_away_is_confirmed_then_imported() {
    let mut s = loaded();
    let layout = shared(Arrangement { groups: vec![], ungrouped: vec!["p-a".into(), "p-b".into(), "p-c".into()] });
    s.apply(first_frame(Some(&layout)));
    // Another device writes a version this build cannot read, then the record goes.
    s.apply(Output::WatchDelta {
        watch: WsWatchName::Store,
        scope: KEY.into(),
        delta: json!({ "exists": true, "value": { "_version": 1, "data": { "version": 2 } } }),
    });
    assert!(s.session.sidebar.shown().is_none());
    s.apply(Output::WatchDelta { watch: WsWatchName::Store, scope: KEY.into(), delta: json!({ "exists": false }) });
    let (read, _) = last_call(&s, WsRequestType::StoreRead);
    s.apply(read_reply(read, Value::Null));
    let (_, payload) = last_call(&s, WsRequestType::StoreWrite);
    assert_eq!(payload["expected"], Value::Null, "confirmed gone: this device imports");
}

#[test]
fn another_devices_frame_drops_an_arrangement_still_queued() {
    let mut s = loaded();
    let layout = shared(Arrangement { groups: vec![], ungrouped: vec!["p-a".into(), "p-b".into(), "p-c".into()] });
    s.apply(first_frame(Some(&layout)));
    // An arrangement whose write did not land is still queued (its read failed).
    s.session.sidebar.pending.push_back(Op::ArrangeProjects {
        arrangement: Arrangement { groups: vec![], ungrouped: vec!["p-b".into(), "p-a".into(), "p-c".into()] },
    });
    let theirs = shared(Arrangement { groups: vec![], ungrouped: vec!["p-c".into(), "p-b".into(), "p-a".into()] });
    s.apply(Output::WatchDelta { watch: WsWatchName::Store, scope: KEY.into(), delta: json!({ "exists": true, "value": stored(&theirs) }) });
    assert!(s.session.sidebar.pending.iter().all(|op| !matches!(op, Op::ArrangeProjects { .. })));
    assert_eq!(names(&s), ["p-c", "p-b", "p-a"]);
}

#[test]
fn a_new_links_boot_prefs_read_merges_before_the_import_and_a_second_reply_changes_nothing() {
    let mut s = prefs_unread_state();
    let before = last_call_id(&s);
    // A new link: its boot calls go out (the prefs among them), and the read again too.
    s.begin();
    s.apply(Output::Status(client::link::Status::Live));
    s.apply(first_frame(None));
    let reads = prefs_reads(&s, before);
    assert!(reads.len() >= 2, "the boot read and the read again are both out: {reads:?}");
    s.apply(Output::Reply { call: reads[0], result: Ok(Some(json!({ "value": saved_prefs(&["p-c", "p-a", "p-b"]), "revision": 2 }))) });
    let (_, payload) = last_call(&s, WsRequestType::StoreWrite);
    let imported = sidebar_layout::parse(&payload["value"]["data"]);
    assert!(imported.groups.contains_key("g"), "the saved group is imported");
    assert_eq!(names(&s), ["p-c", "p-a", "p-b"]);
    // The user reorders; the second prefs reply must not undo it.
    s.projects_step(ProjectEvent::ReorderProjects(vec!["p-b".into(), "p-a".into(), "p-c".into()]));
    s.apply(Output::Reply { call: reads[1], result: Ok(Some(json!({ "value": saved_prefs(&["p-c", "p-a", "p-b"]), "revision": 2 }))) });
    assert_eq!(names(&s), ["p-b", "p-a", "p-c"]);
}

#[test]
fn a_confirmed_deletion_drops_edits_made_on_the_gone_record() {
    let mut s = loaded();
    let layout = shared(Arrangement { groups: vec![], ungrouped: vec!["p-a".into(), "p-b".into(), "p-c".into()] });
    s.apply(first_frame(Some(&layout)));
    s.session.sidebar.pending.push_back(Op::ArrangeProjects {
        arrangement: Arrangement { groups: vec![], ungrouped: vec!["p-b".into(), "p-a".into(), "p-c".into()] },
    });
    s.apply(Output::WatchDelta { watch: WsWatchName::Store, scope: KEY.into(), delta: json!({ "exists": false }) });
    let (read, _) = last_call(&s, WsRequestType::StoreRead);
    s.apply(read_reply(read, Value::Null));
    assert!(s.session.sidebar.pending.iter().all(|op| !matches!(op, Op::ArrangeProjects { .. })));
}

fn forbidden(call: u64) -> Output {
    Output::Reply {
        call,
        result: Err(WsError { code: "forbidden".into(), message: "connection is view-only".into(), details: None }),
    }
}

#[test]
fn a_view_only_connection_keeps_a_refused_fold_on_this_device() {
    let mut s = loaded();
    let layout = shared(Arrangement { groups: vec![], ungrouped: vec!["p-a".into(), "p-b".into(), "p-c".into()] });
    s.apply(first_frame(Some(&layout)));
    assert!(s.sidebar_apply(Op::FoldProjects { ids: vec!["p-a".into()], collapsed: Some(true) }));
    assert!(s.sidebar_apply(Op::SetShowAll { section: "p-b".into(), show_all: true }));
    let reads_before = reads(&s);
    let (fold, _) = last_call(&s, WsRequestType::StoreWrite);
    s.apply(forbidden(fold));
    // The next fold goes out after the refused one.
    let (show_all, _) = last_call(&s, WsRequestType::StoreWrite);
    assert_ne!(show_all, fold);
    s.apply(forbidden(show_all));
    let shown = s.session.sidebar.shown().expect("a layout");
    assert_eq!(shown.projects["p-a"].collapsed, Some(true), "the fold holds");
    assert_eq!(shown.sections["p-b"].show_all, Some(true), "Show more holds");
    assert_eq!(reads(&s), reads_before, "nothing reverted it");
}

#[test]
fn a_view_only_connection_still_rolls_back_an_edit_of_what_the_rail_holds() {
    let mut s = loaded();
    let layout = shared(Arrangement { groups: vec![], ungrouped: vec!["p-a".into(), "p-b".into(), "p-c".into()] });
    s.apply(first_frame(Some(&layout)));
    s.sidebar_apply(Op::SetPinned { id: "chat".into(), pinned: true, lower: None, upper: None });
    let (write, _) = last_call(&s, WsRequestType::StoreWrite);
    s.apply(forbidden(write));
    assert!(!s.session.sidebar.shown().expect("a layout").chats.contains_key("chat"));
}

#[test]
fn folds_kept_on_this_device_give_way_once_a_write_of_it_lands() {
    let mut s = loaded();
    let layout = shared(Arrangement { groups: vec![], ungrouped: vec!["p-a".into(), "p-b".into(), "p-c".into()] });
    s.apply(first_frame(Some(&layout)));
    s.sidebar_apply(Op::FoldProjects { ids: vec!["p-a".into()], collapsed: Some(true) });
    let (fold, _) = last_call(&s, WsRequestType::StoreWrite);
    s.apply(forbidden(fold));
    s.sidebar_apply(Op::SetShowAll { section: "p-b".into(), show_all: true });
    let (show_all, payload) = last_call(&s, WsRequestType::StoreWrite);
    s.apply(written(show_all, &payload["value"]));
    let shown = s.session.sidebar.shown().expect("a layout");
    assert_eq!(shown.sections["p-b"].show_all, Some(true));
    assert_eq!(shown.projects.get("p-a").and_then(|p| p.collapsed), None, "the shared record rules again");
}

fn abc() -> Layout {
    shared(Arrangement { groups: vec![], ungrouped: vec!["p-a".into(), "p-b".into(), "p-c".into()] })
}

fn writes(s: &State) -> usize {
    layout_calls(s).iter().filter(|(_, k, _)| *k == WsRequestType::StoreWrite).count()
}

#[test]
fn a_reconnect_does_not_write_a_queued_reorder_over_another_devices_order() {
    let mut s = loaded();
    s.apply(first_frame(Some(&abc())));
    s.projects_step(ProjectEvent::ReorderProjects(vec!["p-b".into(), "p-a".into(), "p-c".into()]));
    let (write, _) = last_call(&s, WsRequestType::StoreWrite);
    // The link drops with the reorder pending; another device reorders meanwhile.
    s.begin();
    s.apply(Output::Status(client::link::Status::Live));
    let theirs = shared(Arrangement { groups: vec![], ungrouped: vec!["p-c".into(), "p-a".into(), "p-b".into()] });
    s.apply(first_frame(Some(&theirs)));
    let (latest, _) = last_call(&s, WsRequestType::StoreWrite);
    assert_eq!(latest, write, "the stale reorder is not flushed against the new value");
    assert_eq!(names(&s), ["p-c", "p-a", "p-b"]);
}

#[test]
fn a_reconnect_keeps_a_queued_reorder_when_the_order_did_not_change() {
    let mut s = loaded();
    s.apply(first_frame(Some(&abc())));
    s.projects_step(ProjectEvent::ReorderProjects(vec!["p-b".into(), "p-a".into(), "p-c".into()]));
    let (write, _) = last_call(&s, WsRequestType::StoreWrite);
    s.begin();
    s.apply(Output::Status(client::link::Status::Live));
    s.apply(first_frame(Some(&abc())));
    let (latest, payload) = last_call(&s, WsRequestType::StoreWrite);
    assert_ne!(latest, write, "the reorder goes on the new link");
    let next = sidebar_layout::parse(&payload["value"]["data"]);
    assert_eq!(sidebar_layout::project_arrangement(&next, &names(&s)).ungrouped, ["p-b", "p-a", "p-c"]);
}

#[test]
fn selecting_a_project_after_a_lost_fold_race_writes_no_reorder() {
    let mut s = loaded();
    s.apply(first_frame(Some(&abc())));
    s.sidebar_apply(Op::SetFocusMode { on: false });
    let (write, _) = last_call(&s, WsRequestType::StoreWrite);
    s.apply(cas_failed(write));
    let (reread, _) = last_call(&s, WsRequestType::StoreRead);
    let theirs = shared(Arrangement { groups: vec![], ungrouped: vec!["p-c".into(), "p-a".into(), "p-b".into()] });
    s.apply(read_reply(reread, stored(&theirs)));
    let (fold, payload) = last_call(&s, WsRequestType::StoreWrite);
    assert_ne!(fold, write, "the fold goes again");
    // Even with the store still on the order it had before the read (as it stayed before the
    // read was pushed), a selection is no edit: only what a step changes is.
    s.session.projects.store.projects.sort_by(|a, b| a.id.cmp(&b.id));
    s.projects_step(ProjectEvent::SelectProject("p-b".into()));
    s.apply(written(fold, &payload["value"]));
    assert_eq!(writes(&s), 2, "no reorder is queued by the selection");
    assert_eq!(s.session.sidebar.pending.len(), 0);
}

#[test]
fn a_reorder_that_lost_to_a_chat_edit_is_written_again() {
    let mut s = loaded();
    let layout = abc();
    s.apply(first_frame(Some(&layout)));
    s.projects_step(ProjectEvent::ReorderProjects(vec!["p-b".into(), "p-a".into(), "p-c".into()]));
    let (write, _) = last_call(&s, WsRequestType::StoreWrite);
    s.apply(cas_failed(write));
    assert_eq!(names(&s), ["p-b", "p-a", "p-c"], "the reorder stays shown while the read is out");
    let (reread, _) = last_call(&s, WsRequestType::StoreRead);
    let mut theirs = layout.clone();
    apply(&mut theirs, &Op::SetPinned { id: "chat-1".into(), pinned: true, lower: None, upper: None });
    s.apply(read_reply(reread, stored(&theirs)));
    let (again, payload) = last_call(&s, WsRequestType::StoreWrite);
    assert_ne!(again, write, "the reorder goes again");
    assert_eq!(payload["expected"], stored(&theirs));
    let next = sidebar_layout::parse(&payload["value"]["data"]);
    assert_eq!(sidebar_layout::project_arrangement(&next, &names(&s)).ungrouped, ["p-b", "p-a", "p-c"]);
    assert!(next.chats.get("chat-1").is_some_and(|chat| chat.pin_key.is_some()), "their pin stays");
}

#[test]
fn a_host_switch_forgets_the_last_hosts_sidebar_sync() {
    let mut s = loaded();
    s.apply(first_frame(Some(&abc())));
    s.sidebar_apply(Op::SetFocusMode { on: false });
    assert!(!s.session.sidebar.pending.is_empty());
    s.reset_for_host_switch();
    assert!(s.session.sidebar.pending.is_empty(), "the last host's edit is not replayed on the next");
    assert!(s.session.sidebar.shown().is_none());
    assert!(!s.session.sidebar.settled);
}

#[test]
fn a_watch_frame_resumes_edits_held_back_by_a_failed_read() {
    let mut s = loaded();
    s.apply(first_frame(Some(&abc())));
    s.sidebar_apply(Op::SetFocusMode { on: false });
    s.sidebar_apply(Op::SetFocusMode { on: true });
    let (write, _) = last_call(&s, WsRequestType::StoreWrite);
    // The first edit loses every race, and the read after it fails: the second stays queued.
    s.apply(cas_failed(write));
    for _ in 1..super::WRITE_ATTEMPTS {
        let (reread, _) = last_call(&s, WsRequestType::StoreRead);
        s.apply(read_reply(reread, stored(&abc())));
        let (again, _) = last_call(&s, WsRequestType::StoreWrite);
        s.apply(cas_failed(again));
    }
    let (read, _) = last_call(&s, WsRequestType::StoreRead);
    s.apply(read_failed(read));
    assert_eq!(s.session.sidebar.pending.len(), 1);
    let before = writes(&s);
    // A frame with the same arrangement comes: the held edit goes.
    s.apply(Output::WatchDelta { watch: WsWatchName::Store, scope: KEY.into(), delta: json!({ "exists": true, "value": stored(&abc()) }) });
    assert_eq!(writes(&s), before + 1, "the queued edit is written after the frame");
    let (_, payload) = last_call(&s, WsRequestType::StoreWrite);
    assert_eq!(payload["expected"], stored(&abc()));
}

#[test]
fn a_failed_first_import_is_tried_again_on_a_timer() {
    let mut s = loaded();
    s.apply(first_frame(None));
    let (import, _) = last_call(&s, WsRequestType::StoreWrite);
    s.apply(read_failed(import));
    assert_eq!(s.sidebar_import_tick(100.0), Some(101.0), "the first try again is a second away");
    assert_eq!(writes(&s), 1);
    assert_eq!(s.sidebar_import_tick(101.0), None);
    let (again, payload) = last_call(&s, WsRequestType::StoreWrite);
    assert_ne!(again, import, "the import goes again without an edit or frame");
    assert_eq!(payload["expected"], Value::Null);
    s.apply(read_failed(again));
    assert_eq!(s.sidebar_import_tick(200.0), Some(205.0), "then five seconds");
}

#[test]
fn a_project_listed_while_the_prefs_were_unreadable_lets_the_saved_order_back() {
    let mut s = prefs_unread_state();
    // Another client adds a project before the prefs read again: no reorder of this device's.
    let project = |id: &str| json!({ "id": id, "name": id, "color": "blue", "path": format!("/w/{id}"), "isArchived": false, "isDefault": false });
    s.apply(Output::WatchState {
        watch: WsWatchName::Projects,
        scope: String::new(),
        state: json!({ "projects": [project("p-a"), project("p-b"), project("p-c"), project("p-d")], "defaultProjectId": "p-a" }),
    });
    let before = last_call_id(&s);
    s.sidebar_prefs_tick(100.0);
    s.sidebar_prefs_tick(101.0);
    let reads = prefs_reads(&s, before);
    s.apply(Output::Reply { call: reads[0], result: Ok(Some(json!({ "value": saved_prefs(&["p-c", "p-a", "p-b"]), "revision": 2 }))) });
    assert_eq!(names(&s), ["p-c", "p-a", "p-b", "p-d"]);
}

#[test]
fn edits_made_on_a_record_that_turned_unreadable_are_not_written_over_its_replacement() {
    let mut s = loaded();
    s.apply(first_frame(Some(&abc())));
    s.session.sidebar.pending.push_back(Op::ArrangeProjects {
        arrangement: Arrangement { groups: vec![], ungrouped: vec!["p-b".into(), "p-a".into(), "p-c".into()] },
    });
    let before = writes(&s);
    s.apply(Output::WatchDelta {
        watch: WsWatchName::Store,
        scope: KEY.into(),
        delta: json!({ "exists": true, "value": { "_version": 1, "data": { "version": 2 } } }),
    });
    let theirs = shared(Arrangement { groups: vec![], ungrouped: vec!["p-c".into(), "p-b".into(), "p-a".into()] });
    s.apply(Output::WatchDelta { watch: WsWatchName::Store, scope: KEY.into(), delta: json!({ "exists": true, "value": stored(&theirs) }) });
    assert_eq!(writes(&s), before, "nothing queued on the old record is written");
    assert_eq!(names(&s), ["p-c", "p-b", "p-a"]);
}

#[test]
fn an_arrangement_that_fails_leaves_the_store_before_the_next_read_lands() {
    let mut s = loaded();
    let layout = shared(Arrangement { groups: vec![], ungrouped: vec!["p-a".into(), "p-b".into(), "p-c".into()] });
    s.apply(first_frame(Some(&layout)));
    s.projects_step(ProjectEvent::ReorderProjects(vec!["p-c".into(), "p-a".into(), "p-b".into()]));
    assert_eq!(names(&s), ["p-c", "p-a", "p-b"]);
    let (write, _) = last_call(&s, WsRequestType::StoreWrite);
    s.apply(read_failed(write));
    assert_eq!(names(&s), ["p-a", "p-b", "p-c"], "what the host holds shows again at once");
}
