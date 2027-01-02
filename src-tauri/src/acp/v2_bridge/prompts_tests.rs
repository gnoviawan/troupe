#![allow(clippy::unwrap_used, clippy::expect_used)]
use serde_json::{json, Value};

use super::prompts::Prompts;

fn state(prompts: &mut Prompts, update: Value) -> Vec<Value> {
    prompts.state(update.as_object().expect("an update"))
}

fn running(prompts: &mut Prompts) {
    assert!(state(prompts, json!({ "state": "running" })).is_empty());
}

fn idle(prompts: &mut Prompts, reason: &str) -> Vec<Value> {
    state(prompts, json!({ "state": "idle", "stopReason": reason }))
}

/// Prompt `id`, answered with a message of its own, and at work.
fn at_work(id: u64) -> Prompts {
    let mut prompts = Prompts::default();
    prompts.sent(json!(id));
    assert_eq!(prompts.inserted(&json!(id), "m"), None);
    running(&mut prompts);
    prompts
}

fn stopped(id: u64, reason: &str) -> Value {
    json!({ "jsonrpc": "2.0", "id": id, "result": { "stopReason": reason } })
}

#[test]
fn a_prompt_is_answered_when_its_work_ends() {
    for reason in [
        "end_turn",
        "max_tokens",
        "max_turn_requests",
        "refusal",
        "cancelled",
    ] {
        assert_eq!(idle(&mut at_work(1), reason), [stopped(1, reason)]);
    }
}

#[test]
fn work_that_ends_without_a_known_reason_still_answers() {
    for end in [
        json!({ "state": "idle" }),
        json!({ "state": "idle", "stopReason": null }),
        json!({ "state": "idle", "stopReason": "_vendor/else" }),
    ] {
        assert_eq!(state(&mut at_work(1), end), [stopped(1, "end_turn")]);
    }
}

#[test]
fn a_failure_after_insertion_is_the_error_v1_had_on_the_answer() {
    let details = json!({ "code": -32000, "message": "Sign in again", "data": { "a": 1 } });
    let end = json!({ "state": "idle", "stopReason": "error", "error": details });
    assert_eq!(
        state(&mut at_work(1), end),
        [json!({ "jsonrpc": "2.0", "id": 1, "error": details })]
    );
    let [answer] = &idle(&mut at_work(1), "error")[..] else {
        panic!("one answer");
    };
    assert_eq!(answer["error"]["code"], -32603);
}

/// The connection would drop such an answer, and the turn would hang.
#[test]
fn a_failure_that_is_not_well_formed_still_answers() {
    for (details, message) in [
        (json!({ "code": "overloaded", "message": "Busy" }), "Busy"),
        (
            json!({ "code": 5_000_000_000_i64, "message": "Busy" }),
            "Busy",
        ),
        (json!({ "message": "Busy" }), "Busy"),
        (
            json!({ "code": -32000 }),
            "The agent stopped because of an error",
        ),
        (json!("Busy"), "The agent stopped because of an error"),
    ] {
        let end = json!({ "state": "idle", "stopReason": "error", "error": details });
        assert_eq!(
            state(&mut at_work(1), end),
            [json!({ "jsonrpc": "2.0", "id": 1, "error": { "code": -32603, "message": message } })]
        );
    }
}

#[test]
fn waiting_for_the_user_does_not_end_a_turn() {
    let mut prompts = at_work(1);
    for wait in ["requires_action", "unknown", "_vendor/else", "running"] {
        assert!(
            state(&mut prompts, json!({ "state": wait })).is_empty(),
            "{wait}"
        );
    }
    assert_eq!(idle(&mut prompts, "end_turn"), [stopped(1, "end_turn")]);
    assert!(idle(&mut prompts, "end_turn").is_empty(), "answered once");
}

#[test]
fn a_refused_prompt_keeps_its_error_and_a_cancelled_one_ends() {
    let mut prompts = Prompts::default();
    prompts.sent(json!(1));
    let refused = json!({ "jsonrpc": "2.0", "id": 1, "error": { "code": -32000, "message": "x" } });
    assert_eq!(prompts.refused(refused.clone()), Some(refused));
    prompts.sent(json!(2));
    prompts.cancel();
    let cancelled = json!({ "jsonrpc": "2.0", "id": 2, "error": { "code": -32800 } });
    assert_eq!(prompts.refused(cancelled), Some(stopped(2, "cancelled")));
    assert!(!prompts.is_working());
}

/// The agent may report the message and even end the work first.
#[test]
fn work_that_ends_before_the_agent_answers_is_not_lost() {
    let mut prompts = Prompts::default();
    prompts.sent(json!(1));
    running(&mut prompts);
    prompts.joined("m1");
    assert!(idle(&mut prompts, "end_turn").is_empty());
    running(&mut prompts);
    assert!(
        idle(&mut prompts, "end_turn").is_empty(),
        "work of the agent's own"
    );
    assert_eq!(
        prompts.inserted(&json!(1), "m1"),
        Some(stopped(1, "end_turn"))
    );
}

