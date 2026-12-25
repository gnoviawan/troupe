//! A stop reaches down the tree: stopping a run also stops every run below it
//! (#3312). A run that ends on its own leaves the runs it started alone.

use std::collections::HashSet;
use std::sync::Arc;

use crate::acp::orchestrator::engine::OrchestratorEngine;
use crate::acp::orchestrator::lifecycle::now_millis;
use crate::acp::orchestrator::run::{RunId, RunLedger, StopError, StopOrigin, StopOutcome};

impl OrchestratorEngine {
    /// Stop `run` ([`Self::stop_one`]) and, when that stop was accepted, every
    /// run below it. Answers for `run` alone.
    pub(super) async fn stop_run(
        self: &Arc<Self>,
        run: &RunId,
        root: &str,
        origin: StopOrigin,
    ) -> Option<Result<StopOutcome, StopError>> {
        let outcome = self.stop_one(run, root, origin).await?;
        if outcome == Ok(StopOutcome::Sent) {
            self.stop_below(run, root, origin).await;
        }
        Some(outcome)
    }

    async fn stop_below(self: &Arc<Self>, top: &RunId, root: &str, origin: StopOrigin) {
        let mut stopped = HashSet::new();
        let mut tasks = 0;
        // A second pass finds what a run interrupted by a restart started
        // while it was being resumed. Every other run is marked in the first
        // one, and a marked run starts nothing (`RunLedger::is_stopped`).
        loop {
            let (runs, sessions) = {
                let mut ledger = self.ledger.lock();
                let family = ledger.with_descendants(top);
                let working: Vec<RunId> = family
                    .iter()
                    .filter(|run| *run != top && ledger.is_working(run))
                    .filter(|run| !stopped.contains(*run))
                    .cloned()
                    .collect();
                for run in &working {
                    if let Some(entry) = ledger.runs.get_mut(run).filter(|entry| entry.is_live()) {
                        entry.stop_origin.get_or_insert(origin);
                    }
                    if let Some(start) = ledger.starting.get(run) {
                        start.cancel.cancel();
                    }
                }
                let sessions: HashSet<String> = family
                    .iter()
                    .filter_map(|run| ledger.runs.get(run)?.session_id.as_ref())
                    .map(|session| session.0.clone())
                    .collect();
                (working, sessions)
            };
            // Before any run below settles: a freed slot starts queued tasks.
            tasks += self.task_graphs.lock().get_mut(root).map_or(0, |graph| {
                graph.cancel_unstarted_of(&sessions, now_millis())
            });
            if runs.is_empty() {
                break;
            }
            for run in runs {
                let _ = self.stop_one(&run, root, origin).await;
                stopped.insert(run);
            }
        }
        if !stopped.is_empty() || tasks > 0 {
            log::info!(
                "[orchestrator] run {} stopped: stopping {} run(s) below it, cancelled {tasks} waiting task(s)",
                crate::logging::redact_session_id(top.as_str()),
                stopped.len()
            );
        }
    }
}

impl RunLedger {
    /// `top` and every run below it, parents before their children. Runs that
    /// ended are followed too: one may have left a child working.
    pub(super) fn with_descendants(&self, top: &RunId) -> Vec<RunId> {
        let children_of = |parent: &RunId| {
            let runs = self.runs.values().map(|run| (&run.run, &run.parent_run));
            let starts = self
                .starting
                .iter()
                .map(|(run, start)| (run, &start.parent_run));
            runs.chain(starts)
                .filter(|(_, its_parent)| its_parent.as_ref() == Some(parent))
                .map(|(run, _)| run.clone())
                .collect::<Vec<_>>()
        };
        let mut family = vec![top.clone()];
        let mut next = 0;
        while let Some(parent) = family.get(next).cloned() {
            for child in children_of(&parent) {
                if !family.contains(&child) {
                    family.push(child);
                }
            }
            next += 1;
        }
        family
    }

    /// Live, starting, resuming, or waiting to be resumed after a restart.
    pub(super) fn is_working(&self, run: &RunId) -> bool {
        self.starting.contains_key(run)
            || self
                .runs
                .get(run)
                .is_some_and(|entry| entry.is_live() || entry.is_interrupted())
    }

    /// `run` was told to stop and was not resumed since: nothing may start
    /// under it.
    pub(super) fn is_stopped(&self, run: &RunId) -> bool {
        self.runs
            .get(run)
            .is_some_and(|entry| entry.stop_origin.is_some())
    }
}

#[cfg(test)]
#[path = "cascade_tests.rs"]
mod cascade_tests;
