//! Model-based property test for a prompt turn's deadlines (#3012, P1.3aj), from 6ec7f80fa
//! (#520): a single total timeout ended long turns that were still working. A turn now ends
//! on completion, a user cancel, an idle deadline that agent activity resets, or a hard cap,
//! and a timeout cancels the turn and waits `CANCEL_GRACE` for the agent to wind down.
//!
//! On a paused tokio clock, each case generates a prompt that completes at some time with
//! `EndTurn` or `Cancelled` (or never), agent activity pings, a user cancel (or none), and an
//! optional idle limit and hard cap; sometimes the prompt answers inside the grace after a
//! cancel. Events sit on distinct sub-second offsets so no two land on the same instant, and a
//! turn still running an hour in (instant on the paused clock) reads as hung. The outcome, the
//! cancel-hook count and the exact end time must match a model of the documented rules:
//! - the earliest of completion, cancel, activity and deadline acts;
//! - activity moves the idle deadline;
//! - a cancel returns what the prompt answers within the grace, else `Cancelled`;
//! - a deadline calls the cancel hook once and returns a typed idle or hard timeout, unless the
//!   prompt answers within the grace with anything but `Cancelled`.

use std::cell::Cell;
use std::collections::BTreeSet;
use std::time::Duration;

use agent_client_protocol::schema::v1::StopReason;
use proptest::prelude::*;
use tokio::sync::{oneshot, watch};

use super::timeouts::race_turn;
use super::CANCEL_GRACE;

/// Event times in ms. Completion, cancel and activity sit on whole seconds plus 100, 200 and
/// 300 ms; idle limits end in 500 ms and hard caps in 250 ms, so a deadline (or a grace window
/// after it) never coincides with an event.
const COMPLETE_AT: u64 = 100;
const CANCEL_AT: u64 = 200;
const ACTIVITY_AT: u64 = 300;

#[derive(Clone, Debug)]
struct Case {
    complete: Option<(u64, bool)>,
    cancel: Option<u64>,
    activity: BTreeSet<u64>,
    idle: Option<u64>,
    hard: Option<u64>,
}

fn case() -> impl Strategy<Value = Case> {
    (
        proptest::option::weighted(0.7, (0u64..60, any::<bool>())),
        proptest::option::weighted(0.3, 1u64..60),
        // Sometimes the prompt answers 1 to 4 s after the cancel, inside the grace.
        proptest::option::weighted(0.3, 1u64..5),
        proptest::collection::btree_set(1u64..60, 0..12),
        proptest::option::weighted(0.6, 2u64..15),
        proptest::option::weighted(0.6, 5u64..50),
    )
        .prop_map(|(complete, cancel, after_cancel, activity, idle, hard)| {
            let complete = match (cancel, after_cancel, complete) {
                (Some(k), Some(d), Some((_, cancelled))) => Some((k + d, cancelled)),
                _ => complete,
            };
            Case {
                complete: complete.map(|(s, cancelled)| (s * 1000 + COMPLETE_AT, cancelled)),
                cancel: cancel.map(|s| s * 1000 + CANCEL_AT),
                activity: activity
                    .into_iter()
                    .map(|s| s * 1000 + ACTIVITY_AT)
                    .collect(),
                idle: idle.map(|s| s * 1000 + 500),
                hard: hard.map(|s| s * 1000 + 250),
            }
        })
}

#[derive(Clone, Debug, PartialEq)]
enum Outcome {
    Stopped(StopReason),
    IdleTimeout,
    HardTimeout,
    /// Still running long after every event and deadline: a turn the model says ends.
    Hung,
}

fn answer(cancelled: bool) -> StopReason {
    if cancelled {
        StopReason::Cancelled
    } else {
        StopReason::EndTurn
    }
}

/// What a turn did: how it ended, how often it called the cancel hook, and when it ended (ms
/// after the start; `None` while it is still running).
type Observed = (Outcome, u32, Option<u64>);

