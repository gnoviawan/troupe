//! A person stopped a job of a crew member. What sub-agents do for it stops
//! with it, and nobody is told any more what came of that.

use std::collections::HashSet;
use std::sync::Arc;

use crate::acp::orchestrator::engine::OrchestratorEngine;
use crate::acp::orchestrator::lifecycle::now_millis;
use crate::acp::orchestrator::run::{RunId, StopOrigin};
use crate::acp::work_turn::WorkTurn;

impl OrchestratorEngine {
    /// Stops what `root` had sub-agents do in one of its chat turns `turns`:
    /// runs, starts and tasks that wait. Once this returns no report of them
    /// begins a turn, also none that came before. The runs end by themselves.
    pub(crate) fn stop_work(self: &Arc<Self>, root: &str, turns: &HashSet<String>) {
        let is_its = |work: &WorkTurn| work.get().is_some_and(|turn| turns.contains(&turn));
        let runs: Vec<RunId> = {
            let mut ledger = self.ledger.lock();
            ledger.cancel_starts(|start| start.root == root && is_its(&start.work));
            let entries = ledger.runs.values_mut();
            entries
                .filter(|entry| entry.root == root && is_its(&entry.work))
                .map(|entry| {
                    // Also of one that ended: its report may be on its way.
                    entry.stop_origin = Some(StopOrigin::JobStopped);
                    entry.run.clone()
                })
                .collect()
        };
        // Before any run settles: a freed slot starts queued tasks.
        if let Some(graph) = self.task_graphs.lock().get_mut(root) {
            graph.cancel_unstarted_for(is_its, now_millis());
        }
        self.wake
            .drop_notices(root, |notice| is_its(notice.work()));
        // One whose report just goes out would keep it when the chat refuses.
        for run in &runs {
            self.wake.acknowledge(root, run);
        }
        self.forget_owed(|entry, _| {
            let turn = entry.work_turn.as_ref();
            entry.root_chat_id == root && turn.is_some_and(|turn| turns.contains(turn))
        });
        if runs.is_empty() {
            return;
        }
        let (engine, root) = (Arc::clone(self), root.to_string());
        self.handle.spawn(async move {
            for run in runs {
                let _ = engine.stop_run(&run, &root, StopOrigin::JobStopped).await;
            }
        });
    }
}
