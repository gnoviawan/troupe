//! The run lifecycle: everything that happens to a run after `start`
//! returns. The supervision task, the settle path, stops (from the agent
//! tool, the renderer, a closing chat, or a dying parent agent), and the
//! cards those paths send. Split from `engine.rs` to keep both under the
//! file-size rule; the impl blocks are one engine.

use std::sync::Arc;

use parking_lot::Mutex;

use crate::acp::config::{AgentId, SessionId};
use crate::acp::manager::{AcpManager, StartedPrompt};
use crate::acp::orchestrator::durable::{settled_notice, wakes_parent, PendingEnd};
use crate::acp::orchestrator::engine::OrchestratorEngine;
use crate::acp::orchestrator::ledger::{LedgerEntry, OwedWake};
use crate::acp::orchestrator::run::{
    bounded, ChildRun, QueuedPrompt, RunBody, RunEnd, RunId, StopError, StopOrigin, StopOutcome,
};
use crate::acp::orchestrator::tasks::TaskRunOutcome;
use crate::acp::orchestrator::wake::WakeNotice;
use crate::acp::subagents::{Subagent, SubagentWorkspaceMode};
use crate::acp::work_turn::WorkTurn;
use crate::crew::session_asking::ask_first;

/// After a stop, how long the cancel has to settle before the child is
/// killed outright.
const STOP_BACKSTOP: std::time::Duration = std::time::Duration::from_secs(10);

/// What a start has made so far, for the cleanup of a start that fails or
/// is cancelled partway.
#[derive(Default)]
pub(super) struct StartProgress {
    pub(super) child: Option<AgentId>,
    /// `(repository root, worktree path, branch)`.
    pub(super) worktree: Option<(String, String, String)>,
    /// Set by the cleanup: a worktree finished after it is removed by the
    /// task that made it.
    pub(super) abandoned: bool,
    /// The announce card was submitted, so the chat may show the run.
    pub(super) announced: bool,
}

/// A held capacity slot; dropping it frees the slot.
pub(super) struct Reservation {
    pub(super) engine: Arc<OrchestratorEngine>,
    pub(super) run: RunId,
    pub(super) cancel: tokio_util::sync::CancellationToken,
}

impl Drop for Reservation {
    fn drop(&mut self) {
        self.engine.ledger.lock().starting.remove(&self.run);
    }
}

impl OrchestratorEngine {
    /// The child's session exists: make the starting run live and save it
    /// `running`. Refused when the start was cancelled meanwhile, or a
    /// teardown claimed or applied the run's end: the cancel stands, and no
    /// newer `running` entry can overwrite it on disk.
    pub(super) fn promote_started(&self, run: &RunId, session: &SessionId) -> bool {
        let write = {
            let mut ledger = self.ledger.lock();
            let starting = ledger
                .starting
                .get(run)
                .is_some_and(|start| !start.cancel.is_cancelled());
            let Some(entry) = ledger
                .runs
                .get_mut(run)
                .filter(|entry| starting && entry.durability.ending.is_none())
            else {
                return false;
            };
            let RunBody::Spawning { child_agent } = &entry.body else {
                return false;
            };
            entry.body = RunBody::Live {
                child_agent: child_agent.clone(),
                session: session.clone(),
                awaiting_permission: false,
            };
            entry.session_id = Some(session.clone());
            self.durable
                .stage_upsert(LedgerEntry::from_run(entry), now_millis())
        };
        self.durable.commit_logged(write);
        true
    }

