//! Properties for the Compact button's request (#3012, P1.3d), from f152fe8b7 (#2779): it is
//! pending from the press until the agent's turn ran and ended, failed when the agent reports
//! a failed compaction or nothing settles within 60 seconds, and it never sticks.
//!
//! Each property runs a random sequence of presses and frame ticks over changing chat signals
//! through [`CompactRequest`], and checks a rule after every step.

use proptest::prelude::*;
use proptest::sample::select;

use super::{CompactPhase, CompactRequest, CompactSignals};
use crate::acp::types::Compaction;

/// The timeout, in seconds (`COMPACT_TIMEOUT_MS` is 60,000).
const TIMEOUT: f64 = 60.0;

fn signals() -> impl Strategy<Value = CompactSignals> {
    (
        prop_oneof![9 => Just(true), 1 => Just(false)],
        any::<bool>(),
        select(&[None, Some(Compaction::Started), Some(Compaction::Failed)][..]),
        select(&[None, Some(1.0), Some(2.0)][..]),
    )
        .prop_map(
            |(connected, active_turn, compaction, usage_updated_at)| CompactSignals {
                connected,
                active_turn,
                compaction,
                usage_updated_at,
            },
        )
}

#[derive(Clone, Copy, Debug)]
enum Step {
    Press(CompactSignals),
    /// Time passes (seconds), then a frame ticks with these signals.
    Tick(f64, CompactSignals),
}

/// Signals the button can be pressed in: both clients disable Compact while the chat is
/// disconnected or a turn runs (`compactDisabled`, the Rune card's and sheet's `blocked`).
fn pressable() -> impl Strategy<Value = CompactSignals> {
    signals().prop_map(|s| CompactSignals {
        connected: true,
        active_turn: false,
        ..s
    })
}

fn step() -> impl Strategy<Value = Step> {
    prop_oneof![
        1 => pressable().prop_map(Step::Press),
        4 => (select(&[0.0, 1.0, 30.0, 59.0, 61.0][..]), signals()).prop_map(|(dt, s)| Step::Tick(dt, s)),
    ]
}

/// What the run has seen since the last press that started a request.
#[derive(Default)]
struct Since {
    pressed_at: Option<f64>,
    /// The signals at the press.
    baseline: Option<CompactSignals>,
    /// A tick showed a turn or a running compaction.
    activity: bool,
    /// A tick showed a running compaction (the clock waits then).
    compacting: bool,
    /// A tick brought signals other than the press's.
    changed: bool,
    /// The reducer saw the agent busy: on a tick whose signals changed from the last it saw.
    reducer_activity: bool,
}

proptest! {
    /// After every step: a press while pending sends nothing; a disconnect clears the request;
    /// a request that never saw compaction running gives up within 60 seconds of the press;
    /// it ends as done only after it saw the agent busy; and it fails only on a timeout or on
    /// signals that changed after the press (a marker showing at the press is not its outcome).
    #[test]
    fn the_request_follows_its_rules_after_every_step(steps in proptest::collection::vec(step(), 1..24)) {
        let mut request = CompactRequest::default();
        let mut now = 0.0;
        let mut since = Since::default();
        // The signals the reducer saw last: it runs only on a change from them.
        let mut last: Option<CompactSignals> = None;
        for (n, step) in steps.iter().enumerate() {
            let before = request.phase();
            match *step {
                Step::Press(signals) => {
                    let sent = request.request(now, signals);
                    prop_assert_eq!(sent, before != CompactPhase::Pending, "step {}", n);
                    if sent {
                        last = Some(signals);
                        since = Since { pressed_at: Some(now), baseline: Some(signals), ..Since::default() };
                        prop_assert_eq!(request.phase(), CompactPhase::Pending);
                    }
                }
                Step::Tick(dt, signals) => {
                    now += dt;
                    let timed_out_before_tick = request.phase() == CompactPhase::Pending
                        && !since.compacting
                        && since.pressed_at.is_some_and(|at| now - at >= TIMEOUT);
                    let reduced = last != Some(signals);
                    last = Some(signals);
                    request.tick(now, signals);
                    let after = request.phase();
                    let busy_now = signals.active_turn || signals.compaction == Some(Compaction::Started);
                    if before == CompactPhase::Pending && reduced && since.reducer_activity && signals.connected && !busy_now && signals.compaction != Some(Compaction::Failed) {
                        prop_assert_eq!(after, CompactPhase::Idle, "the turn ran and ended, step {} of {:?}", n, steps);
                    }
                    if before == CompactPhase::Pending && Some(signals) != since.baseline {
                        since.changed = true;
                    }
                    if !signals.connected {
                        prop_assert_eq!(after, CompactPhase::Idle, "a disconnect clears it, step {} of {:?}", n, steps);
                    }
                    if after == CompactPhase::Pending && !since.compacting && signals.compaction != Some(Compaction::Started) {
                        let at = since.pressed_at.expect("pending after a press");
                        prop_assert!(now - at < TIMEOUT, "still pending {}s after the press, step {} of {:?}", now - at, n, steps);
                    }
                    if before == CompactPhase::Pending && after == CompactPhase::Idle && signals.connected {
                        let busy_now = signals.active_turn || signals.compaction == Some(Compaction::Started);
                        prop_assert!(since.activity && !busy_now, "done without activity, step {} of {:?}", n, steps);
                    }
                    if before == CompactPhase::Pending && after == CompactPhase::Failed {
                        prop_assert!(timed_out_before_tick || since.changed, "failed on the press's own signals, step {} of {:?}", n, steps);
                    }
                    if before == CompactPhase::Pending {
                        since.activity |= signals.active_turn || signals.compaction == Some(Compaction::Started);
                        since.compacting |= signals.compaction == Some(Compaction::Started);
                        since.reducer_activity |= reduced && busy_now && request.phase() == CompactPhase::Pending;
                    }
                }
            }
        }
    }

    /// A failed request shows its error until the next usage report (or a disconnect).
    #[test]
    fn a_failure_clears_on_the_next_usage_report(
        press in pressable(),
        usage in select(&[None, Some(1.0)][..]),
        next in select(&[Some(2.0), Some(3.0)][..]),
    ) {
        let mut request = CompactRequest::default();
        request.request(0.0, CompactSignals { connected: true, ..press });
        let quiet = CompactSignals { connected: true, active_turn: false, compaction: None, usage_updated_at: usage };
        request.tick(TIMEOUT + 1.0, quiet);
        prop_assert_eq!(request.phase(), CompactPhase::Failed);
        request.tick(TIMEOUT + 2.0, quiet);
        prop_assert_eq!(request.phase(), CompactPhase::Failed, "the same report keeps the error");
        request.tick(TIMEOUT + 3.0, CompactSignals { usage_updated_at: next, ..quiet });
        prop_assert_eq!(request.phase(), CompactPhase::Idle);
    }
}
