//! A model of the command receipt ledger (#3012, P1.3p), around bddb5f3a8 (#1236): a write
//! that outlives its deadline keeps running under the ledger, and a same-id resend gets the
//! real outcome instead of running again.
//!
//! A run is a random sequence of first sights and resends of six command ids (two request
//! fingerprints each), completions, dropped and released guards, and clock advances, on a
//! ledger with small bounds. The oracle is a model of the documented rules:
//!
//! * an id is recorded in progress before it runs, and only an id the ledger does not hold
//!   runs (`Fresh`); a resend of a different request is a conflict;
//! * a resend gets the recorded outcome while it is kept, `Unknown` once only the bare id is
//!   left or the guard was dropped, and waits while the first run is in flight;
//! * a released guard gives the id back; settling or releasing wakes the waiting resends;
//! * an outcome is kept for the retention window and bare ids five windows past their
//!   downgrade; both stores are bounded, the oldest going first. Aging runs when a command
//!   begins or settles, as in the ledger.

use std::collections::{HashMap, VecDeque};
use std::sync::Arc;
use std::time::Duration;

use proptest::prelude::*;
use serde_json::json;
use tokio::sync::watch;

use super::test_clock::ManualClock;
use super::{class_of, Begin, CommandGuard, CommandLedger, Fingerprint, LedgerClock, Settled};

const IDS: usize = 6;
const RETENTION: Duration = Duration::from_secs(10);
const MAX_OUTCOMES: usize = 3;
const MAX_BARE: usize = 4;

#[derive(Clone, Debug)]
enum Op {
    /// A first sight or a resend of id `0` with request `1`.
    Begin(usize, usize),
    /// The run of an id finishes, accepted (`true`) or rejected.
    Complete(usize, bool),
    /// The run's guard is dropped without an outcome (a panic or a cancelled handler).
    Drop(usize),
    /// The run had no effect and gives the id back.
    Release(usize),
    Advance(u64),
}

fn op() -> impl Strategy<Value = Op> {
    prop_oneof![
        6 => (0..IDS, 0..2usize).prop_map(|(id, fp)| Op::Begin(id, fp)),
        3 => (0..IDS, any::<bool>()).prop_map(|(id, ok)| Op::Complete(id, ok)),
        1 => (0..IDS).prop_map(Op::Drop),
        1 => (0..IDS).prop_map(Op::Release),
        3 => prop_oneof![Just(0u64), 1u64..12, Just(10), Just(50), 40u64..70].prop_map(Op::Advance),
    ]
}

#[derive(Clone, Debug, PartialEq)]
enum State {
    InProgress,
    Done(Settled),
    Unknown,
    Bare,
}

#[derive(Default)]
struct Model {
    entries: HashMap<usize, (usize, State)>,
    outcomes: VecDeque<(Duration, usize)>,
    bare: VecDeque<(Duration, usize)>,
}

impl Model {
    fn downgrade_oldest(&mut self, now: Duration) {
        if let Some((_, id)) = self.outcomes.pop_front() {
            if let Some(entry) = self.entries.get_mut(&id) {
                entry.1 = State::Bare;
                self.bare.push_back((now, id));
            }
        }
    }

    fn forget_oldest_bare(&mut self) {
        if let Some((_, id)) = self.bare.pop_front() {
            self.entries.remove(&id);
        }
    }

    fn age(&mut self, now: Duration) {
        while self
            .outcomes
            .front()
            .is_some_and(|(at, _)| now - *at >= RETENTION)
        {
            self.downgrade_oldest(now);
        }
        while self.outcomes.len() > MAX_OUTCOMES {
            self.downgrade_oldest(now);
        }
        while self
            .bare
            .front()
            .is_some_and(|(at, _)| now - *at >= RETENTION * 5)
        {
            self.forget_oldest_bare();
        }
        while self.bare.len() > MAX_BARE {
            self.forget_oldest_bare();
        }
    }

    fn settle(&mut self, id: usize, state: State, now: Duration) {
        if let Some(entry) = self.entries.get_mut(&id) {
            if entry.1 == State::InProgress {
                entry.1 = state;
                self.outcomes.push_back((now, id));
                self.age(now);
            }
        }
    }

    fn counts(&self) -> (usize, usize, usize) {
        let in_progress = self
            .entries
            .values()
            .filter(|(_, s)| *s == State::InProgress)
            .count();
        (in_progress, self.outcomes.len(), self.bare.len())
    }
}