    /// Clean up a start that failed, timed out or was cancelled. Nothing
    /// ran yet: no prompt was accepted. An announced run (its card went
    /// out, or may have) settles with `end`; an unannounced one is
    /// forgotten. The child is killed and the worktree made for it is
    /// removed with its branch before the settle card, so neither waits on
    /// the parent driver's reply.
    pub(super) async fn abort_start(
        self: &Arc<Self>,
        run: &RunId,
        progress: &Mutex<StartProgress>,
        end: RunEnd,
    ) {
        let graph_end = end.clone();
        let (child, worktree, announced) = {
            let mut progress = progress.lock();
            progress.abandoned = true;
            (
                progress.child.take(),
                progress.worktree.take(),
                progress.announced,
            )
        };
        let mut write = None;
        let (root, announced) = {
            let mut ledger = self.ledger.lock();
            let root = ledger
                .runs
                .get(run)
                .map(|entry| entry.root.clone())
                .or_else(|| ledger.starting.get(run).map(|start| start.root.clone()));
            // A teardown that claimed or applied this run's end owns it: its
            // card went out, and its `cancelled` entry stays on disk.
            let ended_elsewhere = ledger
                .runs
                .get(run)
                .is_some_and(|entry| !entry.is_live() || entry.durability.ending.is_some());
            let announced = announced || ended_elsewhere;
            if !announced {
                ledger.remove(run);
                write = self.durable.stage_remove(run.as_str());
            } else if let Some(entry) = ledger.runs.get_mut(run) {
                if worktree.is_some() {
                    entry.workspace.path = None;
                    entry.workspace.branch = None;
                }
            }
            (root, announced)
        };
        if let Some(write) = write {
            self.durable.commit_logged(write);
        }
        if let Some(child) = child {
            self.manager.kill_detached(&child);
        }
        if let Some((root, path, branch)) = worktree {
            crate::acp::orchestrator::worktree::discard(root, path, branch).await;
        }
        if announced {
            self.finish(run, end).await;
        } else if let Some(root) = root {
            let outcome = match graph_end {
                RunEnd::Completed => TaskRunOutcome::Completed {
                    result: None,
                    at_ms: now_millis(),
                },
                RunEnd::Cancelled => TaskRunOutcome::Cancelled {
                    at_ms: now_millis(),
                },
                RunEnd::Failed(_) | RunEnd::Interrupted => TaskRunOutcome::Failed {
                    at_ms: now_millis(),
                },
            };
            let effects = self.note_task_graph_settle(&root, run, outcome);
            self.after_run_settled(&root, effects).await;
        }
    }

