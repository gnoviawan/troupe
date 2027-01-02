#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Where a new topic of a group begins, which chat is from before it, and what a
//! chat of it is told.

use super::*;
use crate::crew::rooms::model::{ByRoutine, Cause, End, Entry, NewTurn, Target, TurnState};
use crate::crew::rooms::store::{Sent, TakeBack, DB_FILE_NAME};

const GROUP: &str = "launch";
const OLD: &str = "old-chat";
const NEW: &str = "new-chat";

struct Room {
    store: RoomStore,
    _dir: tempfile::TempDir,
}

fn target(member: &str) -> Target {
    Target {
        member_id: member.to_string(),
        name: member.to_uppercase(),
        hire: 1,
    }
}

impl Room {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let store = RoomStore::open(&dir.path().join(DB_FILE_NAME)).unwrap();
        Self { store, _dir: dir }
    }

    /// Posts `text` for `members` and answers the message's id and its turns'.
    fn send(&self, sent: Sent<'_>, members: &[&str]) -> Vec<String> {
        let targets = members.iter().map(|id| target(id)).collect();
        let entries = self.store.post_message(sent, targets, 1).unwrap();
        entries.iter().map(|entry| entry.id().to_string()).collect()
    }

    fn post(&self, text: &str, members: &[&str]) -> Vec<String> {
        self.send(sent(text, false), members)
    }

    fn topic(&self, text: &str, members: &[&str]) -> Vec<String> {
        self.send(sent(text, true), members)
    }

    /// `chat` answers the queued turn `id` with `reply`.
    fn answers(&self, id: &str, chat: &str, reply: &str) -> Turn {
        let turn = self.store.claim(id, 2).unwrap().unwrap();
        self.store.accepted(id, chat).unwrap().unwrap();
        let end = End::Done(Some(reply.to_string()));
        let ended = self.store.finish(id, TurnState::Running, end, 3);
        ended.unwrap().unwrap();
        turn
    }

    fn claimed(&self, id: &str) -> Turn {
        self.store.claim(id, 2).unwrap().unwrap()
    }

    /// Queues more work of the request `request` for `member`, as a teammate's
    /// answer does.
    fn more_of(&self, request: &str, member: &str) -> String {
        let turn = NewTurn {
            cause: Cause::Handoff,
            ask: Some("Go on".to_string()),
            ..NewTurn::on_message(GROUP, request, target(member))
        };
        self.store.queue(&turn, 2).unwrap().id
    }

    fn is_before(&self, turn: &Turn, chat: &str) -> bool {
        self.store.is_before_topic(turn, chat).unwrap()
    }

    /// What `turn` is told in `chat` of what was posted.
    fn told(&self, turn: &Turn, chat: &str) -> (usize, Vec<String>) {
        let missed = self.store.recent(turn, chat, 20).unwrap();
        let posted = missed.posted.into_iter().map(|posted| posted.text);
        (missed.total, posted.collect())
    }

    /// The messages with a line over them.
    fn lines(&self) -> Vec<String> {
        let page = self.store.page(GROUP, None, 50).unwrap();
        let messages = page.entries.into_iter().filter_map(|entry| match entry {
            Entry::Message(message) if message.new_topic => Some(message.text),
            _ => None,
        });
        messages.collect()
    }
}

fn sent(text: &str, new_topic: bool) -> Sent<'_> {
    Sent {
        group: GROUP,
        text,
        mentions: &[],
        files: &[],
        only_files: false,
        command: None,
        via: None,
        routine: None,
        new_topic,
        of_ai: false,
        is_for_all: false,
    }
}

#[test]
fn a_topic_begins_with_its_message_and_only_after_something_was_said() {
    let room = Room::new();
    room.topic("Hello", &[]);
    assert!(room.lines().is_empty(), "there is nothing to leave behind");
    room.post("Is it paid?", &[]);
    let oops = room.topic("Oops", &["ana"]);
    assert_eq!(room.lines(), ["Oops"]);

    // The line goes with its message, and comes with the next one that has it.
    let gone = room.store.take_back(GROUP, &oops[0], 9).unwrap();
    assert!(matches!(gone, TakeBack::Gone(_)));
    assert!(room.lines().is_empty());
    let turn = room.post("And shipped?", &["ana"]).remove(1);
    let turn = room.claimed(&turn);
    assert_eq!(room.told(&turn, NEW).0, 2);
    assert_eq!(room.store.last_before_topic(&turn, NEW).unwrap(), None);
}

