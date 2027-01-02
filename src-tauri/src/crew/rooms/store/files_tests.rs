#![allow(clippy::unwrap_used, clippy::expect_used)]
//! A file belongs to one message and is dead once that is gone, however the
//! message went.

use super::*;
use crate::crew::rooms::model::{Entry, Target, Via};
use crate::crew::rooms::store::{Sent, TakeBack, DB_FILE_NAME};

const GROUP: &str = "launch";

fn store() -> (RoomStore, tempfile::TempDir) {
    let dir = tempfile::tempdir().unwrap();
    let store = RoomStore::open(&dir.path().join(DB_FILE_NAME)).unwrap();
    (store, dir)
}

fn waiting(store: &RoomStore, group: &str, name: &str, at: i64) -> RoomFile {
    let file = RoomFile {
        id: uuid::Uuid::new_v4().to_string(),
        name: name.to_string(),
        mime_type: "image/png".to_string(),
        size: 3,
    };
    let group = group.to_string();
    let waits = GroupFile { group, file };
    store.add_file(&waits, at).unwrap();
    waits.file
}

fn send(store: &RoomStore, files: &[RoomFile], command: Option<&str>) -> Result<Vec<Entry>> {
    let sent = Sent {
        group: GROUP,
        text: "1 picture",
        mentions: &[],
        files,
        only_files: true,
        command,
        via: None,
        routine: None,
        new_topic: false,
        of_ai: false,
        is_for_all: false,
    };
    store.post_message(sent, Vec::<Target>::new(), 10)
}

fn message_of(entries: &[Entry]) -> &crate::crew::rooms::model::Message {
    match &entries[0] {
        Entry::Message(message) => message,
        Entry::Turn(_) => panic!("a message comes first"),
    }
}

fn dead(store: &RoomStore) -> Vec<String> {
    let dead = store.dead_files(5, 10).unwrap();
    dead.into_iter().map(|dead| dead.file.name).collect()
}

#[test]
fn a_message_has_its_files_in_order_and_reads_the_same_after_a_reopen() {
    let (store, dir) = store();
    let files = ["b.png", "a.png"].map(|name| waiting(&store, GROUP, name, 1));
    let sent = send(&store, &files, None).unwrap();
    assert_eq!(message_of(&sent).files, files);
    assert!(message_of(&sent).only_files);
    drop(store);

    let store = RoomStore::open(&dir.path().join(DB_FILE_NAME)).unwrap();
    let page = store.page(GROUP, None, 10).unwrap();
    assert_eq!(page.entries, sent);
    let found = store.sent_file(GROUP, &files[0].id).unwrap();
    assert_eq!(found.as_ref(), Some(&files[0]));
    assert_eq!(store.sent_file("other", &files[0].id).unwrap(), None);
    assert!(dead(&store).is_empty());
}

#[test]
fn the_texts_that_somebody_typed_come_out_the_newest_first() {
    let (store, _dir) = store();
    let file = waiting(&store, GROUP, "bill.png", 1);
    send(&store, &[file], None).unwrap();
    for (at, text) in (20..).zip(["one", "two", "three"]) {
        let sent = Sent {
            group: GROUP,
            text,
            mentions: &[],
            files: &[],
            only_files: false,
            command: None,
            via: None,
            routine: None,
            new_topic: false,
            of_ai: false,
            is_for_all: false,
        };
        store.post_message(sent, Vec::<Target>::new(), at).unwrap();
    }
    let from_phone = Sent {
        group: GROUP,
        text: "four",
        mentions: &[],
        files: &[],
        only_files: false,
        command: None,
        via: Some(Via {
            messenger: "telegram",
            written_at: 23,
        }),
        routine: None,
        new_topic: false,
        of_ai: false,
        is_for_all: false,
    };
    let nobody = Vec::<Target>::new();
    store.post_message(from_phone, nobody, 23).unwrap();
    let typed = |text: &str, at| (GROUP.to_string(), text.to_string(), at);
    assert_eq!(
        store.typed_texts(2, false).unwrap(),
        [typed("three", 22), typed("two", 21)]
    );
    assert_eq!(store.typed_texts(10, false).unwrap().len(), 3);
    let all = store.typed_texts(2, true).unwrap();
    assert_eq!(all, [typed("four", 23), typed("three", 22)]);
}

