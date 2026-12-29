#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Why a turn waits, over a reopen and for hosts from before and after.

use rusqlite::{params, Connection};
use serde_json::json;

use super::*;
use crate::crew::rooms::model::{Entry, Target, TurnState};
use crate::crew::rooms::store::DB_FILE_NAME;

fn shop() -> Place {
    Place::Group { id: "shop".into() }
}

/// A store with one queued turn.
fn queued() -> (RoomStore, String, tempfile::TempDir) {
    let dir = tempfile::tempdir().unwrap();
    let store = RoomStore::open(&dir.path().join(DB_FILE_NAME)).unwrap();
    let raka = Target {
        member_id: "raka".into(),
        name: "Raka".into(),
        hire: 1,
    };
    let posted = store.post("launch", "Go", &[], vec![raka], None, 1);
    let id = posted.unwrap()[1].id().to_string();
    (store, id, dir)
}

fn wait_of(turn: &Turn) -> (Option<WaitsFor>, Option<u32>) {
    (turn.waits_for.clone(), turn.working)
}

#[test]
fn why_a_turn_waits_is_on_disk_and_on_the_wire() {
    let (store, id, dir) = queued();
    let path = dir.path().join(DB_FILE_NAME);
    let cases = [
        (
            Wait::for_the_host(6),
            json!({ "waitsFor": "host", "working": 6 }),
        ),
        (Wait::for_the_host(0), json!({ "waitsFor": "host" })),
        (
            Wait::for_place(Some(shop())),
            json!({ "waitsFor": { "place": { "kind": "group", "id": "shop" } } }),
        ),
        (
            Wait::for_place(None),
            json!({ "waitsFor": { "place": null } }),
        ),
        (
            Wait::for_apps(shop()),
            json!({ "waitsFor": { "place": { "kind": "group", "id": "shop" } }, "appsWait": true }),
        ),
        (Waiting::Busy.into(), json!({})),
    ];
    for (wait, wire) in cases {
        let turn = store.set_waiting(&id, wait.clone()).unwrap().unwrap();
        assert_eq!(wait_of(&turn), (wait.waits_for.clone(), wait.working));
        assert_eq!(turn.apps_wait, wait.apps_wait);
        assert!(store.set_waiting(&id, wait).unwrap().is_none(), "the same");

        let sent = json!(Entry::Turn(Box::new(turn.clone())));
        assert_eq!(sent["waiting"], "busy");
        for field in ["waitsFor", "working", "appsWait"] {
            assert_eq!(sent.get(field), wire.get(field), "{field}");
        }
        let again = RoomStore::open(&path).unwrap();
        assert_eq!(again.turn(&id).unwrap().unwrap(), turn);
    }
}

#[test]
fn a_turn_that_does_not_wait_says_nothing_of_it() {
    let (store, id, _dir) = queued();
    let waits = [
        Wait::for_the_host(6),
        Wait::for_place(Some(shop())),
        Wait::for_apps(shop()),
    ];
    for wait in waits {
        store.set_waiting(&id, wait.clone()).unwrap();
        let paused = store.set_waiting(&id, Waiting::Paused).unwrap().unwrap();
        assert_eq!((wait_of(&paused), paused.apps_wait), ((None, None), false));

        store.set_waiting(&id, wait.clone()).unwrap();
        let taken = store.take(&id, 2).unwrap().unwrap();
        assert_eq!(taken.state, TurnState::Running);
        assert_eq!((taken.waiting, wait_of(&taken)), (None, (None, None)));
        assert!(!taken.apps_wait);
        let back = store.requeue(&id, wait.clone(), 3).unwrap().unwrap();
        assert_eq!(back.apps_wait, wait.apps_wait);
        assert_eq!(wait_of(&back), (wait.waits_for, wait.working));
    }
}

/// An older host reads `waits_for` as one word it knows. A newer one may name a
/// place this host does not know.
#[test]
fn hosts_of_other_versions_read_the_same_row() {
    let (store, id, dir) = queued();
    store
        .set_waiting(&id, Wait::for_place(Some(shop())))
        .unwrap();
    let db = Connection::open(dir.path().join(DB_FILE_NAME)).unwrap();
    let column = "SELECT waits_for FROM entry WHERE id = ?1";
    let word: Option<String> = db.query_row(column, params![id], |row| row.get(0)).unwrap();
    assert_eq!(word, None);
    // And the place without what stands beside it.
    store.set_waiting(&id, Wait::for_apps(shop())).unwrap();
    let column = "SELECT waits_in_json FROM entry WHERE id = ?1";
    let place: String = db.query_row(column, params![id], |row| row.get(0)).unwrap();
    assert_eq!(serde_json::from_str::<Place>(&place).unwrap(), shop());

    db.execute(
        "UPDATE entry SET waits_in_json = '{\"kind\":\"moon\"}' WHERE id = ?1",
        params![id],
    )
    .unwrap();
    let turn = store.turn(&id).unwrap().unwrap();
    assert_eq!(wait_of(&turn), (Some(WaitsFor::Place(None)), None));
}