/// Work the agent does on its own ends while a prompt waits to join.
#[test]
fn the_end_of_other_work_does_not_answer_a_waiting_prompt() {
    let mut prompts = Prompts::default();
    running(&mut prompts);
    prompts.sent(json!(1));
    assert!(idle(&mut prompts, "end_turn").is_empty());
    assert_eq!(prompts.inserted(&json!(1), "m1"), None);
    running(&mut prompts);
    assert_eq!(idle(&mut prompts, "end_turn"), [stopped(1, "end_turn")]);
}

/// Claude and Codex send their idle state again when background work ends.
#[test]
fn a_repeated_idle_does_not_end_a_prompt_that_just_joined() {
    let mut prompts = Prompts::default();
    prompts.sent(json!(1));
    prompts.joined("m1");
    assert!(state(&mut prompts, json!({ "state": "idle", "background": [] })).is_empty());
    assert_eq!(prompts.inserted(&json!(1), "m1"), None);
    running(&mut prompts);
    assert_eq!(idle(&mut prompts, "end_turn"), [stopped(1, "end_turn")]);
}

#[test]
fn the_end_of_cancelled_work_is_not_the_end_of_the_next_prompt() {
    let mut prompts = at_work(1);
    prompts.cancel();
    prompts.sent(json!(2));
    assert_eq!(prompts.inserted(&json!(2), "m2"), None);
    assert_eq!(idle(&mut prompts, "cancelled"), [stopped(1, "cancelled")]);
    running(&mut prompts);
    assert_eq!(idle(&mut prompts, "end_turn"), [stopped(2, "end_turn")]);
}

/// The cancelled work was the agent's own, so no prompt was cancelled.
#[test]
fn the_end_of_cancelled_background_work_is_not_the_end_of_the_next_prompt() {
    for is_reported_first in [false, true] {
        let mut prompts = Prompts::default();
        running(&mut prompts);
        prompts.cancel();
        prompts.sent(json!(1));
        if is_reported_first {
            prompts.joined("m");
            assert!(idle(&mut prompts, "cancelled").is_empty());
            assert_eq!(prompts.inserted(&json!(1), "m"), None);
        } else {
            assert_eq!(prompts.inserted(&json!(1), "m"), None);
            assert!(idle(&mut prompts, "cancelled").is_empty());
        }
        running(&mut prompts);
        assert_eq!(idle(&mut prompts, "end_turn"), [stopped(1, "end_turn")]);
    }
}

/// A cancel that came before the agent started ended nothing.
#[test]
fn a_cancel_that_stopped_nothing_ends_every_prompt_with_the_work() {
    let mut prompts = Prompts::default();
    prompts.sent(json!(1));
    assert_eq!(prompts.inserted(&json!(1), "m1"), None);
    prompts.cancel();
    prompts.sent(json!(2));
    assert_eq!(prompts.inserted(&json!(2), "m2"), None);
    running(&mut prompts);
    assert_eq!(
        idle(&mut prompts, "end_turn"),
        [stopped(1, "end_turn"), stopped(2, "end_turn")]
    );
    assert!(!prompts.is_working());
}

/// The cancelled prompt's own end can come before the agent answers it.
#[test]
fn a_cancelled_prompt_ends_when_its_message_joined_before_the_answer() {
    let mut prompts = Prompts::default();
    prompts.sent(json!(1));
    prompts.cancel();
    running(&mut prompts);
    prompts.joined("m1");
    assert!(idle(&mut prompts, "cancelled").is_empty());
    assert_eq!(
        prompts.inserted(&json!(1), "m1"),
        Some(stopped(1, "cancelled"))
    );
}

/// An old cancel says nothing about a later stop.
#[test]
fn a_cancel_that_refused_a_prompt_is_over() {
    let mut prompts = Prompts::default();
    prompts.sent(json!(1));
    prompts.cancel();
    let refused = json!({ "jsonrpc": "2.0", "id": 1, "error": { "code": -32800 } });
    assert_eq!(prompts.refused(refused), Some(stopped(1, "cancelled")));
    prompts.sent(json!(2));
    assert_eq!(prompts.inserted(&json!(2), "m2"), None);
    running(&mut prompts);
    assert_eq!(idle(&mut prompts, "cancelled"), [stopped(2, "cancelled")]);
}

#[test]
fn a_closed_session_ends_what_it_holds_once() {
    let mut prompts = at_work(1);
    prompts.sent(json!(2));
    assert_eq!(
        prompts.end_all(),
        [stopped(1, "cancelled"), stopped(2, "cancelled")]
    );
    let late = json!({ "jsonrpc": "2.0", "id": 2, "error": { "code": -32800 } });
    assert_eq!(prompts.refused(late), None);
}

/// Both messages joined and both works ended before the agent answered.
#[test]
fn a_prompt_sent_after_a_cancel_ends_when_its_answer_comes_last() {
    let mut prompts = Prompts::default();
    prompts.sent(json!(1));
    running(&mut prompts);
    prompts.joined("m1");
    prompts.cancel();
    prompts.sent(json!(2));
    prompts.joined("m2");
    assert!(idle(&mut prompts, "cancelled").is_empty());
    running(&mut prompts);
    assert!(idle(&mut prompts, "end_turn").is_empty());
    assert_eq!(
        prompts.inserted(&json!(1), "m1"),
        Some(stopped(1, "cancelled"))
    );
    assert_eq!(
        prompts.inserted(&json!(2), "m2"),
        Some(stopped(2, "end_turn"))
    );
}
