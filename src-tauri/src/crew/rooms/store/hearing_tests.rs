#![allow(clippy::unwrap_used, clippy::expect_used)]
//! What the transcripts keep of a message that everyone heard, and that a turn
//! in which a member passed is found nowhere.

use std::ops::ControlFlow;

use super::*;
use crate::crew::rooms::model::{End, Entry, TurnState};
use crate::crew::rooms::store::{Ask, Look, Sent, DB_FILE_NAME, STILL_WORKING};

#[path = "reaction_tests.rs"]
mod reaction_tests;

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

    fn reopened(self) -> Self {
        let Self { store, dir } = self;
        drop(store);
        let store = RoomStore::open(&dir.path().join(DB_FILE_NAME)).unwrap();
        Self { store, dir }
    }

    /// A person writes `text`, and each of `members` hears it.
    fn heard(&self, text: &str, members: &[&str], at: i64) -> Vec<Turn> {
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
            is_for_all: true,
        };
        let targets = members.iter().map(|id| target(id)).collect();
        let entries = self.store.post_message(sent, targets, at).unwrap();
        let turns = entries.into_iter().filter_map(|entry| match entry {
            Entry::Turn(turn) => Some(*turn),
            Entry::Message(_) => None,
        });
        turns.collect()
    }

    fn runs(&self, turn: &Turn) {
        self.store.claim(&turn.id, 2).unwrap().unwrap();
        let chat = format!("{}-chat", turn.member_id);
        self.store.accepted(&turn.id, &chat).unwrap().unwrap();
    }

    fn ends(&self, turn: &Turn, end: End) -> Turn {
        self.runs(turn);
        self.over(turn, end)
    }

    fn over(&self, turn: &Turn, end: End) -> Turn {
        let over = self.store.finish(&turn.id, TurnState::Running, end, 3);
        over.unwrap().unwrap()
    }

    /// Who would get a turn now because nobody took a message.
    fn due(&self) -> Option<Turn> {
        let heard = self.store.heard_by_all().unwrap();
        let first = heard.first()?.first()?;
        let member = target(&first.member_id);
        self.store.queue_answer(first, Some(member)).unwrap()
    }
}

fn target(member: &str) -> Target {
    Target {
        member_id: member.to_string(),
        name: member.to_uppercase(),
        hire: 1,
    }
}

fn says(text: &str) -> End {
    End::Done(Some(text.to_string()))
}

#[test]
fn a_member_that_passed_is_found_nowhere() {
    let room = Room::new();
    let turns = room.heard("Who has the keys?", &["ana", "ben"], 1);
    assert!(turns.iter().all(|turn| turn.may_pass && !turn.quiet));
    let read = room.store.read_mark(GROUP).unwrap();
    let passed = room.ends(&turns[0], End::Passed);
    let failed = room.ends(&turns[1], End::Failed("turn_failed"));
    assert_eq!(passed.state, TurnState::Done);
    assert_eq!(failed.state, TurnState::Failed);

    // Also after a start, which gives entries of older hosts what they lack.
    let room = room.reopened();
    for turn in &turns {
        let kept = room.store.turn(&turn.id).unwrap().unwrap();
        assert!(kept.may_pass && kept.quiet);
        assert_eq!((kept.text, kept.said_rev), (None, None));
    }
    assert_eq!(room.store.read_mark(GROUP).unwrap(), read);
    let last = room.store.summary(GROUP).unwrap().last.unwrap();
    assert_eq!(last.text, "Who has the keys?");
    for member in ["ana", "ben"] {
        let did = room.store.elsewhere(member, 1, "own-chat", 4, |_| true);
        let did = did.unwrap();
        assert!(did.done.is_empty() && did.now.is_empty());
        let mut found = 0;
        let look = Look {
            member,
            hire: 1,
            chat: "own-chat",
            group: None,
        };
        let count = |_| {
            found += 1;
            ControlFlow::Continue(())
        };
        let looked = room.store.look_back(look, i64::MAX, |_| true, count);
        looked.unwrap();
        assert_eq!(found, 0);
    }
}

/// What ended before anybody could read something of it says nothing. The rest
/// is a turn like every other.
#[test]
fn only_a_turn_without_a_trace_is_quiet() {
    let room = Room::new();
    let ends = [
        (End::Passed, true),
        (End::Done(None), true),
        (End::LetGo, true),
        (End::Failed("turn_failed"), true),
        (End::InCircles(3), true),
        (End::Failed(STILL_WORKING), false),
        (End::Stopped, false),
        (says("Two bags."), false),
    ];
    for (end, is_quiet) in ends {
        let turn = room.heard("Go", &["ana"], 1).remove(0);
        assert_eq!(room.ends(&turn, end.clone()).quiet, is_quiet, "{end:?}");

        // Words that somebody could read stay, unless the member passes.
        let turn = room.heard("Go", &["ana"], 1).remove(0);
        room.runs(&turn);
        room.store.spoke(&turn.id).unwrap();
        let is_pass = end == End::Passed;
        assert_eq!(room.over(&turn, end.clone()).quiet, is_pass, "{end:?}");

        // Who asked the person something, or made a file, has not passed.
        let turn = room.heard("Go", &["ana"], 1).remove(0);
        room.runs(&turn);
        room.store.did_more(&turn.id).unwrap();
        assert!(!room.over(&turn, end).quiet);

        // Nor did one that was asked by name.
        let asked = room
            .store
            .post(GROUP, "Go", &[], vec![target("ana")], None, 1);
        let Entry::Turn(asked) = asked.unwrap().remove(1) else {
            panic!("no turn")
        };
        assert!(!room.ends(&asked, End::Passed).quiet);
    }
}