    /// The supervision task of one run: park on the child's turn, deliver any
    /// queued follow-up prompts on the same live session when a turn finishes
    /// normally or after a turn-only interrupt, then shut down the child and
    /// settle when no follow-up remains.
    pub(super) async fn supervise(
        self: Arc<Self>,
        run: RunId,
        lease: ChildLease,
        mut started: StartedPrompt,
    ) {
        enum Step {
            Deliver {
                child_agent: AgentId,
                session: SessionId,
                root: String,
                parent_agent: AgentId,
                queued: QueuedPrompt,
                work: WorkTurn,
            },
            Settle {
                child_agent: AgentId,
            },
            AlreadySettled,
        }

        loop {
            let outcome = self.manager.wait_prompt(started).await;
            let turn_end = match &outcome {
                Ok(agent_client_protocol::schema::v1::StopReason::Cancelled) => RunEnd::Cancelled,
                Ok(_) => RunEnd::Completed,
                Err(error) => RunEnd::Failed(bounded(error, 512)),
            };
            let step = {
                let mut ledger = self.ledger.lock();
                let Some(entry) = ledger.runs.get_mut(&run) else {
                    drop(lease);
                    return;
                };
                match (&entry.body, &turn_end) {
                    // Another end (a stop backstop, a dying parent) is
                    // being saved: it settles the run.
                    _ if entry.durability.ending.is_some() => Step::AlreadySettled,
                    (
                        RunBody::Live {
                            child_agent,
                            session,
                            ..
                        },
                        RunEnd::Completed | RunEnd::Cancelled,
                    ) => {
                        if let Some(queued) = entry.queued_prompts.pop_front() {
                            entry.capture.clear_text();
                            Step::Deliver {
                                child_agent: child_agent.clone(),
                                session: session.clone(),
                                root: entry.root.clone(),
                                parent_agent: entry.parent_agent.clone(),
                                queued,
                                work: entry.work.clone(),
                            }
                        } else {
                            let (child_agent, session) = (child_agent.clone(), session.clone());
                            entry.body = RunBody::Settling {
                                child_agent: child_agent.clone(),
                                session,
                            };
                            Step::Settle { child_agent }
                        }
                    }
                    (RunBody::Settled { .. }, _) => Step::AlreadySettled,
                    _ => {
                        entry.queued_prompts.clear();
                        let child_agent = entry
                            .child_agent()
                            .cloned()
                            .unwrap_or_else(|| lease.child.clone());
                        if let Some(session) = entry.session().cloned() {
                            entry.body = RunBody::Settling {
                                child_agent: child_agent.clone(),
                                session,
                            };
                        }
                        Step::Settle { child_agent }
                    }
                }
            };
            match step {
                Step::AlreadySettled => {
                    drop(lease);
                    return;
                }
                Step::Settle { child_agent } => {
                    // Join the child driver before waking waiters so an
                    // immediate `subagent_send` resume cannot race teardown.
                    let _ = self.manager.kill(&child_agent).await;
                    self.finish(&run, turn_end).await;
                    drop(lease);
                    return;
                }
                Step::Deliver {
                    child_agent,
                    session,
                    root,
                    parent_agent,
                    queued,
                    work,
                } => {
                    let run_log = crate::logging::redact_session_id(run.as_str());
                    log::info!("[orchestrator] run {run_log} delivering queued follow-up");
                    self.emit_parent_message(
                        &run,
                        &root,
                        &parent_agent,
                        &queued.sender,
                        &queued.message,
                    );
                    let content = vec![agent_client_protocol::schema::v1::ContentBlock::Text(
                        agent_client_protocol::schema::v1::TextContent::new(queued.message),
                    )];
                    // It may have come from a group that asks, to a run that
                    // had other work until now.
                    let ready = if work.asking().is_some() {
                        ask_first(&self.manager, &child_agent, &session).await
                    } else {
                        Ok(())
                    };
                    let next = match ready {
                        Ok(()) => {
                            self.manager
                                .start_prompt(&child_agent, session.clone(), content, None, None)
                                .await
                        }
                        Err(error) => Err(error),
                    };
                    match next {
                        Ok(next_started) => {
                            let stopped = self.ledger.lock().runs.get(&run).is_some_and(|entry| {
                                matches!(entry.body, RunBody::Stopping { .. })
                            });
                            if stopped {
                                let _ = self.manager.cancel_prompt(&child_agent, session).await;
                            }
                            started = next_started;
                        }
                        Err(error) => {
                            log::warn!(
                                "[orchestrator] run {run_log} queued prompt failed: {error}"
                            );
                            if let Some(entry) = self.ledger.lock().runs.get_mut(&run) {
                                entry.queued_prompts.clear();
                            }
                            let _ = self.manager.kill(&child_agent).await;
                            self.finish(&run, RunEnd::Failed(bounded(&error, 512)))
                                .await;
                            drop(lease);
                            return;
                        }
                    }
                }
            }
        }
    }

    /// Emit a parent-attributed follow-up message onto the root chat's sinks
    /// so it renders in the sub-agent panel transcript in chronological order
    /// and persists into `tool-calls.jsonl`.
    pub(super) fn emit_parent_message(
        &self,
        run: &RunId,
        root: &str,
        parent_agent: &AgentId,
        sender: &str,
        message: &str,
    ) {
        let sender = bounded(sender, crate::acp::subagents::MAX_TEXT_CHARS);
        let sender = if sender.is_empty() {
            "Parent agent".to_string()
        } else {
            sender
        };
        let event = crate::acp::events::MessageChunkEvent {
            agent_id: parent_agent.clone(),
            session_id: SessionId(root.to_string()),
            role: crate::acp::events::ChunkRole::User,
            content: agent_client_protocol::schema::v1::ContentBlock::Text(
                agent_client_protocol::schema::v1::TextContent::new(message.to_string()),
            ),
            message_id: Some(format!("parent-send-{}", uuid::Uuid::new_v4().simple())),
            parent_tool_call_id: Some(run.dispatch_id()),
            sender: Some(sender),
        };
        crate::acp::events::fan_out(
            self.manager.sinks(),
            Some(root),
            crate::acp::events::EVENT_MESSAGE_CHUNK,
            &event,
        );
    }

