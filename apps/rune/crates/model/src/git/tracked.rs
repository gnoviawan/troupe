//! `refreshTracked` (`stores/git-status-store.ts`): refresh every tracked working copy,
//! [`TRACKED_REFRESH_CONCURRENCY`] at a time, each bounded by [`TRACKED_REFRESH_TIMEOUT_MS`].
//!
//! Calls coalesce: while a run is in flight, every further call shares one trailing run,
//! which re-reads the tracked keys when it starts. A key still refreshing after the timeout
//! frees its pool slot (and is logged) so one stuck working copy cannot wedge every later
//! run; until it settles it is skipped, with one log line per stuck episode.

use std::collections::{BTreeMap, VecDeque};

use super::tasks::{Cx, Kind};
use super::{Effect, TaskId};
use crate::Level;
use crate::workspace::normalize_path;

/// `TRACKED_REFRESH_CONCURRENCY`.
pub const TRACKED_REFRESH_CONCURRENCY: usize = 3;
/// `TRACKED_REFRESH_TIMEOUT_MS`.
pub const TRACKED_REFRESH_TIMEOUT_MS: f64 = 60_000.0;

/// The running all-repo refresh, the one run queued behind it and the timed-out keys.
#[derive(Clone, Debug, Default)]
pub(super) struct Tracked {
    pub(super) run: Option<Run>,
    /// One more run asked for while `run` was in flight.
    trailing: bool,
    /// Keys whose timed-out refresh has not settled yet; the value records whether this
    /// stuck episode's skip was already logged.
    pub(super) stuck: BTreeMap<String, bool>,
    /// Timed-out refreshes still running, by task.
    timed_out: BTreeMap<TaskId, String>,
}

#[derive(Clone, Debug, Default)]
pub(super) struct Run {
    /// Display paths not started yet.
    queue: VecDeque<String>,
    /// The refreshes holding a pool slot, by task, with their key.
    active: BTreeMap<TaskId, String>,
}

impl Cx<'_> {
    /// `refreshTracked`.
    pub(super) fn refresh_tracked(&mut self) {
        let tracked = &mut self.state.book.tracked;
        if tracked.trailing {
            return;
        }
        if tracked.run.is_some() {
            tracked.trailing = true;
            return;
        }
        self.start_tracked_run();
    }

    /// `startTrackedRun`: reads the tracked paths now.
    fn start_tracked_run(&mut self) {
        let queue: VecDeque<String> = self.state.paths.values().cloned().collect();
        self.state.book.tracked.run = Some(Run { queue, active: BTreeMap::new() });
        self.pump_tracked();
    }

    /// Fills the pool; ends the run when nothing is left, then starts the trailing one.
    fn pump_tracked(&mut self) {
        loop {
            let Some(run) = self.state.book.tracked.run.as_mut() else { return };
            if run.active.len() < TRACKED_REFRESH_CONCURRENCY
                && let Some(path) = run.queue.pop_front()
            {
                self.refresh_tracked_path(path);
                continue;
            }
            if !run.queue.is_empty() || !run.active.is_empty() {
                return;
            }
            self.state.book.tracked.run = None;
            if std::mem::take(&mut self.state.book.tracked.trailing) {
                self.start_tracked_run();
            }
            return;
        }
    }

    /// `refreshTrackedPath`: one key, skipped while a timed-out refresh of it still runs.
    fn refresh_tracked_path(&mut self, path: String) {
        let key = normalize_path(&path);
        if let Some(logged) = self.state.book.tracked.stuck.get_mut(&key) {
            if !*logged {
                // Once per stuck episode; later skips stay silent until it settles.
                *logged = true;
                self.effects.push(Effect::Log {
                    level: Level::Warn,
                    message: format!("[git-status] tracked refresh skipped for {key}: previous refresh still pending"),
                });
            }
            return;
        }
        let (task, done) = self.launch(Kind::WorkingCopy(path), None);
        if done.is_some() {
            return;
        }
        if let Some(run) = self.state.book.tracked.run.as_mut() {
            run.active.insert(task, key);
        }
        self.effects.push(Effect::ScheduleTrackedTimeout { task, at: self.now + TRACKED_REFRESH_TIMEOUT_MS });
    }

    /// A root task ended: a tracked refresh frees its slot, or clears its stuck key.
    pub(super) fn tracked_done(&mut self, task: TaskId) {
        let tracked = &mut self.state.book.tracked;
        if tracked.run.as_mut().is_some_and(|run| run.active.remove(&task).is_some()) {
            self.pump_tracked();
        } else if let Some(key) = tracked.timed_out.remove(&task) {
            tracked.stuck.remove(&key);
        }
    }

    /// The timeout [`Effect::ScheduleTrackedTimeout`] asked for came due: a refresh still
    /// running gives up its slot.
    pub(super) fn tracked_timeout(&mut self, task: TaskId) {
        let tracked = &mut self.state.book.tracked;
        let Some(key) = tracked.run.as_mut().and_then(|run| run.active.remove(&task)) else { return };
        tracked.stuck.insert(key.clone(), false);
        tracked.timed_out.insert(task, key.clone());
        self.effects.push(Effect::Log {
            level: Level::Warn,
            message: format!("[git-status] tracked refresh failed for {key}: timed out after {TRACKED_REFRESH_TIMEOUT_MS} ms"),
        });
        self.pump_tracked();
    }
}
