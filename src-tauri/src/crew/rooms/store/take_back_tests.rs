#![allow(clippy::unwrap_used, clippy::expect_used)]
//! A message is taken back whole or it stays, whatever its turns are at.

use super::*;
use crate::crew::rooms::model::{End, Entry, NewTurn, Target, Waiting};
use crate::crew::rooms::store::DB_FILE_NAME;

const GROUP: &str = "launch";

struct Room {
    store: RoomStore,
    dir: tempfile::TempDir,
}

impl Room {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let store = RoomStore::open(&dir.path().join(DB_FILE_NAME)).unwrap();
        Self { store, dir }
    }

    /// The same file, as the host finds it after a restart.
    fn reopened(self) -> Self {
        let Self { store, dir } = self;
        drop(store);
        let store = RoomStore::open(&dir.path().join(DB_FILE_NAME)).unwrap();
        Self { store, dir }
    }

    /// Posts `text` for `members`. Answers the message's id and its turns'.
    fn post(&self, text: &str, members: &[&str], command: Option<&str>) -> Vec<String> {
        let targets = members.iter().map(|id| Target {
            member_id: (*id).to_string(),
            name: id.to_uppercase(),
            hire: 1,
        });
        let entries = self
            .store
            .post(GROUP, text, &[], targets.collect(), command, 1)
            .unwrap();
        let ids = entries.iter().map(|entry| entry.id().to_string());
        ids.collect()
    }

    fn run(&self, turn: &str) -> Turn {
        let taken = self.store.claim(turn, 2).unwrap().unwrap();
        self.store.accepted(turn, "a-chat").unwrap().unwrap();
        taken
    }

    fn take_back(&self, id: &str) -> TakeBack {
        self.store.take_back(GROUP, id, 9).unwrap()
    }

    /// Who keeps the message `id` in the group.
    fn read_by(&self, id: &str) -> Vec<String> {
        match self.take_back(id) {
            TakeBack::Read(by) => by.into_iter().map(|by| by.name).collect(),
            other => panic!("{other:?}"),
        }
    }

    /// What everyone sees of the conversation.
    fn shown(&self) -> Vec<String> {
        let page = self.store.page(GROUP, None, 50).unwrap();
        let entries = page.entries.iter();
        entries
            .map(|entry| match entry {
                Entry::Message(message) => message.text.clone(),
                Entry::Turn(turn) => format!("{} {:?}", turn.member_id, turn.state),
            })
            .collect()
    }
}

#[test]
fn a_message_nobody_has_read_leaves_with_its_turns() {
    let room = Room::new();
    room.post("Before", &[], None);
    let ids = room.post("Oops", &["ana", "ben"], None);
    let TakeBack::Gone(turns) = room.take_back(&ids[0]) else {
        panic!("it stayed");
    };
    let ended: Vec<_> = turns.iter().map(|turn| (&turn.id, turn.state)).collect();
    let stopped = TurnState::Stopped;
    assert_eq!(ended, [(&ids[1], stopped), (&ids[2], stopped)]);

    assert_eq!(room.shown(), ["Before"]);
    let last = room.store.summary(GROUP).unwrap().last.unwrap();
    assert_eq!(last.text, "Before");
    assert!(room.store.queued().unwrap().is_empty());
    assert!(room.store.entries(&ids).unwrap().is_empty());
    assert_eq!(room.store.message_text(&ids[0]).unwrap(), None);
}

#[test]
fn a_teammate_who_is_asked_later_is_not_told_of_it() {
    let room = Room::new();
    let gone = room.post("Oops", &["ana"], None);
    room.take_back(&gone[0]);
    let next = room.post("What now?", &["ben"], None);
    let turn = room.run(&next[1]);
    let told = room.store.recent(&turn, "a-chat", 10).unwrap();
    assert_eq!((told.total, told.posted), (0, vec![]));
}

#[test]
fn a_message_stays_once_a_teammate_was_given_it() {
    let ends: [Option<End>; 4] = [
        None,
        Some(End::Done(Some("Done.".to_string()))),
        Some(End::Stopped),
        Some(End::Failed("host_stopped")),
    ];
    for end in ends {
        let room = Room::new();
        let ids = room.post("Go", &["ana", "ben"], None);
        room.run(&ids[1]);
        if let Some(end) = end {
            let ended = room.store.finish(&ids[1], TurnState::Running, end, 3);
            ended.unwrap().unwrap();
        }
        let before = room.shown();
        assert_eq!(room.read_by(&ids[0]), ["ANA"]);
        assert_eq!(room.shown(), before);
        assert_eq!(room.store.queued().unwrap().len(), 1, "ben still answers");
    }
}

#[test]
fn a_turn_on_something_else_that_was_told_of_it_counts() {
    let room = Room::new();
    let ids = room.post("Oops", &["ana"], None);
    let other = room.post("Something else", &["ben"], None);
    let turn = room.run(&other[1]);
    let told = room.store.recent(&turn, "a-chat", 10).unwrap();
    assert_eq!(told.posted[0].text, "Oops");
    assert_eq!(room.read_by(&ids[0]), ["BEN"]);
}

