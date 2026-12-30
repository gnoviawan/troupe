#![allow(clippy::unwrap_used, clippy::expect_used)]
//! What a turn that the host stopped at the same step ends with.

use super::*;
use crate::acp::events::AcpErrorDetail;

#[test]
fn a_turn_that_went_in_circles_ends_so_unless_something_else_ended_it() {
    let circles = Err(AcpErrorDetail::went_in_circles(5));
    // Whatever an agent answers to the cancel.
    let answers = [
        Ok(StopReason::Cancelled),
        Ok(StopReason::EndTurn),
        Err(AcpErrorDetail::from("aborted".to_string())),
    ];
    for answer in answers {
        assert_eq!(in_circles_outcome(answer.clone(), Some(5)), circles);
        assert_eq!(in_circles_outcome(answer.clone(), None), answer);
    }
    let limit = Err(AcpErrorDetail::codex_plan_limit("rate_limited"));
    assert_eq!(in_circles_outcome(limit.clone(), Some(5)), limit);
    let went_away = Err(AcpErrorDetail {
        connection_closed: true,
        ..AcpErrorDetail::from("closed".to_string())
    });
    assert_eq!(in_circles_outcome(went_away.clone(), Some(5)), went_away);
}
