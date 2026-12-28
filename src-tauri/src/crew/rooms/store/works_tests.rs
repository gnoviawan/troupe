#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Jobs on disk, and stores of other versions.

use troupe_protocol::ws::{CrewWorkAnswer, CrewWorkPhase};

use super::*;
use crate::crew::rooms::store::{DB_FILE_NAME, MIGRATIONS};
use crate::crew::rooms::works::tests::{by_words, in_round, new_work, told};
use crate::crew::rooms::works::{LastLook, TurnBy};

fn open(dir: &tempfile::TempDir) -> RoomStore {
    RoomStore::open(&dir.path().join(DB_FILE_NAME)).unwrap()
}

fn add(store: &RoomStore, work: Work) -> Result<Work> {
    let chat = work.chat_id.clone();
    let added = store.change_works(Works::Chat(&chat), 1, |works| {
        works.push(work);
        Ok::<_, rusqlite::Error>(Some(works.len() - 1))
    })?;
    Ok(added.0.unwrap())
}

fn offer(chat: &str) -> Work {
    new_work(told(chat, "answer", TurnBy::Host))
}

#[test]
fn a_store_from_before_the_jobs_opens() {
    let dir = tempfile::tempdir().unwrap();
    let before = MIGRATIONS
        .iter()
        .position(|sql| sql.contains("CREATE TABLE work "))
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

    let store = open(&dir);
    assert_eq!(store.turn("old").unwrap().unwrap().work_id, None);
    let added = add(&store, offer("chat")).unwrap();
    drop(store);
    assert_eq!(open(&dir).works().unwrap(), [added]);
}

#[test]
fn a_job_with_words_of_a_newer_host_stands_still_and_can_go_on() {
    let dir = tempfile::tempdir().unwrap();
    let store = open(&dir);
    let work = add(&store, offer("chat")).unwrap();
    let newer = "UPDATE work SET state = 'resting', work_json = json_set(work_json,
        '$.state', 'resting', '$.why', 'full_moon', '$.wish', 'sing', '$.mood', 'good')";
    store.db.lock().execute(newer, []).unwrap();

    let read = store.work(&work.id).unwrap().unwrap();
    assert_eq!(read.state, CrewWorkState::Halted);
    assert_eq!(read.card().progress(), (1, 3));
    let answers = [CrewWorkAnswer::GoOn, CrewWorkAnswer::Stop];
    assert_eq!(read.answers(), answers);
}

#[test]
fn a_job_that_cannot_be_read_takes_nothing_with_it() {
    let dir = tempfile::tempdir().unwrap();
    let store = open(&dir);
    for chat in ["broken", "newer"] {
        add(&store, new_work(told(chat, "answer", by_words()))).unwrap();
    }
    store
        .db
        .lock()
        .execute_batch(
            "UPDATE work SET work_json = json_remove(work_json, '$.goal') WHERE chat_id = 'broken';
             UPDATE work SET work_json = json_set(work_json, '$.lastLook', 'twice')
                 WHERE chat_id = 'newer';",
        )
        .unwrap();
    drop(store);

    let works = open(&dir).works().unwrap();
    assert_eq!(works.len(), 1);
    assert_eq!(works[0].last_look, LastLook::No);
}

#[test]
fn the_time_a_host_was_off_is_not_time_at_work() {
    let dir = tempfile::tempdir().unwrap();
    let store = open(&dir);
    let work = in_round();
    assert_eq!(work.phase, Some(CrewWorkPhase::Round));
    let work = add(&store, work).unwrap();
    drop(store);

    let after = open(&dir).work(&work.id).unwrap().unwrap();
    assert_eq!((after.phase, after.working_since), (None, None));
    assert_eq!(after.open_round, work.open_round, "to tell how it ended");
    assert!(after.rev > work.rev);
}

#[test]
fn a_chat_has_one_running_job_and_old_ones_go() {
    let dir = tempfile::tempdir().unwrap();
    let store = open(&dir);
    add(&store, new_work(told("chat", "answer", by_words()))).unwrap();
    let second = new_work(told("chat", "later", by_words()));
    add(&store, second).unwrap_err();
    assert_eq!(store.works().unwrap().len(), 1, "nothing of it was saved");

    for _ in 0..=KEPT {
        let mut over = offer("other");
        over.state = CrewWorkState::Ended;
        add(&store, over).unwrap();
    }
    let shown = store.works().unwrap();
    assert_eq!(shown.len(), 1 + usize::try_from(SHOWN).unwrap());
    let kept = read_all(&store.db.lock(), "state = ?1", &"ended").unwrap();
    assert_eq!(kept.len(), usize::try_from(KEPT).unwrap());
    assert_eq!(shown.last(), kept.last(), "the newest");
}