#[test]
fn who_handed_work_on_has_not_passed() {
    let room = Room::new();
    let turn = room.heard("Go", &["ana"], 1).remove(0);
    room.runs(&turn);
    let ask = Ask {
        target: target("ben"),
        title: "Count",
        message: "Count the bags.",
        chat_turn: "a-turn",
        barred: None,
    };
    let asker = room.store.turn(&turn.id).unwrap().unwrap();
    room.store.hand_off(&asker, ask, 3, 2).unwrap();
    let over = room.over(&turn, End::Passed);
    assert_eq!((over.state, over.quiet), (TurnState::Done, false));
    assert_eq!(room.due(), None, "Ben is on it");
}

#[test]
fn a_message_nobody_took_gets_one_more_turn_and_no_second() {
    let room = Room::new();
    let turns = room.heard("Go", &["ana", "ben"], 1);
    room.ends(&turns[0], End::Passed);
    assert_eq!(room.due(), None, "Ben still has it");
    room.ends(&turns[1], End::LetGo);

    let room = room.reopened();
    assert!(room.store.is_answer_due(&turns[0].request_id).unwrap());
    let due = room.due().unwrap();
    assert!(!due.may_pass);
    assert_eq!(due.request_id, turns[0].request_id);
    assert_eq!(due.created_at, 1, "it waited as long as the message");
    assert!(room.store.has_to_answer(&due).unwrap());
    room.ends(&due, End::Failed("turn_failed"));
    let failed = room.store.turn(&due.id).unwrap().unwrap();
    assert!(!failed.quiet, "the person sees that and tries again");
    assert!(!room.store.is_answer_due(&due.request_id).unwrap());
    assert_eq!(room.reopened().due(), None);
}

#[test]
fn nobody_has_to_answer_what_was_answered_stopped_or_taken_back() {
    let room = Room::new();
    let turns = room.heard("Answered", &["ana", "ben"], 1);
    room.ends(&turns[0], says("Two bags."));
    room.ends(&turns[1], End::Passed);
    assert_eq!(room.due(), None);
    assert!(!room.store.is_answer_due(&turns[0].request_id).unwrap());

    let turns = room.heard("Stopped", &["ana", "ben"], 1);
    room.ends(&turns[0], End::Passed);
    room.ends(&turns[1], End::Stopped);
    assert_eq!(room.due(), None);

    let turns = room.heard("Stopped when all were done", &["ana"], 1);
    room.ends(&turns[0], End::Passed);
    room.store.let_be(&turns[0].request_id).unwrap();
    assert_eq!(room.due(), None);

    let turns = room.heard("Taken back", &["ana"], 1);
    room.store
        .take_back(GROUP, &turns[0].request_id, 2)
        .unwrap();
    assert_eq!(room.due(), None);
    assert!(!room.store.is_answer_due(&turns[0].request_id).unwrap());
}

/// Otherwise a page of messages that everybody heard would be nearly empty.
#[test]
fn quiet_turns_take_no_room_on_a_page() {
    let room = Room::new();
    for at in 1..=3 {
        let turns = room.heard(&format!("Message {at}"), &["ana", "ben", "cleo"], at);
        room.ends(&turns[0], says("Yes."));
        room.ends(&turns[1], End::Passed);
        room.ends(&turns[2], End::Passed);
    }
    let shown = |before: Option<i64>| {
        let page = room.store.page(GROUP, before, 4).unwrap();
        let is_shown = |entry: &&Entry| !matches!(entry, Entry::Turn(turn) if turn.quiet);
        let count = page.entries.iter().filter(is_shown).count();
        (count, page.entries[0].seq(), page.has_more)
    };
    let (count, oldest, has_more) = shown(None);
    assert_eq!((count, has_more), (4, true));
    let (count, first, has_more) = shown(Some(oldest));
    assert_eq!((count, has_more), (2, false));
    assert!(first < oldest);
}

/// Ben was told of it neither by the turn he had meanwhile nor by one of its own.
#[test]
fn a_message_that_waited_in_vain_is_told_with_the_next_turn_and_once() {
    let room = Room::new();
    let first = room.heard("Who has the keys?", &["ben"], 1).remove(0);
    let second = room.heard("And who locks up?", &["ben"], 2).remove(0);
    let told = |turn: &Turn| -> Vec<String> {
        let turn = room.store.turn(&turn.id).unwrap().unwrap();
        let missed = room.store.recent(&turn, "ben-chat", 20).unwrap();
        missed.posted.into_iter().map(|one| one.text).collect()
    };
    room.runs(&first);
    assert!(told(&first).is_empty(), "the second still waits for him");
    let let_go = room
        .store
        .finish(&second.id, TurnState::Queued, End::LetGo, 3);
    assert!(let_go.unwrap().unwrap().quiet);
    room.over(&first, says("I have them."));

    for (text, before) in [("And now?", vec!["And who locks up?"]), ("Thanks", vec![])] {
        let next = room.heard(text, &["ben"], 4).remove(0);
        room.runs(&next);
        assert_eq!(told(&next), before);
        room.over(&next, End::Passed);
    }
}
