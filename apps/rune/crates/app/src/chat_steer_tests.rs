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

/// A steer whose reply the replaced link took with it is settled as a lost reply (held as
/// outcome-uncertain), not left out forever with the queue's flush suppressed.
#[test]
fn a_replaced_link_settles_the_steer_it_took_with_it() {
    let mut s = crate::tests::connected();
    s.session.host = Some(crate::host::Host::quiet());
    let session: model::acp::types::Session = serde_json::from_value(json!({
        "id": "c1", "agentId": "agent-1", "cwd": "/w", "status": "active", "activeTurn": true, "openTurnId": "turn:t1"
    }))
    .expect("a session");
    let acp = &mut s.session.chat.acp;
    acp.sessions.insert("c1".into(), session);
    let item = json!({ "id": "q1", "blocks": [{ "type": "text", "text": "use staging" }], "createdAt": 1 });
    acp.book.steers.insert("c1".into(), vec![item.clone()]);
    acp.suppress_queue_flush.insert("c1".into(), json!(true));
    s.steer_prompt("agent-1".into(), "c1".into(), vec![json!({ "type": "text", "text": "use staging" })], "q1".into());
    assert!(s.session.sync.pending.values().any(|p| matches!(p, crate::sync::Pending::Steer(..))));

    s.connect(crate::host::Host::quiet());

    let acp = &s.session.chat.acp;
    assert!(acp.book.steers.is_empty(), "nothing waits on the old link");
    assert_eq!(acp.book.parked_steers.get("c1"), Some(&vec![item]), "held until its turn ends");
    assert!(!acp.suppress_queue_flush.contains_key("c1"), "the queue runs again");
    assert!(!s.session.sync.pending.values().any(|p| matches!(p, crate::sync::Pending::Steer(..))));
}

/// Reads the replaced link took are asked again by the new link's boot, not failed.
#[test]
fn a_replaced_link_leaves_its_reads_to_the_new_boot() {
    let mut s = crate::tests::connected();
    s.session.host = Some(crate::host::Host::quiet());
    let before = s.session.sync.pending.len();
    assert!(before > 0, "the boot reads are out");
    s.connect(crate::host::Host::quiet());
    assert!(s.session.sync.pending.len() >= before, "no read was settled as failed");
}
