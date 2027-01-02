#![allow(clippy::unwrap_used, clippy::expect_used)]
//! What is kept of words from the phone, over a restart and until somebody
//! looks.

use super::*;
use crate::crew::rooms::model::{Cause, End, NewTurn, Target, Via};
use crate::crew::rooms::store::hand_offs::Ask;
use crate::crew::rooms::store::{RoomStore, Sent, DB_FILE_NAME, MIGRATIONS};

fn open(dir: &tempfile::TempDir) -> RoomStore {
    RoomStore::open(&dir.path().join(DB_FILE_NAME)).unwrap()
}

fn member(id: &str) -> Talk {
    Talk::Member(id.to_string())
}

fn group(id: &str) -> Talk {
    Talk::Group(id.to_string())
}

fn target(id: &str) -> Target {
    Target {
        member_id: id.to_string(),
        name: id.to_string(),
        hire: 1,
    }
}

/// The user writes `message` to `id` in its own chat, and it begins.
fn writes_to(store: &RoomStore, id: &str, message: &str) -> i64 {
    let words = Written {
        talk: member(id),
        chat: Some(format!("{id}-chat")),
        message: message.to_string(),
    };
    store.note_unseen(id, None, Some(&words)).unwrap().unwrap()
}

fn listed(store: &RoomStore) -> Vec<UnseenTalk> {
    store.unseen(|_, _| true).unwrap()
}

/// The talks with unseen words that `id` knows of in `turn`.
fn knows(store: &RoomStore, id: &str, turn: Option<&Turn>) -> Vec<Talk> {
    let told = store.unseen_by(id, turn).unwrap().into_iter();
    told.map(|(talk, _)| talk).collect()
}

/// `turn` begins, and its member is told what that brings.
fn runs(store: &RoomStore, turn: &Turn) -> Turn {
    let turn = store.claim(&turn.id, 1).unwrap().unwrap();
    store
        .note_unseen(&turn.member_id, Some(&turn), None)
        .unwrap();
    turn
}

fn done(store: &RoomStore, turn: &Turn) {
    let state = store.turn(&turn.id).unwrap().unwrap().state;
    let said = End::Done(Some("Done.".to_string()));
    store.finish(&turn.id, state, said, 9).unwrap().unwrap();
}

/// `id` works in `group`, or for itself.
fn works(store: &RoomStore, id: &str, group: Option<&str>) -> Turn {
    let turn = NewTurn {
        group_id: group.map(str::to_string),
        ..NewTurn::on_message("", "typed", target(id))
    };
    runs(store, &store.queue(&turn, 1).unwrap())
}

/// `asker` hands work to `to`, which has not begun.
fn asks(store: &RoomStore, asker: &Turn, to: &str) -> Turn {
    let ask = Ask {
        target: target(to),
        title: "Check",
        message: "Please check",
        chat_turn: "crew-1",
        barred: None,
    };
    let handed = store.hand_off(asker, ask, 3, 2).unwrap();
    assert_eq!(handed.refused, None);
    handed.turn.unwrap()
}

/// The turn in which `asker` is told what it asked for.
fn is_told(store: &RoomStore, asker: &Turn) -> Turn {
    let replies = store.queue_replies(asker, target(&asker.member_id), 5);
    let turn = runs(store, &replies.unwrap().unwrap());
    assert_eq!(turn.cause, Cause::Replies);
    turn
}

fn sees(store: &RoomStore, talk: Talk, rev: i64) -> Seen {
    store.talk_seen(&UnseenTalk::up_to(talk, rev)).unwrap()
}

#[test]
fn unseen_words_are_there_after_a_restart_and_gone_after_a_look() {
    let dir = tempfile::tempdir().unwrap();
    let store = open(&dir);
    let first = writes_to(&store, "ana", "turn:1");
    let second = writes_to(&store, "ana", "turn:2");
    drop(store);
    let store = open(&dir);
    let all = listed(&store);
    assert_eq!(all.len(), 1);
    assert_eq!((&all[0].talk, all[0].rev), (&member("ana"), second));
    assert_eq!(all[0].messages, ["turn:1", "turn:2"], "the oldest first");
    assert_eq!(knows(&store, "ana", None), [member("ana")]);
    assert!(knows(&store, "ben", None).is_empty());

    assert_eq!(sees(&store, member("ana"), first - 1), Seen::Nothing);
    assert_eq!(sees(&store, member("ana"), first), Seen::Part);
    assert_eq!(listed(&store)[0].messages, ["turn:2"]);
    assert_eq!(knows(&store, "ana", None), [member("ana")]);
    assert_eq!(sees(&store, member("ana"), second), Seen::All);
    assert!(listed(&store).is_empty());
    assert!(knows(&store, "ana", None).is_empty());
    assert_eq!(sees(&store, member("ana"), second), Seen::Nothing, "again");
}

/// Of more messages than one look can name, those that were not named stay.
#[test]
fn a_look_names_a_part_and_the_next_one_the_rest() {
    let dir = tempfile::tempdir().unwrap();
    let store = open(&dir);
    let all: Vec<String> = (0..=MOST_NAMED).map(|at| format!("turn:{at}")).collect();
    for message in &all {
        writes_to(&store, "ana", message);
    }
    let first = listed(&store).remove(0);
    assert_eq!(first.messages, all[..MOST_NAMED]);
    assert_eq!(store.talk_seen(&first).unwrap(), Seen::Part);
    let rest = listed(&store).remove(0);
    assert_eq!(rest.messages, all[MOST_NAMED..]);
    assert_eq!(store.talk_seen(&rest).unwrap(), Seen::All);
}

