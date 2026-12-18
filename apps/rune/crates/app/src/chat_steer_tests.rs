//! The `steer_prompt` reply as the model's outcome, and the queue's Steer hint.

use model::acp::steer::SteerOutcome;
use serde_json::json;
use troupe_protocol::ws::WsError;

use crate::chat_steer::steer_outcome;

fn err(code: &str) -> WsError {
    WsError {
        code: code.into(),
        message: "nope".into(),
        details: None,
    }
}

#[test]
fn reply_maps_to_the_outcome() {
    assert_eq!(
        steer_outcome(Ok(Some(json!({ "outcome": "injected" })))),
        SteerOutcome::Injected
    );
    assert_eq!(
        steer_outcome(Ok(Some(
            json!({ "outcome": "promptRequired", "reason": "noRunningTurn" })
        ))),
        SteerOutcome::PromptRequired
    );
    assert_eq!(steer_outcome(Err(err("unsupported"))), SteerOutcome::Unavailable);
    assert_eq!(
        steer_outcome(Err(err("not_found"))),
        SteerOutcome::Failed { message: "nope".into() }
    );
    assert_eq!(steer_outcome(Err(err("outcome_unknown"))), SteerOutcome::Uncertain);
}

#[test]
fn steer_hint_says_whether_the_turn_keeps_running() {
    assert_eq!(ui::composer::queue::steer_hint(true), "Send this into the running turn");
    assert_eq!(
        ui::composer::queue::steer_hint(false),
        "Stop the turn and send this now"
    );
}