/// Ana works on what she was asked first when the message comes in, and what
/// still waits for her is not told with anything else.
#[test]
fn a_teammate_who_is_busy_with_something_earlier_has_not_read_it() {
    let room = Room::new();
    let first = room.post("First", &["ana"], None);
    let second = room.post("Second", &["ana"], None);
    room.run(&first[1]);
    assert!(matches!(room.take_back(&second[0]), TakeBack::Gone(_)));

    let room = Room::new();
    let first = room.post("First", &["ana"], None);
    room.run(&first[1]);
    let second = room.post("Second", &["ben"], None);
    assert!(matches!(room.take_back(&second[0]), TakeBack::Gone(_)));
}

#[test]
fn a_turn_the_chat_gave_back_has_not_read_it() {
    let room = Room::new();
    let ids = room.post("Go", &["ana"], None);
    room.store.claim(&ids[1], 2).unwrap().unwrap();
    let back = room.store.requeue(&ids[1], Waiting::Busy, 3);
    assert_eq!(back.unwrap().unwrap().state, TurnState::Queued);
    assert!(matches!(room.take_back(&ids[0]), TakeBack::Gone(_)));
}

/// "Try again" queues a second turn on the message.
#[test]
fn a_teammate_who_tries_again_has_read_it() {
    let failed = || End::Failed("turn_failed");
    let room = Room::new();
    let again = |ids: &[String]| {
        let tried = room.store.turn(&ids[1]).unwrap().unwrap();
        let ana = Target {
            member_id: "ana".to_string(),
            name: "ANA".to_string(),
            hire: 1,
        };
        let again = NewTurn::again(&tried, ana, None);
        room.store.queue(&again, 4).unwrap();
    };
    let ids = room.post("Send the offer", &["ana"], None);
    room.run(&ids[1]);
    let ended = room.store.finish(&ids[1], TurnState::Running, failed(), 3);
    ended.unwrap().unwrap();
    again(&ids);
    let before = room.shown();
    assert_eq!(room.read_by(&ids[0]), ["ANA"]);
    assert_eq!(room.shown(), before);

    // No agent of hers ever got a place for this one.
    let ids = room.post("Oops", &["ana"], None);
    room.store.take(&ids[1], 2).unwrap().unwrap();
    let ended = room.store.finish(&ids[1], TurnState::Running, failed(), 3);
    assert_eq!(ended.unwrap().unwrap().started_at, None);
    again(&ids);
    assert!(matches!(room.take_back(&ids[0]), TakeBack::Gone(turns) if turns.len() == 2));
}

#[test]
fn asked_twice_or_after_a_restart_the_answer_is_the_same() {
    let room = Room::new();
    let read = room.post("Go", &["ana"], None);
    room.run(&read[1]);
    let gone = room.post("Oops", &["ana"], None);
    assert!(matches!(room.take_back(&gone[0]), TakeBack::Gone(turns) if turns.len() == 1));
    assert_eq!(room.take_back(&gone[0]), TakeBack::Gone(vec![]));
    let room = room.reopened();
    assert_eq!(room.take_back(&gone[0]), TakeBack::Gone(vec![]));
    assert_eq!(room.read_by(&read[0]), ["ANA"]);
    assert_eq!(room.shown(), ["Go", "ana Running"]);
}

/// The command ledger forgets on a restart, so the store has to know.
#[test]
fn the_command_that_sent_it_is_still_known_after_a_restart() {
    let room = Room::new();
    let ids = room.post("Oops", &["ana"], Some("send-1"));
    room.take_back(&ids[0]);
    let room = room.reopened();
    assert!(room.store.is_taken_back("send-1").unwrap());
    assert!(!room.store.is_taken_back("send-2").unwrap());
    assert!(room.store.sent(GROUP, "send-1").unwrap().is_empty());
}

#[test]
fn a_message_of_another_group_is_not_known() {
    let room = Room::new();
    let ids = room.post("Go", &["ana"], None);
    let other = room.store.take_back("other", &ids[0], 9).unwrap();
    assert_eq!(other, TakeBack::Unknown);
    assert_eq!(room.take_back(&ids[1]), TakeBack::Unknown, "a turn");
    assert_eq!(room.shown().len(), 2);
}

#[test]
fn a_turn_taken_back_ends_after_what_ended_before_it() {
    let room = Room::new();
    let before = room.post("Before", &["ana"], None).remove(1);
    room.run(&before);
    let ended = room
        .store
        .finish(&before, TurnState::Running, End::Passed, 50_000);
    ended.unwrap().unwrap();
    let message = room.post("Oops", &["ben"], None).remove(0);
    let TakeBack::Gone(turns) = room.take_back(&message) else {
        panic!("somebody read it");
    };
    // And after the message that is taken back.
    assert_eq!(turns[0].finished_at, Some(50_002));
}
