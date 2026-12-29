#![allow(clippy::unwrap_used, clippy::expect_used)]
//! A turn keeps what gave its answer.

use rusqlite::Connection;

use super::*;
use crate::crew::rooms::model::{End, Entry, Target, Turn, TurnState};
use crate::crew::rooms::store::{Late, DB_FILE_NAME, MIGRATIONS};

const GROUP: &str = "launch";
const CHAT: &str = "ana-launch";

fn open(dir: &tempfile::TempDir) -> RoomStore {
    RoomStore::open(&dir.path().join(DB_FILE_NAME)).unwrap()
}

fn ana() -> Target {
    Target {
        member_id: "ana".to_string(),
        name: "Ana".to_string(),
        hire: 1,
    }
}

fn on(model: Option<&str>) -> RanOn {
    RanOn {
        agent_id: "acp-registry:one".to_string(),
        model: model.map(str::to_string),
    }
}

/// A person writes, Ana takes it, and her chat runs on `ran_on`.
fn asked(store: &RoomStore, ran_on: Option<&RanOn>) -> Turn {
    let entries = store.post(GROUP, "Go", &[], vec![ana()], None, 1).unwrap();
    let id = entries[1].id().to_string();
    let begun = store.claim(&id, 2).unwrap().unwrap();
    assert_eq!(begun.ran_on, None, "nobody knows it before the chat has it");
    if let Some(ran_on) = ran_on {
        store.set_ran_on(&id, ran_on).unwrap();
    }
    store.accepted(&id, CHAT).unwrap().unwrap()
}

#[test]
fn an_answer_says_what_gave_it_also_after_the_next_one_came_from_another() {
    let dir = tempfile::tempdir().unwrap();
    let store = open(&dir);
    let first = asked(&store, Some(&on(Some("small"))));
    assert_eq!(first.ran_on, Some(on(Some("small"))));
    let end = End::Done(Some("Yes.".to_string()));
    let first = store.finish(&first.id, TurnState::Running, end, 3);
    let first = first.unwrap().unwrap();
    let second = asked(&store, Some(&on(None)));
    drop(store);

    let page = open(&dir).page(GROUP, None, 10).unwrap();
    let turns = page.entries.into_iter().filter_map(|entry| match entry {
        Entry::Turn(turn) => Some((turn.id, turn.ran_on)),
        Entry::Message(_) => None,
    });
    let small = (first.id, Some(on(Some("small"))));
    assert_eq!(
        turns.collect::<Vec<_>>(),
        [small, (second.id, Some(on(None)))]
    );
}

#[test]
fn late_work_ran_on_what_its_chat_did_and_in_another_chat_nobody_knows() {
    let dir = tempfile::tempdir().unwrap();
    let store = open(&dir);
    let turn = asked(&store, Some(&on(Some("small"))));
    let end = End::Done(Some("Yes.".to_string()));
    let done = store.finish(&turn.id, TurnState::Running, end, 3);
    let done = done.unwrap().unwrap();
    let late = |chat: &str, chat_turn: &str| {
        let late = Late {
            group: GROUP,
            member: ana(),
            follows: Some(&done),
            chat,
            chat_turn,
        };
        store.open_late(late, 4).unwrap().ran_on
    };
    assert_eq!(late(CHAT, "wake-1"), Some(on(Some("small"))));
    assert_eq!(late("ana-launch-2", "wake-2"), None);
}

#[test]
fn a_turn_of_an_older_host_does_not_say_it() {
    let dir = tempfile::tempdir().unwrap();
    let before = MIGRATIONS
        .iter()
        .position(|sql| sql.contains("ran_on_json"))
        .unwrap();
    let db = Connection::open(dir.path().join(DB_FILE_NAME)).unwrap();
    for sql in &MIGRATIONS[..before] {
        db.execute_batch(sql).unwrap();
    }
    db.pragma_update(None, "user_version", before).unwrap();
    db.execute_batch(
        "INSERT INTO entry (id, rev, kind, request_id, member_id, member_name, hire, cause, state,
             created_at)
         VALUES ('old', 1, 'turn', 'gone', 'ana', 'Ana', 1, 'message', 'done', 1);",
    )
    .unwrap();
    drop(db);
    let old = open(&dir).turn("old").unwrap().unwrap();
    assert_eq!(old.ran_on, None);
    let told = serde_json::to_value(&old).unwrap();
    assert!(told.get("ranOn").is_none(), "it is left out");
}