    /// Settle the run (first wins): persist the end, then apply it (resolve
    /// its waiters, update the task graph), compute the diff stat, send the
    /// settle card with the result the watcher captured, and enqueue a wake
    /// notice for the root chat when applicable.
    pub(super) async fn finish(self: &Arc<Self>, run: &RunId, end: RunEnd) {
        let begun = {
            let mut ledger = self.ledger.lock();
            let entry = ledger.runs.get_mut(run).filter(|entry| entry.is_live());
            entry.and_then(|entry| {
                let result = entry.result.clone().or_else(|| {
                    let text = entry.capture.result_text();
                    (!text.is_empty()).then_some(text)
                });
                let (pending, mut record) = PendingEnd::begin(entry, end, now_millis(), result)?;
                // Owed until the parent chat was told. The next boot resumes
                // an interrupted run, so its parent waits for that end.
                let is_final = !matches!(pending.end, RunEnd::Interrupted);
                if is_final && wakes_parent(entry, &pending.end) {
                    record.owed_wake = Some(OwedWake::new(pending.at_ms));
                }
                Some((pending, record))
            })
        };
        let Some((pending, record)) = begun else {
            return;
        };
        let owed = record.owed_wake.clone();
        let warning = self.save_ends(vec![record]).await;
        let (parent_agent, mut record, content, base_commit, root, wake_draft, graph_effects) = {
            let mut ledger = self.ledger.lock();
            let Some(applied) = self.apply_end(&mut ledger, &pending, warning) else {
                return;
            };
            let Some(entry) = ledger.runs.get(run) else {
                return;
            };
            let (parent_agent, record, content) = settle_card(entry);
            let base_commit = entry
                .base_commit
                .clone()
                .filter(|_| entry.workspace.mode == SubagentWorkspaceMode::Worktree);
            let root = entry.root.clone();
            let summary = applied.summary.clone();
            let at_ms = pending.at_ms;
            let graph_outcome = match &pending.end {
                RunEnd::Completed => TaskRunOutcome::Completed {
                    result: summary.result.clone(),
                    at_ms,
                },
                RunEnd::Cancelled => TaskRunOutcome::Cancelled { at_ms },
                RunEnd::Failed(_) | RunEnd::Interrupted => TaskRunOutcome::Failed { at_ms },
            };
            let wake_draft = wakes_parent(entry, &pending.end)
                .then(|| (root.clone(), settled_notice(entry, summary, owed)));
            let graph_effects = self.note_task_graph_settle(&root, run, graph_outcome);
            ledger.evict_settled(&root);
            // A full idle window starts at the settle, not at the parent's
            // last own turn.
            ledger.touch_parent(&parent_agent);
            applied.wake();
            (
                parent_agent,
                record,
                content,
                base_commit,
                root,
                wake_draft,
                graph_effects,
            )
        };
        if wake_draft.is_none() {
            // Stopped, or its chat closed, while the end was being saved.
            self.clear_owed_wakes(&[(run.0.clone(), pending.at_ms)]);
        }
        let graph_line = graph_effects.wake_line();
        {
            let engine = self.clone();
            let root = root.clone();
            self.handle.spawn(async move {
                engine.after_run_settled(&root, graph_effects).await;
            });
        }
        if let Some(workspace) = &mut record.workspace {
            if workspace.mode == SubagentWorkspaceMode::Worktree {
                if let Some(path) = workspace.path.clone() {
                    workspace.diff_stat = crate::acp::orchestrator::worktree::diff_stat(
                        &path,
                        base_commit.as_deref(),
                    )
                    .await;
                }
            }
        }
        let updated_workspace = record.workspace.clone();
        if let Some(diff_stat) = updated_workspace.as_ref().and_then(|w| w.diff_stat.clone()) {
            let write = {
                let mut ledger = self.ledger.lock();
                ledger.runs.get_mut(run).and_then(|entry| {
                    entry.workspace.diff_stat = Some(diff_stat);
                    (!entry.is_live()).then(|| {
                        self.durable
                            .stage_upsert(LedgerEntry::from_run(entry), now_millis())
                    })
                })
            };
            if let Some(write) = write {
                self.durable.commit_logged(write);
            }
        }
        // A later turn ended the run while this end's card was built: its
        // card and wake are the current ones.
        let later_end = || {
            self.ledger
                .lock()
                .runs
                .get(run)
                .is_some_and(|entry| entry.durability.transition != pending.transition)
        };
        // A `subagent_send` already resumed the run while `diff_stat` was
        // running; do not clobber the resumed Running card with an old
        // Idle settle card.
        let resumed = self
            .ledger
            .lock()
            .runs
            .get(run)
            .is_some_and(|entry| entry.is_live());
        if resumed || later_end() {
            return;
        }
        if let Err(error) = self
            .manager
            .upsert_subagent_record(&parent_agent, record, content)
            .await
        {
            log::warn!(
                "[orchestrator] run {} settle card failed: {error}",
                crate::logging::redact_session_id(run.as_str())
            );
        }
        log::info!(
            "[orchestrator] run {} settled",
            crate::logging::redact_session_id(run.as_str())
        );
        if let Some((root, mut notice)) = wake_draft {
            let closed_meanwhile = self
                .ledger
                .lock()
                .runs
                .get(run)
                .is_some_and(|entry| entry.stop_origin == Some(StopOrigin::ChatClosed));
            if !closed_meanwhile && !later_end() {
                if let WakeNotice::Settled {
                    workspace,
                    graph_line: notice_graph_line,
                    ..
                } = &mut notice
                {
                    *workspace = updated_workspace;
                    *notice_graph_line = graph_line;
                }
                self.enqueue_and_deliver(root, notice);
            }
        }
    }

