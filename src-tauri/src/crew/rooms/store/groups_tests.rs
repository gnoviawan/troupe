#![allow(clippy::unwrap_used, clippy::expect_used)]
//! What comes with a page of a group, and the time of what is said in it.

use crate::crew::rooms::model::{End, Entry, Message, Target, Turn, TurnState, MAX_PAGE};
use crate::crew::rooms::store::{RoomStore, Sent, DB_FILE_NAME};

const GROUP: &str = "launch";
const MINUTE: i64 = 60_000;

fn store() -> (RoomStore, tempfile::TempDir) {
    let dir = tempfile::tempdir().unwrap();
    let store = RoomStore::open(&dir.path().join(DB_FILE_NAME)).unwrap();
    (store, dir)
}

/// A person writes at `at`, and each of `members` hears it.
fn says(store: &RoomStore, members: &[&str], at: i64) -> (Message, Vec<Turn>) {
    let sent = Sent {
        group: GROUP,
        text: "How much is left?",
        mentions: &[],
        files: &[],
        only_files: false,
        command: None,
        via: None,
        routine: None,
        new_topic: false,
        of_ai: false,
        is_for_all: true,
    };
    let targets = members.iter().map(|id| Target {
        member_id: (*id).to_string(),
        name: id.to_uppercase(),
        hire: 1,
    });
    let entries = store.post_message(sent, targets.collect(), at).unwrap();
    let (mut messages, mut turns) = (Vec::new(), Vec::new());
    for entry in entries {
        match entry {
            Entry::Message(message) => messages.push(*message),
            Entry::Turn(turn) => turns.push(*turn),
        }
    }
    (messages.remove(0), turns)
}

fn runs(store: &RoomStore, turn: &Turn) {
    store.claim(&turn.id, 2).unwrap().unwrap();
    store.accepted(&turn.id, "a-chat").unwrap().unwrap();
}

/// When the answer to it came, which the host saves at `at`.
fn answers(store: &RoomStore, turn: &Turn, at: i64) -> i64 {
    runs(store, turn);
    let end = End::Done(Some("Two bags.".to_string()));
    let done = store.finish(&turn.id, TurnState::Running, end, at);
    done.unwrap().unwrap().finished_at.unwrap()
}

fn ids(entries: &[Entry]) -> Vec<&str> {
    entries.iter().map(Entry::id).collect()
}

/// A talk stands by when things were sent. Without these a page lacks who is at
/// work and what was answered last, and that comes up in it with the older page.
#[test]
fn a_page_has_the_older_turns_that_stand_in_it_or_under_it() {
    let (store, _dir) = store();
    let (_, heard) = says(&store, &["ana", "ben", "cleo", "dan", "eve"], 10);
    let [early, late, quiet, runs_on, waits] = &heard[..] else {
        panic!("five of them");
    };
    answers(&store, early, 20);
    let (second, _) = says(&store, &[], 30);
    let (third, _) = says(&store, &[], 40);
    answers(&store, late, 50);
    runs(&store, quiet);
    let passed = store.finish(&quiet.id, TurnState::Running, End::Passed, 60);
    assert!(passed.unwrap().unwrap().quiet);
    runs(&store, runs_on);

    let newest = store.page(GROUP, None, 1).unwrap();
    assert_eq!(ids(&newest.entries), [&third.id]);
    let beside = [&late.id, &quiet.id, &runs_on.id, &waits.id];
    assert_eq!(ids(&newest.older_turns), beside);
    let older = store.page(GROUP, Some(third.seq), 1).unwrap();
    assert_eq!(ids(&older.entries), [&second.id]);
    assert_eq!(ids(&older.older_turns), beside);

    // They are on no page twice, and the limit does not count them.
    let whole = store.page(GROUP, None, 50).unwrap();
    assert_eq!((whole.entries.len(), whole.has_more), (8, false));
    assert!(whole.older_turns.is_empty());
}

#[test]
fn a_page_does_not_come_with_all_that_was_ever_said() {
    let (store, _dir) = store();
    let names: Vec<String> = (0..=MAX_PAGE).map(|nth| format!("m{nth}")).collect();
    let names: Vec<&str> = names.iter().map(String::as_str).collect();
    let (_, heard) = says(&store, &names, 10);
    says(&store, &[], 20);
    for turn in &heard {
        answers(&store, turn, 30);
    }
    let page = store.page(GROUP, None, 1).unwrap();
    let last: Vec<&str> = heard[1..].iter().map(|turn| turn.id.as_str()).collect();
    assert_eq!(ids(&page.older_turns), last, "those that ended last");
}

/// The computer corrects its clock by a few seconds now and then.
#[test]
fn a_message_stands_under_what_was_there_also_when_the_clock_went_back() {
    let (store, _dir) = store();
    let now = 100 * MINUTE;
    let (_, heard) = says(&store, &["ana", "ben"], now);
    let first = answers(&store, &heard[0], now + 1_000);
    let back = now - MINUTE / 2;
    let (second, _) = says(&store, &[], back);
    let (third, _) = says(&store, &[], back + 1);
    let last = answers(&store, &heard[1], back + 2);
    let times = [first, second.at, third.at, last];
    assert!(times.is_sorted_by(|a, b| a < b), "{times:?}");

    // One that was wrong by more would spoil all times until it is there again.
    let (much_later, _) = says(&store, &[], now - 2 * MINUTE);
    assert_eq!(much_later.at, now - 2 * MINUTE);
}