fn fingerprint(request: usize) -> Fingerprint {
    Fingerprint::of(
        "close_session",
        &json!({ "sessionId": format!("s{request}") }),
    )
}

fn outcome(id: usize, accepted: bool, run: usize) -> Settled {
    if accepted {
        Settled::Accepted {
            payload: Some(json!({ "id": id, "run": run })),
            visible_at: Some(run as u64),
        }
    } else {
        Settled::Rejected {
            code: "CLOSE_FAILED".into(),
            message: format!("run {run} of {id}"),
        }
    }
}

/// What a `begin` answered, without its guard or receiver.
#[derive(Debug, PartialEq)]
enum Answer {
    Fresh,
    InFlight,
    Settled(Settled),
    Unknown,
    Conflict,
}

proptest! {
    #[test]
    fn the_ledger_follows_its_model(ops in proptest::collection::vec(op(), 1..80)) {
        let clock = Arc::new(ManualClock::default());
        let ledger = Arc::new(CommandLedger::with_clock(RETENTION, clock.clone()).with_limits(MAX_OUTCOMES, MAX_BARE));
        let class = class_of("close_session").expect("a ledgered class").1;
        prop_assert!(class.stores_payload(), "the replayed outcome is the recorded one");
        let mut model = Model::default();
        // The live run of each id: its number and guard. A waiter remembers the run it waits on.
        let mut guards: HashMap<usize, (usize, CommandGuard)> = HashMap::new();
        let mut waiting: Vec<(usize, usize, watch::Receiver<()>)> = Vec::new();
        let mut runs = 0usize;

        for op in ops {
            let now = clock.now();
            match &op {
                Op::Begin(id, request) => {
                    model.age(now);
                    let expected = match model.entries.get(id) {
                        Some((fp, _)) if fp != request => Answer::Conflict,
                        Some((_, State::InProgress)) => Answer::InFlight,
                        Some((_, State::Done(settled))) => Answer::Settled(settled.clone()),
                        Some((_, State::Unknown | State::Bare)) => Answer::Unknown,
                        None => Answer::Fresh,
                    };
                    let answer = match ledger.begin(&format!("cmd-{id}"), fingerprint(*request)) {
                        Begin::Fresh(guard) => {
                            runs += 1;
                            prop_assert!(guards.insert(*id, (runs, guard)).is_none(), "two runs of cmd-{}", id);
                            Answer::Fresh
                        }
                        Begin::InFlight(receiver) => {
                            let run = guards.get(id).map_or(0, |(run, _)| *run);
                            waiting.push((*id, run, receiver));
                            Answer::InFlight
                        }
                        Begin::Settled(settled) => Answer::Settled(settled),
                        Begin::Unknown => Answer::Unknown,
                        Begin::Conflict => Answer::Conflict,
                    };
                    if answer == Answer::Fresh {
                        model.entries.insert(*id, (*request, State::InProgress));
                    }
                    prop_assert_eq!(answer, expected, "{:?} at {:?}", op, now);
                }
                Op::Complete(id, accepted) => {
                    if let Some((run, guard)) = guards.remove(id) {
                        let settled = outcome(*id, *accepted, run);
                        guard.complete(&settled, class);
                        model.settle(*id, State::Done(settled), now);
                    }
                }
                Op::Drop(id) => {
                    if let Some((_, guard)) = guards.remove(id) {
                        drop(guard);
                        model.settle(*id, State::Unknown, now);
                    }
                }
                Op::Release(id) => {
                    if let Some((_, guard)) = guards.remove(id) {
                        guard.release();
                        if model.entries.get(id).is_some_and(|(_, s)| *s == State::InProgress) {
                            model.entries.remove(id);
                        }
                    }
                }
                Op::Advance(secs) => clock.advance(Duration::from_secs(*secs)),
            }
            prop_assert_eq!(ledger.counts(), model.counts(), "after {:?}", op);
            // A resend waits exactly while the run it found in flight is still running.
            let running = |id: &usize, run: &usize| guards.get(id).is_some_and(|(live, _)| live == run);
            for (id, run, receiver) in &waiting {
                prop_assert_eq!(receiver.has_changed().is_err(), !running(id, run), "cmd-{} waiter of run {} after {:?}", id, run, op);
            }
            waiting.retain(|(id, run, _)| running(id, run));
        }
    }
}
