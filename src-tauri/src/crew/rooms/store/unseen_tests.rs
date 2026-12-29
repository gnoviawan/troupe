#![allow(clippy::unwrap_used, clippy::expect_used)]
//! What is kept of words from the phone, over a restart and until somebody
//! looks.

use super::*;
use crate::crew::rooms::model::{NewTurn, Target};
use crate::crew::rooms::store::{RoomStore, DB_FILE_NAME, MIGRATIONS};

fn open(dir: &tempfile::TempDir) -> RoomStore {
    RoomStore::open(&dir.path().join(DB_FILE_NAME)).unwrap()
}

fn member(id: &str) -> Talk {
    Talk::Member(id.to_string())
}

fn target(id: &str) -> Target {
    Target {
        member_id: id.to_string(),
        name: id.to_string(),
        hire: 1,
    }
}

/// The user writes to `id` in its own chat, and it begins.
fn writes_to(store: &RoomStore, id: &str) -> UnseenTalk {
    let noted = store.note_unseen(id, None, Some(&member(id))).unwrap();
    assert!(store.unseen_stands(id, &noted).unwrap());
    store.unseen().unwrap().pop().unwrap()
}

#[test]
fn unseen_words_are_there_after_a_restart_and_gone_after_a_look() {
    let dir = tempfile::tempdir().unwrap();
    let store = open(&dir);
    let unseen = writes_to(&store, "ana");
    drop(store);
    let store = open(&dir);
    assert_eq!(store.unseen().unwrap(), std::slice::from_ref(&unseen));
    assert_eq!(store.unseen_by("ana", None).unwrap(), [member("ana")]);
    assert!(store.unseen_by("ben", None).unwrap().is_empty());
    assert!(store.talk_seen(&unseen).unwrap());
    assert!(store.unseen().unwrap().is_empty());
    assert!(store.unseen_by("ana", None).unwrap().is_empty());
}

#[test]
fn whoever_gets_work_from_one_that_knows_them_knows_them_too() {
    let dir = tempfile::tempdir().unwrap();
    let store = open(&dir);
    writes_to(&store, "ana");
    let own = NewTurn {
        group_id: None,
        ..NewTurn::on_message("", "typed", target("ana"))
    };
    let own = store.queue(&own, 1).unwrap();
    let to_ben = store
        .queue(&NewTurn::after(&own, target("ben"), 1, 9), 2)
        .unwrap();
    let to_cleo = store
        .queue(&NewTurn::after(&to_ben, target("cleo"), 2, 9), 3)
        .unwrap();
    assert_eq!(
        store.unseen_by("cleo", Some(&to_cleo)).unwrap(),
        [member("ana")],
        "over two hands"
    );
    store.note_unseen("cleo", Some(&to_cleo), None).unwrap();
    assert_eq!(store.unseen_by("cleo", None).unwrap(), [member("ana")]);
    assert!(store.unseen_by("ben", None).unwrap().is_empty());
}

#[test]
fn the_words_go_with_the_one_they_were_written_to_and_with_the_group() {
    let dir = tempfile::tempdir().unwrap();
    let store = open(&dir);
    writes_to(&store, "ana");
    let shop = Talk::Group("shop".to_string());
    store.wrote_for_test(&shop);
    let in_shop = NewTurn::on_message("shop", "written", target("ben"));
    let in_shop = store.queue(&in_shop, 1).unwrap();
    store.note_unseen("ben", Some(&in_shop), None).unwrap();
    store
        .note_unseen("ben", None, Some(&member("ben")))
        .unwrap();
    assert_eq!(store.unseen_by("ben", None).unwrap().len(), 2);

    store.delete_group("shop").unwrap();
    assert_eq!(store.unseen_by("ben", None).unwrap(), [member("ben")]);
    assert!(store.forget_unseen_of(|id| id == "ben").unwrap());
    assert!(!store.forget_unseen_of(|id| id == "ben").unwrap());
    let left = store.unseen().unwrap().into_iter().map(|it| it.talk);
    assert_eq!(left.collect::<Vec<_>>(), [member("ben")]);
}

#[test]
fn a_file_from_before_has_nothing_unseen() {
    let dir = tempfile::tempdir().unwrap();
    let db = Connection::open(dir.path().join(DB_FILE_NAME)).unwrap();
    let before = MIGRATIONS
        .iter()
        .position(|sql| sql.contains("TABLE unseen_talk"))
        .unwrap();
    for sql in &MIGRATIONS[..before] {
        db.execute_batch(sql).unwrap();
    }
    db.pragma_update(None, "user_version", before).unwrap();
    drop(db);
    assert!(open(&dir).unseen().unwrap().is_empty());
}
