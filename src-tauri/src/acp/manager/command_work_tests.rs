//! Whether a member's chat asks when it may go on with what a command brings
//! that an earlier turn left running in the background.

use parking_lot::Mutex;
use serde_json::{json, Value};

use super::native_subagent_work_tests::{tells, Member, ALONE, CHAT, CHILD};
use super::DriverState;
use crate::acp::session::TurnEnd;
use crate::crew::rooms::asks_first;

fn update(driver: &Mutex<DriverState>, update: Value) {
    let update = serde_json::from_value(update).unwrap();
    driver.lock().background_commands().note(CHAT, &update, 1);
}

/// The turn of the chat ends while its command runs.
fn leaves_a_command(driver: &Mutex<DriverState>) {
    let call = json!({
        "sessionUpdate": "tool_call", "toolCallId": "command", "title": "npm run watch",
        "kind": "execute", "status": "in_progress",
    });
    update(driver, call);
    let mut driver = driver.lock();
    let listed = driver.end_turn_background_commands(CHAT, TurnEnd::Stopped);
    assert_eq!(listed.unwrap().commands.len(), 1);
}

fn takes(member: &Member, driver: &Mutex<DriverState>, turn: &str) {
    driver.lock().background_commands().begin_turn(CHAT);
    member.takes(turn);
}

fn asks(driver: &Mutex<DriverState>, session: &str) -> bool {
    let beside = driver.lock().works_beside(session);
    beside.iter().any(|turn| asks_first(turn))
}

#[tokio::test]
async fn a_command_of_a_turn_that_asked_has_later_turns_ask_too() {
    let member = Member::new();
    let [one, _, free] = member.turns();
    for (began, then) in [(one, true), (ALONE, true), (free, false), ("own-1", false)] {
        member.begins(began);
        let driver = Mutex::new(DriverState::new());
        leaves_a_command(&driver);
        takes(&member, &driver, free);
        tells(&driver, CHAT, CHILD, Some("running"));
        for session in [CHAT, CHILD] {
            assert_eq!(asks(&driver, session), then, "{began}, {session}");
        }
        let done = json!({
            "sessionUpdate": "tool_call_update", "toolCallId": "command", "status": "completed",
        });
        update(&driver, done);
        assert_eq!(asks(&driver, CHAT), then, "{began}, it ended");
        // The agent may hear of the end only in the next turn.
        takes(&member, &driver, "own-2");
        assert_eq!(asks(&driver, CHAT), then, "{began}, the next turn");
        takes(&member, &driver, "own-3");
        assert!(!asks(&driver, CHAT), "{began}, the turn after that");
    }
}
