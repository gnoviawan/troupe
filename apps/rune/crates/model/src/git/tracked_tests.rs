//! `refreshTracked` (`git-status-store.test.ts`'s `refreshTracked` block).

use serde_json::{Value, json};

use super::*;

/// A store with the host's calls held open until each is answered.
struct Pool {
    state: State,
    open: Vec<(TaskId, Call)>,
    /// The `getStatus` calls made, in order, and the most open at once.
    status_calls: Vec<String>,
    peak: usize,
    logs: Vec<String>,
    timers: Vec<(TaskId, f64)>,
    now: f64,
}

impl Pool {
    fn new(keys: &[&str]) -> Pool {
        let mut state = State::default();
        for key in keys {
            state.paths.insert((*key).to_owned(), (*key).to_owned());
        }
        Pool { state, open: Vec::new(), status_calls: Vec::new(), peak: 0, logs: Vec::new(), timers: Vec::new(), now: 0.0 }
    }

    fn apply(&mut self, step: Step) {
        for effect in step.effects {
            match effect {
                Effect::Call { task, call } => {
                    if let Call::Status { cwd } = &call {
                        self.status_calls.push(cwd.clone());
                    }
                    self.open.push((task, call));
                }
                Effect::Log { message, .. } => self.logs.push(message),
                Effect::ScheduleTrackedTimeout { task, at } => self.timers.push((task, at)),
                _ => {}
            }
        }
        let open_status = self.open.iter().filter(|(_, call)| matches!(call, Call::Status { .. })).count();
        self.peak = self.peak.max(open_status);
    }

    fn start(&mut self) {
        let step = step(&mut self.state, Event::RefreshTracked, self.now);
        self.apply(step);
    }

    fn answer(call: &Call) -> Value {
        match call {
            Call::Status { .. } => json!([]),
            Call::CommitContext { .. } => {
                json!({ "branch": "main", "hasUpstream": false, "ahead": 0, "behind": 0, "stagedCount": 0, "hasHead": false, "lastSubject": "", "lastBody": "" })
            }
            Call::DiffStat { .. } => json!({ "added": 0, "removed": 0 }),
            _ => Value::Null,
        }
    }

    fn reply(&mut self, task: TaskId) {
        let at = self.open.iter().position(|(t, _)| *t == task).expect("an open call");
        let (_, call) = self.open.remove(at);
        let step = step(&mut self.state, Event::Reply(task, Ok(Pool::answer(&call))), self.now);
        self.apply(step);
    }

    /// Answers every open call, oldest first, until none is left.
    fn drain(&mut self) {
        while let Some((task, _)) = self.open.first().cloned() {
            self.reply(task);
        }
    }

    /// The tasks of the open status calls.
    fn status_tasks(&self) -> Vec<TaskId> {
        self.open.iter().filter(|(_, call)| matches!(call, Call::Status { .. })).map(|(task, _)| *task).collect()
    }
}

#[test]
fn every_tracked_key_refreshes_its_status_and_context() {
    let mut pool = Pool::new(&["/a", "/b"]);
    pool.start();
    pool.drain();
    assert_eq!(pool.status_calls, ["/a", "/b"]);
    assert_eq!(pool.state.branch("/a"), Some("main"));
    assert_eq!(pool.state.branch("/b"), Some("main"));
}

#[test]
fn a_diff_stat_is_read_for_a_watched_key_only() {
    let mut pool = Pool::new(&["/a", "/b"]);
    let watch = step(&mut pool.state, Event::WatchDiffStat("/a".into()), 0.0);
    pool.apply(watch);
    pool.start();
    let stats: Vec<&Call> = pool.open.iter().map(|(_, call)| call).filter(|call| matches!(call, Call::DiffStat { .. })).collect();
    assert_eq!(stats, [&Call::DiffStat { cwd: "/a".into() }]);
}

#[test]
fn the_pool_keeps_three_keys_in_flight_and_reads_every_one() {
    let keys: Vec<String> = (0..20).map(|i| format!("/k{i:02}")).collect();
    let refs: Vec<&str> = keys.iter().map(String::as_str).collect();
    let mut pool = Pool::new(&refs);
    pool.start();
    assert_eq!(pool.status_tasks().len(), TRACKED_REFRESH_CONCURRENCY, "only a pool's worth start at once");
    pool.drain();
    assert_eq!(pool.peak, TRACKED_REFRESH_CONCURRENCY);
    let mut seen = pool.status_calls.clone();
    seen.sort();
    assert_eq!(seen, keys);
}