#[test]
fn a_message_in_a_chat_that_is_gone_is_seen_with_those_after_it() {
    let dir = tempfile::tempdir().unwrap();
    let store = open(&dir);
    writes_to(&store, "ana", "turn:1");
    let nowhere = store.unseen(|_, _| false).unwrap().remove(0);
    assert!(nowhere.messages.is_empty(), "nobody can look at it");
    assert_eq!(store.talk_seen(&nowhere).unwrap(), Seen::All);
}

#[test]
fn whoever_gets_work_from_one_that_knows_them_knows_them_too() {
    let dir = tempfile::tempdir().unwrap();
    let store = open(&dir);
    writes_to(&store, "ana", "turn:1");
    let own = works(&store, "ana", None);
    let to_ben = asks(&store, &own, "ben");
    let ben = store.claim(&to_ben.id, 1).unwrap().unwrap();
    let to_cleo = asks(&store, &ben, "cleo");
    assert_eq!(
        knows(&store, "cleo", Some(&to_cleo)),
        [member("ana")],
        "over two hands"
    );
    runs(&store, &to_cleo);
    assert_eq!(knows(&store, "cleo", None), [member("ana")]);
    assert!(knows(&store, "ben", None).is_empty());
}

#[test]
fn an_answer_brings_what_its_teammate_knows_also_from_one_hand_further() {
    let dir = tempfile::tempdir().unwrap();
    let store = open(&dir);
    let rev = writes_to(&store, "cleo", "turn:1");
    let ana = works(&store, "ana", None);
    let ben = runs(&store, &asks(&store, &ana, "ben"));
    let cleo = runs(&store, &asks(&store, &ben, "cleo"));
    for turn in [&cleo, &ben, &ana] {
        done(&store, turn);
    }
    for id in ["ana", "ben"] {
        assert!(knows(&store, id, None).is_empty(), "{id} was told nothing");
    }
    let ben = is_told(&store, &ben);
    assert_eq!(knows(&store, "ben", None), [member("cleo")]);
    assert!(knows(&store, "ana", None).is_empty());
    done(&store, &ben);
    is_told(&store, &ana);
    assert_eq!(knows(&store, "ana", None), [member("cleo")]);

    // One look where they stand frees everybody they came to.
    assert_eq!(sees(&store, member("cleo"), rev), Seen::All);
    for id in ["ana", "ben", "cleo"] {
        assert!(knows(&store, id, None).is_empty(), "{id}");
    }
}

#[test]
fn whoever_reads_a_group_knows_what_those_know_who_posted_there() {
    let dir = tempfile::tempdir().unwrap();
    let store = open(&dir);
    let before = works(&store, "ana", Some("shop"));
    done(&store, &before);
    writes_to(&store, "ana", "turn:1");
    let ben = works(&store, "ben", Some("shop"));
    assert!(
        knows(&store, "ben", None).is_empty(),
        "what she posted is older"
    );

    // She posts while Ben works, which he is not told in this turn.
    let ana = works(&store, "ana", Some("shop"));
    done(&store, &ana);
    done(&store, &ben);
    assert!(knows(&store, "ben", None).is_empty());
    works(&store, "ben", Some("shop"));
    assert_eq!(knows(&store, "ben", None), [member("ana")]);
    works(&store, "cleo", Some("office"));
    assert!(knows(&store, "cleo", None).is_empty(), "another group");
}

#[test]
fn work_was_told_the_words_until_then_and_not_the_next_ones() {
    let dir = tempfile::tempdir().unwrap();
    let store = open(&dir);
    let first = writes_to(&store, "ana", "turn:1");
    let told = store.unseen_by("ana", None).unwrap();
    assert_eq!(told, [(member("ana"), first)]);
    writes_to(&store, "ana", "turn:2");
    assert_eq!(store.still_unseen(&told).unwrap(), told);
    sees(&store, member("ana"), first);
    assert!(store.still_unseen(&told).unwrap().is_empty());
}

#[test]
fn the_words_go_with_the_one_they_were_written_to_and_with_the_group() {
    let dir = tempfile::tempdir().unwrap();
    let store = open(&dir);
    writes_to(&store, "ana", "turn:1");
    store.wrote_for_test(&group("shop"), "m-1");
    works(&store, "ben", Some("shop"));
    writes_to(&store, "ben", "turn:2");
    assert_eq!(knows(&store, "ben", None).len(), 2);

    store.delete_group("shop").unwrap();
    assert_eq!(knows(&store, "ben", None), [member("ben")]);
    assert!(store.forget_unseen_of(|id| id == "ben").unwrap());
    assert!(!store.forget_unseen_of(|id| id == "ben").unwrap());
    let left = listed(&store).into_iter().map(|it| it.talk);
    assert_eq!(left.collect::<Vec<_>>(), [member("ben")]);
}

#[test]
fn a_message_that_was_taken_back_waits_for_no_look() {
    let dir = tempfile::tempdir().unwrap();
    let store = open(&dir);
    let sent = Sent {
        group: "shop",
        text: "Go",
        mentions: &[],
        files: &[],
        only_files: false,
        command: None,
        via: Some(Via {
            messenger: "telegram",
            written_at: 1,
        }),
        routine: None,
        new_topic: false,
        of_ai: false,
        is_for_all: false,
    };
    let posted = store.post_message(sent, vec![target("ana")], 1).unwrap();
    assert_eq!(listed(&store)[0].messages, [posted[0].id()]);
    store.take_back("shop", posted[0].id(), 2).unwrap();
    assert!(listed(&store).is_empty());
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
    assert!(listed(&open(&dir)).is_empty());
}