/// The documented rules, stepped event by event. A turn nothing would end is `Hung`.
fn model(case: &Case) -> Observed {
    let grace = CANCEL_GRACE.as_millis() as u64;
    let mut idle_deadline = case.idle;
    let mut activity = case.activity.iter().copied().peekable();
    loop {
        let deadline = match (idle_deadline, case.hard) {
            (Some(i), Some(h)) => Some(i.min(h)),
            (i, h) => i.or(h),
        };
        let complete = case.complete.map(|(at, _)| at);
        let next_activity = activity.peek().copied().filter(|_| deadline.is_some());
        let Some(earliest) = [complete, case.cancel, next_activity, deadline]
            .into_iter()
            .flatten()
            .min()
        else {
            return (Outcome::Hung, 0, None);
        };
        // The prompt's answer, when it arrives within the grace after `earliest`.
        let answered = case.complete.filter(|(at, _)| *at <= earliest + grace);
        if complete == Some(earliest) {
            let (at, cancelled) = case.complete.expect("a completion");
            return (Outcome::Stopped(answer(cancelled)), 0, Some(at));
        }
        if case.cancel == Some(earliest) {
            return match answered {
                Some((at, cancelled)) => (Outcome::Stopped(answer(cancelled)), 0, Some(at)),
                None => (
                    Outcome::Stopped(StopReason::Cancelled),
                    0,
                    Some(earliest + grace),
                ),
            };
        }
        if next_activity == Some(earliest) {
            activity.next();
            idle_deadline = case.idle.map(|idle| earliest + idle);
            continue;
        }
        let timeout = if idle_deadline == Some(earliest) {
            Outcome::IdleTimeout
        } else {
            Outcome::HardTimeout
        };
        return match answered {
            Some((at, false)) => (Outcome::Stopped(StopReason::EndTurn), 1, Some(at)),
            Some((at, true)) => (timeout, 1, Some(at)),
            None => (timeout, 1, Some(earliest + grace)),
        };
    }
}

/// Run `race_turn` on a paused clock and report what it did.
fn run(case: &Case) -> Observed {
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_time()
        .start_paused(true)
        .build()
        .expect("a runtime");
    rt.block_on(async {
        let start = tokio::time::Instant::now();
        let at = move |ms: u64| start + Duration::from_millis(ms);
        let (cancel_tx, cancel_rx) = oneshot::channel();
        let (activity_tx, mut activity_rx) = watch::channel(());
        if let Some(ms) = case.cancel {
            tokio::spawn(async move {
                tokio::time::sleep_until(at(ms)).await;
                let _ = cancel_tx.send(());
            });
        } else {
            std::mem::forget(cancel_tx);
        }
        let pings: Vec<u64> = case.activity.iter().copied().collect();
        tokio::spawn(async move {
            for ms in pings {
                tokio::time::sleep_until(at(ms)).await;
                let _ = activity_tx.send(());
            }
            std::future::pending::<()>().await;
        });
        let complete = case.complete;
        let prompt = async move {
            match complete {
                Some((ms, cancelled)) => {
                    tokio::time::sleep_until(at(ms)).await;
                    Ok::<StopReason, String>(answer(cancelled))
                }
                None => std::future::pending().await,
            }
        };
        let cancels = Cell::new(0u32);
        let idle = case.idle.map(Duration::from_millis);
        let hard = case.hard.map(Duration::from_millis);
        // Far past every event and deadline; instant on the paused clock.
        let limit = Duration::from_secs(3600);
        let turn = race_turn(
            prompt,
            cancel_rx,
            &mut activity_rx,
            || cancels.set(cancels.get() + 1),
            idle,
            hard,
        );
        let Ok(result) = tokio::time::timeout(limit, turn).await else {
            return (Outcome::Hung, cancels.get(), None);
        };
        let ended = (tokio::time::Instant::now() - start).as_millis() as u64;
        let outcome = match result {
            Ok(reason) => Outcome::Stopped(reason),
            Err(message) if message.starts_with("turn idle timeout") => Outcome::IdleTimeout,
            Err(message) if message.starts_with("turn hard timeout") => Outcome::HardTimeout,
            Err(message) => panic!("an unexpected error: {message}"),
        };
        (outcome, cancels.get(), Some(ended))
    })
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(512))]

    #[test]
    fn a_turn_ends_as_its_deadlines_and_events_dictate(case in case()) {
        prop_assert_eq!(run(&case), model(&case), "{:?}", case);
    }
}
