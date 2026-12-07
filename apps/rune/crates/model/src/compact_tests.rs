use super::*;

fn signals(connected: bool, active_turn: bool, compaction: Option<Compaction>, usage: Option<f64>) -> CompactSignals {
    CompactSignals { connected, active_turn, compaction, usage_updated_at: usage }
}

fn idle() -> CompactSignals {
    signals(true, false, None, Some(1.0))
}

#[test]
fn a_request_is_pending_until_its_turn_ran_and_ended() {
    let mut r = CompactRequest::default();
    r.tick(0.0, idle());
    assert!(r.request(0.0, idle()));
    assert!(!r.request(0.1, idle()), "a second press while pending sends nothing");
    r.tick(0.2, idle());
    assert_eq!(r.phase(), CompactPhase::Pending, "no activity yet");
    r.tick(0.3, signals(true, true, None, Some(1.0)));
    assert_eq!(r.phase(), CompactPhase::Pending, "the turn runs");
    r.tick(0.4, signals(true, false, None, Some(2.0)));
    assert_eq!(r.phase(), CompactPhase::Idle, "the turn ended: done");
}

#[test]
fn a_disconnect_resets_a_pending_request() {
    let mut r = CompactRequest::default();
    r.request(0.0, idle());
    r.tick(0.1, signals(false, false, None, Some(1.0)));
    assert_eq!(r.phase(), CompactPhase::Idle);
}

#[test]
fn a_failed_compaction_marker_fails_until_the_next_usage_report() {
    let mut r = CompactRequest::default();
    r.request(0.0, idle());
    r.tick(0.1, signals(true, false, Some(Compaction::Failed), Some(1.0)));
    assert_eq!(r.phase(), CompactPhase::Failed);
    r.tick(0.2, signals(true, false, None, Some(1.0)));
    assert_eq!(r.phase(), CompactPhase::Failed, "the same report keeps the error");
    r.tick(0.3, signals(true, false, None, Some(2.0)));
    assert_eq!(r.phase(), CompactPhase::Idle, "a fresh report clears it");
}

#[test]
fn a_request_that_never_settles_fails_after_the_timeout_and_the_clock_waits_while_compacting() {
    let mut r = CompactRequest::default();
    r.request(0.0, idle());
    assert_eq!(r.tick(1.0, idle()), Some(COMPACT_TIMEOUT_S), "the clock runs from the press");
    assert_eq!(r.tick(30.0, signals(true, false, Some(Compaction::Started), Some(1.0))), None, "it waits while compacting");
    assert_eq!(r.tick(50.0, signals(true, true, None, Some(1.0))), Some(50.0 + COMPACT_TIMEOUT_S), "it starts again after");
    r.tick(100.0, signals(true, true, None, Some(1.0)));
    assert_eq!(r.phase(), CompactPhase::Pending);
    r.tick(110.0, signals(true, true, None, Some(1.0)));
    assert_eq!(r.phase(), CompactPhase::Failed);
    assert_eq!(r.state.failed_at_usage, Some(1.0));
}

#[test]
fn a_failed_marker_showing_at_the_press_is_not_this_requests_outcome() {
    let failed = signals(true, false, Some(Compaction::Failed), Some(1.0));
    let mut r = CompactRequest::default();
    r.tick(0.0, failed);
    assert!(r.request(1.0, failed));
    r.tick(1.1, failed);
    assert_eq!(r.phase(), CompactPhase::Pending, "the old marker is not read as a failure");
    r.tick(1.2, signals(true, true, None, Some(1.0)));
    r.tick(1.3, signals(true, false, None, Some(2.0)));
    assert_eq!(r.phase(), CompactPhase::Idle, "the turn ran and ended: done");
}

#[test]
fn a_press_before_any_tick_takes_its_signals_as_the_baseline() {
    let failed = signals(true, false, Some(Compaction::Failed), Some(1.0));
    let mut r = CompactRequest::default();
    assert!(r.request(0.0, failed));
    r.tick(0.1, failed);
    assert_eq!(r.phase(), CompactPhase::Pending);
    r.tick(0.2, signals(true, false, Some(Compaction::Failed), Some(3.0)));
    assert_eq!(r.phase(), CompactPhase::Failed, "a fresh failure after the press fails it");
}