    /// Stop this run alone; [`Self::stop_run`] also stops the runs below it.
    /// `None` when the ledger holds no run of `root` with this id: the
    /// caller's stop was for something else (the native path). `Sent`
    /// reports the stop accepted, not the child's reply: the cancel goes out
    /// on its own task, and the backstop settles a run whose child ignores
    /// it or is already gone.
    pub(super) async fn stop_one(
        self: &Arc<Self>,
        run: &RunId,
        root: &str,
        origin: StopOrigin,
    ) -> Option<Result<StopOutcome, StopError>> {
        // Waiting to be resumed after a restart (a host recovery may hold a
        // reservation): the stop cancels it for good.
        let interrupted = self
            .ledger
            .lock()
            .runs
            .get(run)
            .is_some_and(|entry| entry.root == root && entry.is_interrupted());
        if interrupted {
            return Some(Ok(self.stop_interrupted(run).await));
        }
        let (cancel, starting) = {
            let mut ledger = self.ledger.lock();
            let starting = ledger.starting.get(run).map(|start| start.cancel.clone());
            let Some(entry) = ledger.runs.get_mut(run) else {
                let cancel = starting?;
                if !ledger
                    .starting
                    .get(run)
                    .is_some_and(|start| start.root == root)
                {
                    return None;
                }
                cancel.cancel();
                return Some(Ok(StopOutcome::Sent));
            };
            if entry.root != root {
                return None;
            }
            if !entry.is_live() && starting.is_none() {
                return Some(Ok(StopOutcome::AlreadyEnded));
            }
            entry.stop_origin.get_or_insert(origin);
            (entry.begin_stop(now_millis()), starting)
        };
        // A run still starting has its start cancelled: the start cleans up
        // and settles it, and a prompt it was about to send never goes out.
        if let Some(starting) = &starting {
            starting.cancel();
        }
        // Live with no new cancel target: still starting (cancelled above)
        // or already stopping. Either way the run has not settled yet.
        if let Some((child_agent, session)) = cancel {
            self.arm_backstop(run.clone());
            let engine = self.clone();
            let run = run.clone();
            self.handle.spawn(async move {
                if let Err(error) = engine.manager.cancel_prompt(&child_agent, session).await {
                    log::warn!(
                        "[orchestrator] run {} cancel failed: {error}",
                        crate::logging::redact_session_id(run.as_str())
                    );
                }
            });
        }
        Some(Ok(StopOutcome::Sent))
    }

    /// After [`STOP_BACKSTOP`], a run that never settled is force-settled
    /// and its child killed.
    fn arm_backstop(self: &Arc<Self>, run: RunId) {
        let engine = self.clone();
        self.handle.spawn(async move {
            tokio::time::sleep(STOP_BACKSTOP).await;
            let stuck = engine
                .ledger
                .lock()
                .runs
                .get(&run)
                .and_then(|entry| match &entry.body {
                    RunBody::Stopping {
                        since_ms,
                        child_agent,
                        ..
                    } => Some((*since_ms, child_agent.clone())),
                    _ => None,
                });
            if let Some((stopped_at, child)) = stuck {
                log::warn!(
                    "[orchestrator] run {} did not settle {} ms after its stop; killing the child",
                    crate::logging::redact_session_id(run.as_str()),
                    now_millis().saturating_sub(stopped_at)
                );
                // Kill first: the settle frees the run's capacity slot, and a
                // child that ignored the cancel must not keep working past it.
                engine.manager.kill_detached(&child);
                engine.finish(&run, RunEnd::Cancelled).await;
            }
        });
    }

