#![allow(clippy::unwrap_used, clippy::expect_used)]
//! What makes a group unread, and what makes it read.

use super::*;
use crate::crew::rooms::model::{End, Entry, Target, Turn, TurnState};
use crate::crew::rooms::store::{Ask, Late, TakeBack, DB_FILE_NAME, MIGRATIONS};

const GROUP: &str = "launch";

struct Room {
    store: RoomStore,
    dir: tempfile::TempDir,
}

impl Room {
    fn new() -> Self {
        Self::at(tempfile::tempdir().unwrap())
    }

    fn at(dir: tempfile::TempDir) -> Self {
        let store = RoomStore::open(&dir.path().join(DB_FILE_NAME)).unwrap();
        Self { store, dir }
    }

    /// The same file, as the host finds it after a restart.
    fn reopened(self) -> Self {
        let Self { store, dir } = self;
        drop(store);
        Self::at(dir)
    }

    /// A person writes, and Ana begins to work on it.
    fn asked(&self) -> Turn {
        let ana = Target {
            member_id: "ana".to_string(),
            name: "Ana".to_string(),
            hire: 1,
        };
        let entries = self.store.post(GROUP, "Go", &[], vec![ana], None, 1);
        let id = entries.unwrap()[1].id().to_string();
        self.store.claim(&id, 2).unwrap().unwrap();
        self.store.accepted(&id, "ana-launch").unwrap().unwrap()
    }

    fn ends(&self, turn: &Turn, end: End) -> Turn {
        let ended = self.store.finish(&turn.id, TurnState::Running, end, 3);
        ended.unwrap().unwrap()
    }

    /// Ana answers a new message. Answers up to where that is.
    fn answered(&self) -> i64 {
        let turn = self.asked();
        let done = self.ends(&turn, End::Done(Some("Yes.".to_string())));
        done.said_rev.unwrap()
    }

    fn mark(&self) -> ReadMark {
        self.store.read_mark(GROUP).unwrap()
    }

    fn is_unread(&self) -> bool {
        self.mark().is_unread()
    }

    fn read(&self, rev: i64) -> (i64, bool) {
        self.store.mark_read(GROUP, rev).unwrap()
    }
}

#[test]
fn an_answer_is_unread_until_it_was_read() {
    let room = Room::new();
    assert_eq!(room.mark(), ReadMark::default(), "nobody wrote yet");
    let turn = room.asked();
    assert!(!room.is_unread(), "Ana works");
    let said = room.ends(&turn, End::Done(Some("Yes.".to_string())));
    let said = said.said_rev.unwrap();
    assert!(room.is_unread());
    assert_eq!(room.mark().said_rev, said);

    assert_eq!(room.read(said), (said, true));
    assert!(!room.is_unread());
    assert_eq!(room.read(said), (said, false), "sent twice");
}

#[test]
fn a_mark_that_comes_late_does_not_move_back() {
    let room = Room::new();
    let first = room.answered();
    let second = room.answered();
    assert_eq!(room.read(second), (second, true));
    for late in [first, 0, -1] {
        assert_eq!(room.read(late), (second, false));
    }
    assert!(!room.is_unread());
}

/// Else an answer that comes later would count as read.
#[test]
fn nobody_has_read_what_is_not_there_yet() {
    let room = Room::new();
    let first = room.answered();
    assert_eq!(room.read(i64::MAX), (first, true));
    assert!(room.answered() > first);
    let turn = room.asked();
    room.ends(&turn, End::Failed("turn_failed"));
    assert!(room.is_unread());
}

#[test]
fn a_restart_keeps_the_mark() {
    let room = Room::new();
    let read = room.answered();
    room.read(read);
    let room = room.reopened();
    assert_eq!(room.mark().read_rev, read);
    assert!(!room.is_unread());
    let turn = room.asked();
    room.ends(&turn, End::Done(Some("Also.".to_string())));
    let room = room.reopened();
    assert!(room.is_unread());
}

/// Whoever writes in a group has read what was there.
#[test]
fn a_persons_own_message_reads_the_group() {
    let room = Room::new();
    room.answered();
    assert!(room.is_unread());
    let entries = room.store.post(GROUP, "Thanks", &[], vec![], None, 4);
    assert!(!room.is_unread());
    let read = room.mark().read_rev;

    // Taken back, it was still written by somebody who saw the answer.
    let id = entries.unwrap()[0].id().to_string();
    let gone = room.store.take_back(GROUP, &id, 5).unwrap();
    assert!(matches!(gone, TakeBack::Gone(_)));
    assert_eq!(room.mark().read_rev, read);
    assert!(!room.is_unread());
}

#[test]
fn only_what_a_person_can_read_makes_a_group_unread() {
    let ends = [
        (End::Failed("turn_failed"), true),
        (End::Done(None), false),
        (End::Stopped, false),
    ];
    for (end, is_unread) in ends {
        let room = Room::new();
        let turn = room.asked();
        let case = format!("{end:?}");
        let ended = room.ends(&turn, end);
        assert_eq!(room.is_unread(), is_unread, "{case}");
        assert_eq!(ended.said_rev.is_some(), is_unread, "{case}");
    }
}

