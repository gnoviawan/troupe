//! The engine side of the task graph: validation, capacity-aware launching,
//! cancellation and the wake summary of graph transitions.

use std::sync::Arc;

use futures::future::{join_all, BoxFuture};

use crate::acp::orchestrator::engine::OrchestratorEngine;
use crate::acp::orchestrator::lifecycle::now_millis;
use crate::acp::orchestrator::run::{CallerRef, RunId, StartError, StopOrigin};
use crate::acp::orchestrator::tasks::{
    TaskEffect, TaskGraph, TaskGraphError, TaskId, TaskRunOutcome, TaskSettleEffects, TaskSnapshot,
    TaskSpec,
};

/// A graph creation refusal: either the graph itself is invalid or one task
/// fails the same gate `subagent_start` applies.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TaskCreateError {
    Graph(TaskGraphError),
    Start(StartError),
}

impl OrchestratorEngine {
    /// Validate every task against the start gates, add the batch atomically,
    /// then launch the tasks that are ready. Capacity is not a creation
    /// refusal: ready tasks with no slot stay queued.
    pub(crate) async fn create_tasks(
        self: &Arc<Self>,
        caller: CallerRef,
        specs: Vec<TaskSpec>,
    ) -> Result<Vec<TaskSnapshot>, TaskCreateError> {
        for spec in &specs {
            self.check_start(&caller, &spec.start_request())
                .map_err(TaskCreateError::Start)?;
        }
        let root = self.caller_root(&caller);
        let ids = {
            let mut graphs = self.task_graphs.lock();
            let graph = graphs.entry(root.clone()).or_default();
            graph
                .add_tasks(caller, specs)
                .map_err(TaskCreateError::Graph)?
        };
        self.pump_task_graph(&root).await;
        let snapshots = {
            let graphs = self.task_graphs.lock();
            ids.iter()
                .filter_map(|id| graphs.get(&root).and_then(|graph| graph.snapshot(id)))
                .collect()
        };
        Ok(snapshots)
    }

    /// Every graph task of the caller's root chat, in creation order.
    pub(crate) fn list_tasks(&self, caller: &CallerRef) -> Vec<TaskSnapshot> {
        let root = self.caller_root(caller);
        self.task_graphs
            .lock()
            .get(&root)
            .map(TaskGraph::snapshots)
            .unwrap_or_default()
    }

    /// Cancel a graph task and stop its run when it has one. Cancelling is
    /// convergent: an already terminal task answers `already_ended`.
    pub(crate) async fn cancel_task(
        self: &Arc<Self>,
        caller: CallerRef,
        task_id: TaskId,
    ) -> Result<crate::acp::orchestrator::tasks::TaskCancellation, TaskGraphError> {
        let root = self.caller_root(&caller);
        let cancellation = {
            let mut graphs = self.task_graphs.lock();
            let Some(graph) = graphs.get_mut(&root) else {
                return Err(TaskGraphError::NotFound);
            };
            graph.cancel(&task_id, now_millis())?
        };
        if let Some(run) = &cancellation.run {
            let _ = self.stop_run(run, &root, StopOrigin::Parent).await;
        }
        Ok(cancellation)
    }

    /// Claim and launch every queued task of `root`. Starts race for capacity
    /// through the same reservation `subagent_start` uses; losers are requeued
    /// and claimed again by the next settle.
    pub(super) async fn pump_task_graph(self: &Arc<Self>, root: &str) {
        let ready = {
            let mut graphs = self.task_graphs.lock();
            graphs
                .get_mut(root)
                .map(|graph| {
                    graph.release_parked();
                    graph.ready()
                })
                .unwrap_or_default()
        };
        self.launch_ready_tasks(root, ready).await
    }

    async fn launch_ready_tasks(self: &Arc<Self>, root: &str, ready: Vec<TaskEffect>) {
        join_all(ready.into_iter().map(|effect| {
            let engine = self.clone();
            let root = root.to_string();
            async move { engine.launch_graph_task(&root, effect).await }
        }))
        .await;
    }

    async fn launch_graph_task(self: &Arc<Self>, root: &str, effect: TaskEffect) {
        let plan = {
            let graphs = self.task_graphs.lock();
            graphs
                .get(root)
                .and_then(|graph| graph.plan(&effect.task_id))
        };
        let Some(plan) = plan else {
            return;
        };
        let run = RunId::mint();
        let marked = {
            let mut graphs = self.task_graphs.lock();
            graphs
                .get_mut(root)
                .is_some_and(|graph| graph.mark_running(&effect.task_id, run.clone()))
        };
        if !marked {
            return;
        }
        let started = self
            .start_with_id_until(
                plan.caller,
                plan.request,
                tokio_util::sync::CancellationToken::new(),
                Some(run.clone()),
                plan.work,
            )
            .await;
        match started {
            Ok(_) => {
                let cancelled_while_starting = {
                    let graphs = self.task_graphs.lock();
                    graphs
                        .get(root)
                        .and_then(|graph| graph.snapshot(&effect.task_id))
                        .is_some_and(|task| {
                            task.state == crate::acp::orchestrator::tasks::TaskState::Cancelled
                        })
                };
                if cancelled_while_starting {
                    let _ = self.stop_run(&run, root, StopOrigin::Parent).await;
                }
            }
            Err(StartError::Capacity { .. }) => {
                let mut graphs = self.task_graphs.lock();
                if let Some(graph) = graphs.get_mut(root) {
                    graph.requeue(&effect.task_id);
                }
            }
            Err(StartError::CallerStopped) => {
                let at_ms = now_millis();
                let outcome = TaskRunOutcome::Cancelled { at_ms };
                self.note_task_graph_settle(root, &run, outcome);
            }
            Err(
                StartError::Disabled
                | StartError::UnknownAgent { .. }
                | StartError::AgentNotAllowed(_)
                | StartError::Depth { .. }
                | StartError::InvalidInput(_),
            ) => {
                // These refusals happen before a capacity slot or child exists,
                // so no abort path will report this pre-minted run.
                self.note_task_graph_settle(
                    root,
                    &run,
                    TaskRunOutcome::Failed {
                        at_ms: now_millis(),
                    },
                );
            }
            Err(_) => {}
        }
    }

    /// Apply one child run's terminal outcome to the graph of `root`.
    pub(super) fn note_task_graph_settle(
        &self,
        root: &str,
        run: &RunId,
        outcome: TaskRunOutcome,
    ) -> TaskSettleEffects {
        self.task_graphs
            .lock()
            .get_mut(root)
            .map(|graph| graph.on_run_settled(run, outcome))
            .unwrap_or_default()
    }

    /// Launch the tasks a graph settle made ready, or pump queued tasks after
    /// an unrelated run freed capacity. Boxed because a launch can fail into
    /// the abort path, which settles the graph again: the start and settle
    /// futures would otherwise contain each other.
    pub(super) fn after_run_settled(
        self: &Arc<Self>,
        root: &str,
        effects: TaskSettleEffects,
    ) -> BoxFuture<'static, ()> {
        let engine = self.clone();
        let root = root.to_string();
        Box::pin(async move {
            if effects.changed {
                engine.launch_ready_tasks(&root, effects.ready).await;
            } else {
                engine.pump_task_graph(&root).await;
            }
        })
    }

    /// Forget the graph with its chat. Live runs are stopped by the chat-close
    /// path itself; queued and waiting tasks simply never start.
    pub(super) fn drop_task_graph(&self, root: &str) {
        self.task_graphs.lock().remove(root);
    }
}