    /// The manager's stop interception: `Some(result)` for a run of this
    /// engine, `None` for anything else (the native path takes over).
    pub(crate) async fn stop_from_ui(
        self: &Arc<Self>,
        root: &str,
        record_id: &str,
    ) -> Option<Result<StopOutcome, StopError>> {
        self.stop_run(&RunId(record_id.to_string()), root, StopOrigin::User)
            .await
    }

    /// Stop every live run of a closed chat, cancel its interrupted ones
    /// (a reopen must not resume them), and dispose its wake mailbox.
    pub(crate) async fn chat_closed(self: &Arc<Self>, root: &str) {
        let (runs, starts) = {
            let mut ledger = self.ledger.lock();
            let starts = ledger.cancel_starts(|start| start.root == root);
            if let Some(ids) = ledger.by_root.get(root).cloned() {
                for id in ids {
                    if let Some(entry) = ledger.runs.get_mut(&id) {
                        entry.stop_origin = Some(StopOrigin::ChatClosed);
                    }
                }
            }
            (ledger.live_runs_of_root(root), starts)
        };
        self.wake.dispose_root(root);
        self.forget_owed_wakes_of(root);
        self.drop_task_graph(root);
        let interrupted = self.cancel_interrupted_of_root(root).await;
        if interrupted > 0 {
            log::info!(
                "[orchestrator] chat {} closed: cancelled {interrupted} interrupted run(s)",
                crate::logging::redact_session_id(root)
            );
        }
        if starts > 0 {
            log::info!(
                "[orchestrator] chat {} closed: cancelled {starts} start(s)",
                crate::logging::redact_session_id(root)
            );
        }
        if runs.is_empty() {
            return;
        }
        log::info!(
            "[orchestrator] chat {} closed: stopping {} run(s)",
            crate::logging::redact_session_id(root),
            runs.len()
        );
        self.stop_closed_runs(runs).await;
    }

    /// `agent` closed its copy of a chat that another agent holds: stop what
    /// it started there. Its runs report to it, so nobody else can take them
    /// over; the other agent's runs and the chat's own state stay.
    pub(crate) async fn agent_left_chat(self: &Arc<Self>, root: &str, agent: &AgentId) {
        let runs = self.take_left_runs(root, agent);
        self.stop_left_runs(root, agent, runs).await;
    }

    /// Cancel the starts of `agent` under `root`, and mark and return its
    /// live runs there for [`Self::stop_left_runs`].
    pub(crate) fn take_left_runs(&self, root: &str, agent: &AgentId) -> Vec<RunId> {
        let mut ledger = self.ledger.lock();
        ledger.cancel_starts(|start| start.root == root && &start.parent_agent == agent);
        let mut runs = ledger.live_runs_of_agent(agent);
        runs.retain(|id| {
            let entry = ledger.runs.get_mut(id).filter(|entry| entry.root == root);
            entry
                .map(|entry| entry.stop_origin = Some(StopOrigin::ChatClosed))
                .is_some()
        });
        runs
    }

    pub(crate) async fn stop_left_runs(
        self: &Arc<Self>,
        root: &str,
        agent: &AgentId,
        runs: Vec<RunId>,
    ) {
        if runs.is_empty() {
            return;
        }
        log::info!(
            "[orchestrator] agent {agent} left chat {}: stopping {} run(s)",
            crate::logging::redact_session_id(root),
            runs.len()
        );
        self.stop_closed_runs(runs).await;
    }