#[test]
fn late_work_and_the_word_about_a_reached_limit_are_unread_too() {
    let room = Room::new();
    let turn = room.asked();
    let done = room.ends(&turn, End::Done(Some("My helper looks.".to_string())));
    room.read(done.said_rev.unwrap());
    let ana = || Target {
        member_id: "ana".to_string(),
        name: "Ana".to_string(),
        hire: 1,
    };
    let late = Late {
        group: GROUP,
        member: ana(),
        follows: Some(&done),
        chat: "ana-launch",
        chat_turn: "wake-1",
    };
    let late = room.store.open_late(late, 4).unwrap();
    assert!(!room.is_unread(), "nothing is said yet");
    let late = room.ends(&late, End::Done(Some("All is fine.".to_string())));
    assert!(room.is_unread());
    room.read(late.said_rev.unwrap());

    let turn = room.asked();
    let ask = Ask {
        target: ana(),
        title: "Check",
        message: "Please check",
        chat_turn: "crew-1",
        barred: None,
    };
    let refused = room.store.hand_off(&turn, ask, 0, 5).unwrap();
    assert_eq!(refused.turn.unwrap().said_rev, None);
    room.ends(&turn, End::Done(None));
    let cap = room
        .store
        .queue_cap(&turn, Some(ana()), 5)
        .unwrap()
        .unwrap();
    assert!(!room.is_unread(), "the limit is not told yet");
    room.store.claim(&cap.id, 6).unwrap().unwrap();
    let cap = room.store.accepted(&cap.id, "ana-launch").unwrap().unwrap();
    room.ends(&cap, End::Done(Some("We stopped here.".to_string())));
    assert!(room.is_unread());
}

/// The page tells what is new from this number.
#[test]
fn a_page_says_where_each_answer_stands() {
    let room = Room::new();
    let said = room.answered();
    let page = room.store.page(GROUP, None, 10).unwrap();
    let revs: Vec<Option<i64>> = page
        .entries
        .iter()
        .filter_map(|entry| match entry {
            Entry::Turn(turn) => Some(turn.said_rev),
            Entry::Message(_) => None,
        })
        .collect();
    assert_eq!(revs, [Some(said)]);
}

/// Ana's job in the group, which `turn` told of.
fn begins_job(room: &Room, turn: &Turn) {
    let job = serde_json::json!({ "turnId": turn.chat_turn_id });
    let sql = "INSERT INTO work (id, rev, chat_id, group_id, state, work_json)
         VALUES ('job', 1, 'ana-launch', 'launch', 'working', ?1)";
    let db = room.store.db.lock();
    db.execute(sql, params![job.to_string()]).unwrap();
}

fn job_is(room: &Room, state: &str) {
    let db = room.store.db.lock();
    db.execute("UPDATE work SET state = ?1", params![state])
        .unwrap();
}

/// The answer that told of it is one of them.
#[test]
fn the_rounds_of_a_job_are_unread_once_it_stops() {
    let room = Room::new();
    let first = room.asked();
    begins_job(&room, &first);
    let round = room.asked();
    {
        let sql = "UPDATE entry SET work_id = 'job' WHERE id = ?1";
        let db = room.store.db.lock();
        db.execute(sql, params![round.id]).unwrap();
    }
    for turn in [first, round] {
        job_is(&room, "working");
        let said = room.ends(&turn, End::Done(Some("One.".to_string())));
        assert!(!room.is_unread());
        job_is(&room, "waiting");
        assert!(!room.is_unread());
        job_is(&room, "halted");
        assert!(room.is_unread());
        assert_eq!(room.mark().said_rev, said.said_rev.unwrap());
    }
}

/// It stays so when the next round begins.
#[test]
fn what_a_member_answers_between_two_rounds_is_unread_at_once() {
    let room = Room::new();
    let first = room.asked();
    begins_job(&room, &first);
    room.ends(&first, End::Done(Some("One.".to_string())));
    job_is(&room, "waiting");
    let said = room.answered();
    assert!(room.is_unread());
    assert_eq!(room.mark().said_rev, said);
    job_is(&room, "working");
    assert!(room.is_unread());
}

#[test]
fn a_group_deleted_and_made_again_with_its_id_begins_anew() {
    let room = Room::new();
    room.read(room.answered());
    room.store.delete_group(GROUP).unwrap();
    assert_eq!(room.mark(), ReadMark::default());
    room.answered();
    assert!(room.is_unread());
}

/// Else every old group would be unread on the day of the update.
#[test]
fn what_an_older_host_kept_counts_as_read() {
    let dir = tempfile::tempdir().unwrap();
    let before = MIGRATIONS
        .iter()
        .position(|sql| sql.contains("CREATE TABLE group_read"))
        .unwrap();
    let db = Connection::open(dir.path().join(DB_FILE_NAME)).unwrap();
    for sql in &MIGRATIONS[..before] {
        db.execute_batch(sql).unwrap();
    }
    db.pragma_update(None, "user_version", before).unwrap();
    db.execute_batch(
        "UPDATE room_rev SET value = 7;
         INSERT INTO entry (id, rev, posted_rev, kind, group_id, request_id, member_id,
             member_name, hire, cause, state, text, created_at, finished_at)
         VALUES ('old', 5, 5, 'turn', 'launch', 'gone', 'ana', 'Ana', 1, 'message', 'done',
             'Yes.', 1, 1),
             ('failed', 7, NULL, 'turn', 'launch', 'gone', 'ana', 'Ana', 1, 'message', 'failed',
             NULL, 1, 1);",
    )
    .unwrap();
    drop(db);

    let room = Room::at(dir);
    let old = ReadMark {
        read_rev: 7,
        said_rev: 5,
    };
    assert_eq!(room.mark(), old);
    assert!(!room.is_unread());
    let turn = room.asked();
    room.ends(&turn, End::Done(Some("New.".to_string())));
    assert!(room.is_unread());
}
