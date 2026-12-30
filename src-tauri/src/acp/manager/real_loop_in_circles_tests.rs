//! A turn that the host stops because the member does the same step again and
//! again, through the production driver.

use super::*;
use crate::acp::provider_errors::in_circles;

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_turn_that_went_in_circles_ends_with_its_own_reason() {
    let Some(mut h) = Harness::start().await else {
        return;
    };
    let stop = |turn: &str| {
        let (acp, turn) = (h.acp.clone(), turn.to_string());
        let (agent, session) = (h.agent_id.clone(), h.session_id.clone());
        async move { acp.stop_in_circles(&agent, session, turn, 7).await }
    };
    assert_eq!(stop("t1").await, Ok(false), "nothing runs");
    // The agent answers the stop with `cancelled`.
    let waiter = spawn_turn(&h, "hang", "t1").await;
    assert_eq!(stop("another").await, Ok(false));
    assert_eq!(stop("t1").await, Ok(true));
    let outcome = tokio::time::timeout(RUN_TIMEOUT, waiter)
        .await
        .expect("stopped turn resolves")
        .expect("turn task joined");
    assert_eq!(in_circles(&outcome.expect_err("no answer came")), Some(7));
    let events = h.events_through_terminator().await;
    let ends = terminators(&events);
    assert_eq!(ends.len(), 1);
    assert_eq!(ends[0]["stopReason"], "error");
    assert_eq!(ends[0]["error"]["providerCode"], "went_in_circles");
    assert_eq!(ends[0]["error"]["times"], 7);

    assert_eq!(h.run("ok", "t2").await, Ok(StopReason::EndTurn));
    h.finish().await;
}