#[test]
fn a_file_goes_with_one_message_of_its_own_group() {
    let (store, _dir) = store();
    let mine = waiting(&store, GROUP, "mine.png", 1);
    let others = waiting(&store, "other", "others.png", 1);
    assert!(send(&store, &[others], None).is_err());
    assert!(store.page(GROUP, None, 10).unwrap().entries.is_empty());

    assert_eq!(store.sent_file(GROUP, &mine.id).unwrap(), None, "not sent");
    send(&store, std::slice::from_ref(&mine), Some("send-1")).unwrap();
    assert!(send(&store, std::slice::from_ref(&mine), None).is_err());
    // The same command answers what it stored.
    let again = send(&store, std::slice::from_ref(&mine), Some("send-1")).unwrap();
    assert_eq!(message_of(&again).files, [mine]);
    assert_eq!(store.page(GROUP, None, 10).unwrap().entries.len(), 1);
}

#[test]
fn an_id_is_taken_once() {
    let (store, _dir) = store();
    let file = waiting(&store, GROUP, "a.png", 1);
    let group = "other".to_string();
    let other = GroupFile {
        group,
        file: file.clone(),
    };
    assert!(store.add_file(&other, 2).is_err());
    let kept = store.file(&file.id).unwrap().unwrap();
    assert_eq!((&*kept.group, &kept.file), (GROUP, &file));
}

#[test]
fn a_file_is_dead_once_its_message_is_gone() {
    let (store, _dir) = store();
    let taken = waiting(&store, GROUP, "taken.png", 1);
    let kept = waiting(&store, GROUP, "kept.png", 1);
    let id = message_of(&send(&store, std::slice::from_ref(&taken), None).unwrap())
        .id
        .clone();
    send(&store, std::slice::from_ref(&kept), None).unwrap();
    assert!(dead(&store).is_empty());

    let gone = store.take_back(GROUP, &id, 11).unwrap();
    assert_eq!(gone, TakeBack::Gone(Vec::new()));
    assert_eq!(dead(&store), ["taken.png"]);
    assert!(store.files_of(&id).unwrap().is_empty());
    assert_eq!(store.sent_file(GROUP, &taken.id).unwrap(), None);
    assert!(store.forget_dead(&taken.id, 5).unwrap());

    waiting(&store, GROUP, "never sent.png", 9);
    assert!(dead(&store).is_empty(), "it may still be sent");
    store.delete_group(GROUP).unwrap();
    let mut names = dead(&store);
    names.sort();
    assert_eq!(names, ["kept.png", "never sent.png"]);
}

#[test]
fn a_file_that_was_never_sent_is_dead_after_a_while() {
    let (store, _dir) = store();
    waiting(&store, GROUP, "old.png", 4);
    waiting(&store, GROUP, "new.png", 5);
    assert_eq!(dead(&store), ["old.png"]);
}

#[test]
fn a_file_that_came_again_waits_again_and_is_not_forgotten() {
    let (store, _dir) = store();
    let old = waiting(&store, GROUP, "old.png", 4);
    assert_eq!(dead(&store), ["old.png"]);
    store.waits_again(&old.id, 5).unwrap();
    assert!(dead(&store).is_empty());
    assert!(
        !store.forget_dead(&old.id, 5).unwrap(),
        "read as dead before"
    );
    assert!(store.file(&old.id).unwrap().is_some());

    // One that was sent is as old as it was.
    send(&store, std::slice::from_ref(&old), None).unwrap();
    store.waits_again(&old.id, 9).unwrap();
    store.delete_group(GROUP).unwrap();
    assert!(store.forget_dead(&old.id, 5).unwrap());
}

#[test]
fn a_copy_is_noted_once_for_each_member() {
    let (store, _dir) = store();
    let file = waiting(&store, GROUP, "a.png", 1);
    for (member, chat) in [("ana", "one"), ("ana", "two"), ("ben", "three")] {
        store.note_copy(&file.id, member, chat).unwrap();
    }
    let mut copies = store.copies_of(&file.id).unwrap();
    copies.sort_by(|a, b| a.member.cmp(&b.member));
    let told: Vec<_> = copies.iter().map(|c| (&*c.member, &*c.chat)).collect();
    assert_eq!(told, [("ana", "two"), ("ben", "three")]);
    store.copy_gone(&file.id, "ana").unwrap();
    assert_eq!(store.copy_holders().unwrap(), ["ben"]);
}