#[test]
fn a_chat_is_from_before_the_topic_until_it_has_a_turn_of_it() {
    let room = Room::new();
    let first = room.post("Is it paid?", &["ana"]);
    let waits = room.post("And shipped?", &["ana"]).remove(1);
    let turn = room.claimed(&first[1]);
    assert!(!room.is_before(&turn, OLD), "no topic began");
    room.store.accepted(&first[1], OLD).unwrap().unwrap();

    let second = room.topic("The new flyer", &["ana"]);
    // What was asked before the line is still work of the old chat.
    let waited = room.answers(&waits, OLD, "Yes");
    assert!(!room.is_before(&waited, OLD));
    let turn = room.claimed(&second[1]);
    assert!(room.is_before(&turn, OLD));
    assert!(!room.is_before(&turn, NEW), "nothing was said there");
    room.store.accepted(&second[1], NEW).unwrap().unwrap();

    // More of the old topic comes later, and leaves the new chat what it is.
    let late = room.claimed(&room.more_of(&first[0], "ana"));
    assert!(!room.is_before(&late, NEW));
    room.store.accepted(&late.id, NEW).unwrap().unwrap();
    let next = room.claimed(&room.post("In blue", &["ana"])[1]);
    assert!(!room.is_before(&next, NEW));

    let third = room.claimed(&room.topic("The party", &["ana"])[1]);
    assert!(room.is_before(&third, NEW));
}

#[test]
fn a_chat_of_the_topic_hears_what_was_said_since_and_the_last_words_before() {
    let room = Room::new();
    for number in 0..30 {
        room.post(&format!("Old {number}"), &[]);
    }
    let old = room.post("Is it paid?", &["ben"]);
    room.answers(&old[1], "ben-old", "It is paid");
    let topic = room.topic("The new flyer", &["ben"]);
    room.post("In blue", &[]);

    let turn = room.claimed(&room.post("And you, Ana?", &["ana"])[1]);
    let since = ["The new flyer", "In blue"].map(str::to_string);
    assert_eq!(room.told(&turn, NEW), (2, since.to_vec()));
    let last = room.store.last_before_topic(&turn, NEW).unwrap().unwrap();
    let words = [
        (By::User, "Is it paid?".to_string()),
        (By::Teammate("BEN".to_string()), "It is paid".to_string()),
    ];
    assert_eq!(last, words);

    // Ben's own words are his. A chat that took a turn heard it already.
    let ben = room.claimed(&topic[1]);
    let last = room.store.last_before_topic(&ben, NEW).unwrap().unwrap();
    assert_eq!(last[1].0, By::Itself);
    room.store.accepted(&ben.id, "ben-new").unwrap().unwrap();
    let next = room.claimed(&room.post("Bigger", &["ben"])[1]);
    let again = room.store.last_before_topic(&next, "ben-new").unwrap();
    assert_eq!(again, None);
}

/// A routine posts what it does into the topic that is open.
#[test]
fn a_routine_goes_into_the_open_topic_and_begins_none() {
    let room = Room::new();
    let routine = ByRoutine {
        id: "daily".to_string(),
        name: "Daily".to_string(),
        run_id: "run-1".to_string(),
    };
    let by_routine = |text| Sent {
        routine: Some(&routine),
        ..sent(text, false)
    };
    room.send(by_routine("Count the orders"), &[]);
    let topic = room.topic("The new flyer", &["ana"]).remove(1);
    let turn = room.answers(&topic, NEW, "It is done");
    let last = room.store.last_before_topic(&turn, "other").unwrap();
    let words = vec![(By::Routine, "Count the orders".to_string())];
    assert_eq!(last, Some(words));

    let run = room.send(by_routine("Count them again"), &["ana"]);
    assert!(!room.is_before(&room.claimed(&run[1]), NEW));
    assert_eq!(room.lines(), ["The new flyer"]);
}
