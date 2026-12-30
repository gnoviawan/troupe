#![allow(clippy::unwrap_used, clippy::expect_used)]
//! What the store tells of the runs of a group's routine.

use super::*;
use crate::crew::rooms::model::{ByRoutine, End, Target, TurnState};
use crate::crew::rooms::store::{Sent, DB_FILE_NAME};

const GROUP: &str = "launch";

fn open(dir: &tempfile::TempDir) -> RoomStore {
    RoomStore::open(&dir.path().join(DB_FILE_NAME)).unwrap()
}

/// The run `run` begins, and its turn ends as `end` when the clock says `at`.
fn ran(store: &RoomStore, run: &str, end: End, at: i64) -> Turn {
    let by = ByRoutine {
        id: "plan".to_string(),
        name: "Plan".to_string(),
        run_id: run.to_string(),
    };
    let command = command_of_run(run);
    let sent = Sent {
        group: GROUP,
        text: "Post the plan.",
        mentions: &[],
        files: &[],
        only_files: false,
        command: Some(&command),
        via: None,
        routine: Some(&by),
    };
    let ana = Target {
        member_id: "ana".to_string(),
        name: "Ana".to_string(),
        hire: 1,
    };
    let entries = store.post_message(sent, vec![ana], at).unwrap();
    let id = entries[1].id();
    store.claim(id, at).unwrap().unwrap();
    let ended = store.finish(id, TurnState::Running, end, at);
    ended.unwrap().unwrap()
}

fn said(text: &str) -> End {
    End::Done(Some(text.to_string()))
}

#[test]
fn the_last_run_is_the_one_that_ended_last_also_when_the_clock_was_set_back() {
    let dir = tempfile::tempdir().unwrap();
    let store = open(&dir);
    let last = || store.last_run(GROUP).unwrap().map(|turn| turn.id);
    assert_eq!(last(), None);
    ran(&store, "run-1", said("Monday."), 9_000);
    for (run, end) in [
        ("run-2", said("Tuesday.")),
        ("run-3", End::Failed("turn_failed")),
        ("run-4", End::Stopped),
    ] {
        let turn = ran(&store, run, end, 1_000);
        assert_eq!(last(), Some(turn.id), "{run}");
    }
}
