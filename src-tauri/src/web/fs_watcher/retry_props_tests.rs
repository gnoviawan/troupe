//! Property for how long a failed file watch waits before it is tried again (#3012, P1.3av),
//! from 576a3bde2 (#2990): the delay lived inside one watcher run, and every client reconnect
//! started a fresh run at the shortest delay. On a repository past the OS watch limit that meant
//! a retry, and two log lines, on almost every reconnect. The delay is now kept per project.
//!
//! Each case runs random steps on two projects, on a paused clock: a watch fails (at the OS
//! limit or for another reason), a watch works again, and time passes. The clock often lands
//! exactly on the end of a wait, or on the end of the idle time that forgets it. The expected
//! delay comes from the project's run of failures so far:
//! - the OS limit waits 5 s, doubling to 10 minutes; any other failure waits 1 s, doubling to
//!   30 s;
//! - a run starts over, and is logged again, after a success, a failure of the other kind, or a
//!   wait that ended at least one longest delay ago;
//! - until the wait is over, a new watcher waits exactly what is left of it;
//! - the other project changes nothing.

use std::time::Duration;

use proptest::prelude::*;
use tokio::time::{advance, Instant};

use super::{FailureKind, RetryBook, RetryStep};

const PROJECTS: [&str; 2] = ["one", "two"];

#[derive(Clone, Copy, Debug)]
enum Gap {
    Ms(u64),
    /// To the end of the project's wait.
    WaitOver(usize),
    /// To the moment its run of failures is forgotten, or 1 ms before.
    Forgotten(usize, bool),
}

#[derive(Clone, Copy, Debug)]
enum Step {
    Fail(usize, FailureKind),
    Works(usize),
    Pass(Gap),
}

fn step() -> impl Strategy<Value = Step> {
    let project = || 0..PROJECTS.len();
    let kind = prop_oneof![3 => Just(FailureKind::WatchLimit), 2 => Just(FailureKind::Other)];
    let gap = prop_oneof![
        2 => (0u64..5_000).prop_map(Gap::Ms),
        1 => (0u64..1_500_000).prop_map(Gap::Ms),
        4 => project().prop_map(Gap::WaitOver),
        1 => (project(), any::<bool>()).prop_map(|(p, before)| Gap::Forgotten(p, before)),
    ];
    prop_oneof![
        6 => (project(), kind).prop_map(|(p, kind)| Step::Fail(p, kind)),
        1 => project().prop_map(Step::Works),
        5 => gap.prop_map(Step::Pass),
    ]
}

/// The first and the longest delay, in seconds.
fn delays(kind: FailureKind) -> (u64, u64) {
    match kind {
        FailureKind::WatchLimit => (5, 600),
        FailureKind::Other => (1, 30),
    }
}

/// A project's run of failures of one kind.
#[derive(Clone, Copy, Debug)]
struct Run {
    kind: FailureKind,
    failures: u32,
    /// When the last one's wait is over.
    over: Instant,
}

impl Run {
    fn forgotten(&self) -> Instant {
        self.over + Duration::from_secs(delays(self.kind).1)
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(256))]

    #[test]
    fn a_failed_watch_waits_as_its_run_of_failures_says(
        // Often the same failure over and over, waited out each time, up to its longest delay.
        steps in proptest::collection::vec(
            prop_oneof![
                4 => step().prop_map(|s| vec![s]),
                1 => (0..PROJECTS.len(), any::<bool>(), 2usize..11).prop_map(|(p, limit, times)| {
                    let kind = if limit { FailureKind::WatchLimit } else { FailureKind::Other };
                    [Step::Fail(p, kind), Step::Pass(Gap::WaitOver(p))].repeat(times)
                }),
            ],
            0..25,
        ).prop_map(|runs| runs.concat()),
    ) {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_time()
            .start_paused(true)
            .build()
            .expect("a runtime");
        runtime.block_on(async {
            let book = RetryBook::default();
            let mut runs: [Option<Run>; 2] = [None, None];
            for (i, step) in steps.iter().enumerate() {
                let now = Instant::now();
                match *step {
                    Step::Pass(gap) => {
                        let until = |at: Option<Instant>| {
                            at.map_or(Duration::ZERO, |at| at.saturating_duration_since(now))
                        };
                        advance(match gap {
                            Gap::Ms(ms) => Duration::from_millis(ms),
                            Gap::WaitOver(p) => until(runs[p].map(|r| r.over)),
                            Gap::Forgotten(p, before) => until(runs[p].map(|r| r.forgotten()))
                                .saturating_sub(Duration::from_millis(before.into())),
                        })
                        .await;
                    }
                    Step::Works(p) => {
                        let failing = runs[p].take().map(|r| r.kind);
                        prop_assert_eq!(book.clear(PROJECTS[p]), failing, "step {}", i);
                    }
                    Step::Fail(p, kind) => {
                        let before = runs[p].filter(|r| r.kind == kind && now < r.forgotten());
                        let failures = before.map_or(1, |r| r.failures + 1);
                        let (first, longest) = delays(kind);
                        let delay = (first * 2u64.pow((failures - 1).min(20))).min(longest);
                        let delay = Duration::from_secs(delay);
                        let want = RetryStep { delay, changed: before.is_none() };
                        prop_assert_eq!(
                            book.failed(PROJECTS[p], kind), want, "step {} of {:?}", i, steps
                        );
                        runs[p] = Some(Run { kind, failures, over: now + delay });
                    }
                }
                let now = Instant::now();
                for (project, run) in PROJECTS.iter().zip(&runs) {
                    let left = run.map(|r| r.over.saturating_duration_since(now));
                    prop_assert_eq!(
                        book.remaining(project),
                        left.filter(|left| !left.is_zero()),
                        "{} after step {} of {:?}", project, i, steps
                    );
                }
            }
            Ok(())
        })?;
    }
}