    async fn stop_closed_runs(self: &Arc<Self>, runs: Vec<RunId>) {
        for run in runs {
            let cancel = {
                let mut ledger = self.ledger.lock();
                ledger
                    .runs
                    .get_mut(&run)
                    .and_then(|entry| entry.begin_stop(now_millis()))
            };
            if let Some((child_agent, session)) = cancel {
                // The same backstop as a stop: a child stuck in a tool call
                // is killed if its turn has not ended in time.
                self.arm_backstop(run.clone());
                if let Err(error) = self.manager.cancel_prompt(&child_agent, session).await {
                    log::warn!(
                        "[orchestrator] run {} cancel before chat close failed: {error}",
                        crate::logging::redact_session_id(run.as_str())
                    );
                }
            }
        }
    }

    /// Settle the live runs whose parent agent died, kill their children
    /// and cancel their starts. Returns each settled run's card for the
    /// dying driver to deliver itself, before its session writers close:
    /// its command channel is already gone, so the usual card path cannot
    /// reach it. Sync, for the driver thread's teardown; the cards come back
    /// only once the ends are on disk (`end_at_teardown`).
    pub(crate) fn on_agent_gone(
        self: &Arc<Self>,
        agent: &AgentId,
    ) -> Vec<(Subagent, Option<String>)> {
        let mut pending = Vec::new();
        let mut records = Vec::new();
        let children = {
            let mut ledger = self.ledger.lock();
            ledger.cancel_starts(|start| &start.parent_agent == agent);
            ledger.parent_touched.remove(agent);
            let mut children = Vec::new();
            for run in ledger.live_runs_of_agent(agent) {
                let Some(entry) = ledger.runs.get_mut(&run) else {
                    continue;
                };
                children.extend(entry.child_agent().cloned());
                let result = entry.result.clone();
                // A run whose end is already being saved settles through it.
                if let Some((end, record)) =
                    PendingEnd::begin(entry, RunEnd::Cancelled, now_millis(), result)
                {
                    pending.push(end);
                    records.push(record);
                }
            }
            children
        };
        if !pending.is_empty() {
            log::info!(
                "[orchestrator] agent {} gone: stopping {} run(s)",
                agent.0,
                pending.len()
            );
        }
        let cards = self.end_at_teardown(pending, records);
        for child in children {
            self.manager.kill_detached(&child);
        }
        cards
    }

    /// The watcher's permission mirror: flip the awaiting flag and send a
    /// change card when it flipped.
    pub(crate) fn note_permission(self: &Arc<Self>, run: &RunId, awaiting: bool) {
        let flipped = {
            let mut ledger = self.ledger.lock();
            // Every child event (chunk, tool call, usage, approval) passes
            // here: it is the parent's sign of life for the idle reaper.
            ledger.touch_parent_of(run);
            match ledger.runs.get_mut(run) {
                Some(entry) if entry.session().is_some() => entry.set_awaiting(awaiting),
                _ => false,
            }
        };
        if flipped {
            let engine = self.clone();
            let run = run.clone();
            self.handle.spawn(async move {
                engine.send_change_card(&run).await;
            });
        }
    }

    pub(super) async fn send_change_card(self: Arc<Self>, run: &RunId) {
        let (parent_agent, record) = {
            let ledger = self.ledger.lock();
            let Some(entry) = ledger.runs.get(run) else {
                return;
            };
            (entry.parent_agent.clone(), entry.record())
        };
        if let Err(error) = self
            .manager
            .upsert_subagent_record(&parent_agent, record, None)
            .await
        {
            log::warn!(
                "[orchestrator] run {} change card failed: {error}",
                crate::logging::redact_session_id(run.as_str())
            );
        }
    }
}

/// The settle card of a settled run: the parent agent that receives it, the
/// record, and the result as the card's content when the run completed.
pub(super) fn settle_card(entry: &ChildRun) -> (AgentId, Subagent, Option<String>) {
    let content = entry.result.clone().filter(|_| {
        matches!(
            entry.body,
            RunBody::Settled {
                end: RunEnd::Completed,
                ..
            }
        )
    });
    (entry.parent_agent.clone(), entry.record(), content)
}

/// Stops the child agent on drop. `kill_detached` is idempotent, so the
/// drop after a settled run is a no-op.
pub(super) struct ChildLease {
    pub(super) manager: Arc<AcpManager>,
    pub(super) child: AgentId,
}

impl Drop for ChildLease {
    fn drop(&mut self) {
        self.manager.kill_detached(&self.child);
    }
}

pub(super) fn now_millis() -> u64 {
    crate::acp::session_persistence::now_millis()
}