#[test]
fn overlapping_calls_share_the_running_refresh_and_one_trailing_run() {
    let mut pool = Pool::new(&["/a", "/b"]);
    pool.start();
    for _ in 0..3 {
        pool.start();
    }
    assert_eq!(pool.status_calls, ["/a", "/b"], "no second fan-out while the first run is in flight");
    pool.drain();
    assert_eq!(pool.status_calls, ["/a", "/b", "/a", "/b"], "one trailing run, not three");
    assert!(pool.state.book.tracked.run.is_none(), "the trailing run ended");
}

#[test]
fn a_trailing_run_picks_up_a_key_tracked_meanwhile() {
    let mut pool = Pool::new(&["/a", "/b"]);
    pool.start();
    pool.state.paths.insert("/c".into(), "/c".into());
    pool.start();
    pool.drain();
    assert_eq!(pool.status_calls, ["/a", "/b", "/a", "/b", "/c"]);
}

#[test]
fn a_run_with_nothing_tracked_ends_at_once_and_the_next_call_starts_a_new_one() {
    let mut pool = Pool::new(&[]);
    pool.start();
    assert!(pool.state.book.tracked.run.is_none());
    pool.state.paths.insert("/a".into(), "/a".into());
    pool.start();
    pool.drain();
    assert_eq!(pool.status_calls, ["/a"]);
}

#[test]
fn a_stuck_key_frees_its_slot_after_60_s_is_skipped_once_and_clears_when_it_settles() {
    let keys: Vec<String> = (0..4).map(|i| format!("/k{i}")).collect();
    let refs: Vec<&str> = keys.iter().map(String::as_str).collect();
    let mut pool = Pool::new(&refs);
    pool.start();
    assert_eq!(pool.timers.len(), 3, "each refresh in flight has its own timeout");
    assert!(pool.timers.iter().all(|(_, at)| *at == TRACKED_REFRESH_TIMEOUT_MS));
    // /k0's reads never answer; the others drain, and /k3 starts once a slot frees.
    let held = pool.tasks_of("/k0");
    pool.drain_without(&held);
    assert_eq!(pool.status_calls, keys);
    assert!(pool.state.book.tracked.run.is_some(), "the run waits on the stuck key");
    // Its timeout fires: logged, and the run ends without it.
    let (stuck, _) = pool.timers[0];
    let timeout = step(&mut pool.state, Event::TrackedTimeout(stuck), TRACKED_REFRESH_TIMEOUT_MS);
    pool.apply(timeout);
    assert!(pool.logs.iter().any(|l| l == "[git-status] tracked refresh failed for /k0: timed out after 60000 ms"), "{:?}", pool.logs);
    assert!(pool.state.book.tracked.run.is_none(), "the run ended without the stuck key");
    // The next runs skip it, logging once.
    pool.start();
    pool.drain_without(&held);
    pool.start();
    pool.drain_without(&held);
    let skips = pool.logs.iter().filter(|l| l.starts_with("[git-status] tracked refresh skipped for /k0")).count();
    assert_eq!(skips, 1, "one log per stuck episode: {:?}", pool.logs);
    assert!(!pool.status_calls[4..].contains(&"/k0".to_owned()), "the stuck key is not called again");
    // It settles at last: the key reads again on the next run.
    for task in held {
        pool.reply(task);
    }
    pool.drain();
    assert!(pool.state.book.tracked.stuck.is_empty());
    pool.start();
    pool.drain();
    assert!(pool.status_calls[4..].contains(&"/k0".to_owned()));
}

#[test]
fn a_timeout_after_the_refresh_settled_changes_nothing() {
    let mut pool = Pool::new(&["/a"]);
    pool.start();
    let (task, _) = pool.timers[0];
    pool.drain();
    let step = step(&mut pool.state, Event::TrackedTimeout(task), 60_000.0);
    pool.apply(step);
    assert!(pool.logs.is_empty(), "{:?}", pool.logs);
    assert!(pool.state.book.tracked.stuck.is_empty());
}

impl Pool {
    /// The open calls made in working copy `cwd`.
    fn tasks_of(&self, cwd: &str) -> Vec<TaskId> {
        self.open
            .iter()
            .filter(|(_, call)| match call {
                Call::Status { cwd: c } | Call::CommitContext { cwd: c } | Call::DiffStat { cwd: c } => c == cwd,
                _ => false,
            })
            .map(|(task, _)| *task)
            .collect()
    }

    /// [`Pool::drain`] leaving the `held` calls unanswered.
    fn drain_without(&mut self, held: &[TaskId]) {
        while let Some((task, _)) = self.open.iter().find(|(t, _)| !held.contains(t)).cloned() {
            self.reply(task);
        }
    }
}
