//! Durable runs: restore the run ledger at boot and resume the runs a host
//! restart interrupted.
//!
//! At boot [`OrchestratorEngine::restore_runs`] turns every ledger entry
//! still `running` into `interrupted` and loads every entry into the
//! in-memory ledger, so `subagent_status` and `subagent_wait` read runs
//! (finished ones too) from before the restart. Each interrupted run then
//! waits for its parent chat to have a live owner and is resumed through the
//! `subagent_send` resume path: its child session is reloaded and sent
//! [`continue_prompt`], once per boot (claimed on disk before it goes out).
//! A run that cannot be resumed is failed with the reason, and its parent
//! chat is woken through the usual wake path so it learns the outcome.

use std::sync::Arc;
use std::time::{Duration, Instant};

use tokio_util::sync::CancellationToken;

use crate::acp::config::{AgentConfig, AgentId, SessionId};
use crate::acp::orchestrator::engine::OrchestratorEngine;
use crate::acp::orchestrator::ledger::{ContinueClaim, LedgerEntry, LedgerState, LedgerWrite};
use crate::acp::orchestrator::lifecycle::now_millis;
use crate::acp::orchestrator::profiles::SubagentProfile;
use crate::acp::orchestrator::run::{bounded, CallerRef, RunBody, RunEnd, RunId, SendRequest};
use crate::acp::orchestrator::send::HostResume;
use crate::acp::orchestrator::wake::{WakeNotice, WakeRun};

/// The prompt an interrupted run is resumed with. It repeats the task: a
/// host that died between creating the child's session and sending it the
/// task leaves a child that never saw it.
pub(crate) fn continue_prompt(task: &str) -> String {
    format!(
        "The host restarted while you were working on this task. Your task was: {task}. \
         Continue where you left off; if you had not started, start now."
    )
}

/// The sender the parent chat's transcript shows for the continue prompt.
const HOST_SENDER: &str = "Troupe";

/// First wait for the parent chat to have a live owner; doubles up to
/// [`MAX_OWNER_DELAY`].
const FIRST_OWNER_DELAY: Duration = Duration::from_secs(2);
const MAX_OWNER_DELAY: Duration = Duration::from_secs(60);
/// How long an interrupted run waits for its parent chat to reopen before
/// it is failed.
const OWNER_WAIT: Duration = Duration::from_secs(24 * 60 * 60);

impl OrchestratorEngine {
    /// Boot: mark the ledger's running entries interrupted and load every
    /// entry into the in-memory ledger. Returns the interrupted runs,
    /// shallowest first so a nested run's parent resumes before it.
    pub(crate) fn restore_runs(&self) -> Vec<RunId> {
        let interrupted = self.durable.interrupt_running(now_millis());
        let entries = self.durable.entries();
        {
            let mut ledger = self.ledger.lock();
            for entry in &entries {
                if !ledger.runs.contains_key(&RunId(entry.run_id.clone())) {
                    ledger.insert(entry.to_run());
                }
            }
        }
        let mut runs: Vec<(u8, u64, RunId)> = interrupted
            .into_iter()
            .map(|entry| (entry.depth, entry.started_at, RunId(entry.run_id)))
            .collect();
        runs.sort();
        if !entries.is_empty() {
            log::info!(
                "[orchestrator] restored {} run(s) from the ledger, {} to resume",
                entries.len(),
                runs.len()
            );
        }
        runs.into_iter().map(|(_, _, run)| run).collect()
    }

    /// The worktrees of runs the ledger still resumes (running or
    /// interrupted): the startup sweep never removes them.
    pub(crate) fn resumable_worktrees(&self) -> Vec<std::path::PathBuf> {
        self.durable
            .entries()
            .into_iter()
            .filter(|entry| matches!(entry.state, LedgerState::Running | LedgerState::Interrupted))
            .filter_map(|entry| entry.workspace.path.map(std::path::PathBuf::from))
            .collect()
    }

    /// Resume each run once its parent chat has a live owner, on its own task.
    pub(crate) fn resume_after_boot(self: &Arc<Self>, runs: Vec<RunId>) {
        for run in runs {
            let engine = Arc::clone(self);
            self.handle.spawn(async move {
                engine.resume_when_owned(run).await;
            });
        }
    }

    async fn resume_when_owned(self: Arc<Self>, run: RunId) {
        let Some(root) = self.interrupted_root(&run) else {
            return;
        };
        let chat = SessionId(root);
        let deadline = Instant::now() + OWNER_WAIT;
        let mut delay = FIRST_OWNER_DELAY;
        loop {
            if self.interrupted_root(&run).is_none() {
                return;
            }
            if let Some(owner) = crate::acp::chat_turn::live_owner(&self.manager, &chat).await {
                self.resume_interrupted(&run, owner).await;
                return;
            }
            if Instant::now() >= deadline {
                self.fail_interrupted(
                    &run,
                    None,
                    "the parent chat was not reopened within 24 hours of the host restart",
                )
                .await;
                return;
            }
            tokio::time::sleep(delay).await;
            delay = (delay * 2).min(MAX_OWNER_DELAY);
        }
    }

    fn interrupted_root(&self, run: &RunId) -> Option<String> {
        self.ledger
            .lock()
            .runs
            .get(run)
            .filter(|entry| entry.is_interrupted())
            .map(|entry| entry.root.clone())
    }

    /// Resume one interrupted run whose parent chat `owner` holds: reload
    /// its child session and send it [`continue_prompt`], at most once per
    /// boot. Returns true when the continue prompt went out. A run that
    /// cannot be resumed ends `failed` and its parent chat is woken.
    pub(crate) async fn resume_interrupted(self: &Arc<Self>, run: &RunId, owner: AgentId) -> bool {
        let run_log = crate::logging::redact_session_id(run.as_str());
        // The recovery epoch read here fences this recovery: a cancel bumps
        // it, and the send below reserves the run only while it still matches.
        let Some((parent_session, profile_id, model, task, epoch)) = self
            .ledger
            .lock()
            .runs
            .get(run)
            .filter(|entry| entry.is_interrupted())
            .map(|entry| {
                (
                    entry.parent_session_id.clone(),
                    entry.profile_id.clone(),
                    entry.model.clone(),
                    entry.task.clone(),
                    entry.durability.recovery_epoch,
                )
            })
        else {
            return false;
        };
        // Mark before send: the claim is on disk before the prompt goes out.
        match self.durable.claim_continue(run.as_str(), &self.boot_id) {
            ContinueClaim::Send => {}
            ContinueClaim::Skip => return false,
            ContinueClaim::Unsaved(error) => {
                // Nothing was sent: an unsaved claim would let the next boot
                // resume the run again, uncounted.
                let reason = format!("could not resume after the host restart: {error}");
                self.fail_interrupted(run, Some(&owner), &reason).await;
                return false;
            }
            ContinueClaim::Exhausted(restarts) => {
                let reason = format!(
                    "the host restarted {restarts} times while this subagent worked; \
                     start it again"
                );
                self.fail_interrupted(run, Some(&owner), &reason).await;
                return false;
            }
        }
        let policy = match self.restored_policy(&profile_id, model) {
            Ok(policy) => policy,
            Err(reason) => {
                let reason = format!("could not resume after the host restart: {reason}");
                self.fail_interrupted(run, Some(&owner), &reason).await;
                return false;
            }
        };
        {
            let mut ledger = self.ledger.lock();
            let Some(entry) = ledger
                .runs
                .get_mut(run)
                .filter(|e| e.is_interrupted() && e.durability.recovery_epoch == epoch)
            else {
                return false;
            };
            entry.parent_agent = owner.clone();
            entry.execution_policy = Some(policy);
        }
        log::info!("[orchestrator] run {run_log} resuming after the host restart");
        let caller = CallerRef {
            agent: owner.clone(),
            session: SessionId(parent_session),
        };
        let request = SendRequest {
            subagent_id: run.0.clone(),
            message: continue_prompt(&task),
            interrupt: false,
        };
        let sent = self
            .send_with(
                caller,
                request,
                CancellationToken::new(),
                Some(HostResume {
                    sender: HOST_SENDER,
                    epoch,
                }),
            )
            .await;
        match sent {
            Ok(_) => true,
            Err(error) => {
                log::warn!("[orchestrator] run {run_log} could not resume: {error}");
                // A resume that already showed the card running settled
                // through `finish`, which woke the parent; this ends the rest.
                let reason = format!("could not resume after the host restart: {error}");
                self.fail_interrupted(run, Some(&owner), &reason).await;
                false
            }
        }
    }

    /// The launch policy of a restored run, resolved from the current
    /// settings (the original one did not survive the restart).
    fn restored_policy(
        &self,
        profile_id: &str,
        model: Option<String>,
    ) -> Result<(AgentConfig, SubagentProfile, Option<String>), String> {
        let settings = self.settings.get();
        if !settings.enabled {
            return Err("subagents are disabled in the settings".to_string());
        }
        let launchable = self.launchable();
        let resolved = launchable
            .find(&settings, profile_id)
            .or_else(|| launchable.find(&settings, &self.canonical_agent(profile_id)))
            .ok_or_else(|| format!("unknown agent {profile_id}"))?;
        let profile = resolved.profile;
        if !profile.enabled {
            return Err(format!("agent {} is not allowed", profile.id));
        }
        let config = self
            .resolve_agent(&profile.agent_id)
            .map_err(|error| error.to_string())?;
        let model = model.or_else(|| profile.model.clone());
        Ok((config, profile, model))
    }

    /// End a still-interrupted run `failed` with `reason`: resolve its
    /// waiters, write the ledger, update its card when the parent chat has
    /// an owner, and wake a depth-1 run's parent chat with the outcome.
    pub(crate) async fn fail_interrupted(
        self: &Arc<Self>,
        run: &RunId,
        owner: Option<&AgentId>,
        reason: &str,
    ) {
        let reason = bounded(reason, 512);
        // Waiters and readers see the failure only once it is on disk.
        let write;
        let (root, record, notice) = {
            let mut ledger = self.ledger.lock();
            let Some(entry) = ledger.runs.get_mut(run).filter(|e| e.is_interrupted()) else {
                return;
            };
            entry.durability.pending_from = Some(entry.summary().state);
            entry.body = RunBody::Settled {
                end: RunEnd::Failed(reason.clone()),
                at_ms: now_millis(),
            };
            write = self
                .durable
                .stage_upsert(LedgerEntry::from_run(entry), now_millis());
            let summary = entry.final_summary();
            let notice = entry.parent_run.is_none().then(|| WakeNotice::Settled {
                run: WakeRun {
                    run_id: entry.run.clone(),
                    title: entry.title.clone(),
                    agent_name: entry.identity.name.clone(),
                    agent_id: entry.identity.agent_id.clone(),
                    config_id: entry.identity.config_id.clone(),
                },
                state: summary.state,
                result: summary.result,
                error: summary.error,
                workspace: summary.workspace,
                graph_line: None,
            });
            (entry.root.clone(), entry.record(), notice)
        };
        let _ = self.persist_settled(std::slice::from_ref(run), write).await;
        log::warn!(
            "[orchestrator] run {} failed after the host restart",
            crate::logging::redact_session_id(run.as_str())
        );
        if let Some(owner) = owner {
            if let Err(error) = self
                .manager
                .upsert_subagent_record(owner, record, None)
                .await
            {
                log::warn!("[orchestrator] failed-resume card was not delivered: {error}");
            }
        }
        if let Some(notice) = notice {
            self.enqueue_and_deliver(root, notice);
        }
    }
}

/// Waits between retries of a ledger write the disk refused.
#[cfg(not(test))]
const SAVE_RETRY_DELAYS: [Duration; 3] = [
    Duration::from_secs(1),
    Duration::from_secs(2),
    Duration::from_secs(4),
];
#[cfg(test)]
const SAVE_RETRY_DELAYS: [Duration; 3] = [
    Duration::from_millis(5),
    Duration::from_millis(10),
    Duration::from_millis(20),
];

impl OrchestratorEngine {
    /// Write a staged snapshot; while the disk refuses it, retry with fresh
    /// snapshots of the whole store after [`SAVE_RETRY_DELAYS`]. A write
    /// that still fails is not forgotten: the transition stays in memory and
    /// every later ledger write (each one is the whole store) retries it.
    pub(super) async fn persist(&self, write: LedgerWrite) -> Result<(), String> {
        let mut saved = self.durable.commit(write);
        if !self.durable.is_read_only() {
            for delay in SAVE_RETRY_DELAYS {
                let Err(error) = &saved else { break };
                log::warn!(
                    "[orchestrator] run ledger write failed ({error}); retrying in {} ms",
                    delay.as_millis()
                );
                tokio::time::sleep(delay).await;
                saved = self.durable.commit(self.durable.snapshot_now());
            }
        }
        if let Err(error) = &saved {
            log::error!(
                "[orchestrator] run ledger write failed for good ({error}); the change \
                 stays in memory and the next ledger write retries it"
            );
        }
        saved
    }

    /// Write staged terminal transitions of `runs`, then publish them:
    /// clear their pending mark and wake their waiters. If the write still
    /// failed after the retries, waiters are not left hanging: they get
    /// the outcome with an error saying it was not saved and that a host
    /// restart may run the subagent again.
    pub(super) async fn persist_settled(
        &self,
        runs: &[RunId],
        write: LedgerWrite,
    ) -> Result<(), String> {
        let saved = self.persist(write).await;
        self.publish_settled(runs, &saved);
        saved
    }

    /// [`Self::persist_settled`] from a sync teardown: one attempt here; a
    /// refused write is retried, and its runs published, on a task. The
    /// dying driver gets its cards either way: its parent agent is gone.
    pub(super) fn persist_teardown(self: &Arc<Self>, write: LedgerWrite, settled: Vec<RunId>) {
        match self.durable.commit(write) {
            Ok(()) => self.publish_settled(&settled, &Ok(())),
            Err(error) => {
                log::warn!("[orchestrator] run ledger write failed at agent teardown: {error}");
                let engine = Arc::clone(self);
                self.handle.spawn(async move {
                    let saved = engine.persist(engine.durable.snapshot_now()).await;
                    engine.publish_settled(&settled, &saved);
                });
            }
        }
    }

    /// See [`Self::persist_settled`]. A run a `subagent_send` resumed in
    /// the meantime only loses its mark: its waiters wait for the new end.
    pub(super) fn publish_settled(&self, runs: &[RunId], saved: &Result<(), String>) {
        let mut waiters = Vec::new();
        {
            let mut ledger = self.ledger.lock();
            for run in runs {
                let Some(entry) = ledger.runs.get_mut(run) else {
                    continue;
                };
                if entry.durability.pending_from.take().is_none() || entry.is_live() {
                    continue;
                }
                entry.durability.save_error = saved.as_ref().err().map(|error| {
                    bounded(
                        &format!(
                            "this outcome could not be saved ({error}); after a host \
                             restart the subagent may run again"
                        ),
                        512,
                    )
                });
                waiters.append(&mut entry.waiters);
            }
        }
        for waiter in waiters {
            let _ = waiter.send(());
        }
    }

    /// End a still-interrupted run `cancelled`: fence off any host recovery
    /// already under way, write the ledger, then resolve its waiters. Its
    /// recovery task sees it is no longer interrupted and stops. Returns the
    /// card to send, when the run knows its parent agent; `None` when the
    /// run is not interrupted.
    pub(crate) async fn cancel_interrupted(
        &self,
        run: &RunId,
    ) -> Option<Option<(AgentId, crate::acp::subagents::Subagent)>> {
        let (card, write) = {
            let mut ledger = self.ledger.lock();
            // A recovery that already reserved the run is cancelled with it.
            if let Some(start) = ledger.starting.get(run) {
                start.cancel.cancel();
            }
            let entry = ledger.runs.get_mut(run).filter(|e| e.is_interrupted())?;
            entry.durability.recovery_epoch += 1;
            entry.durability.pending_from = Some(entry.summary().state);
            entry.body = RunBody::Settled {
                end: RunEnd::Cancelled,
                at_ms: now_millis(),
            };
            let write = self
                .durable
                .stage_upsert(LedgerEntry::from_run(entry), now_millis());
            let card = (!entry.parent_agent.0.is_empty())
                .then(|| (entry.parent_agent.clone(), entry.record()));
            (card, write)
        };
        let _ = self.persist_settled(std::slice::from_ref(run), write).await;
        log::info!(
            "[orchestrator] interrupted run {} cancelled",
            crate::logging::redact_session_id(run.as_str())
        );
        Some(card)
    }

    /// Cancel an interrupted run on a stop, and update its card when it
    /// knows its parent agent.
    pub(super) async fn stop_interrupted(
        self: &Arc<Self>,
        run: &RunId,
    ) -> crate::acp::orchestrator::StopOutcome {
        match self.cancel_interrupted(run).await {
            None => crate::acp::orchestrator::StopOutcome::AlreadyEnded,
            Some(card) => {
                if let Some((parent_agent, record)) = card {
                    let engine = self.clone();
                    self.handle.spawn(async move {
                        if let Err(error) = engine
                            .manager
                            .upsert_subagent_record(&parent_agent, record, None)
                            .await
                        {
                            log::warn!("[orchestrator] cancelled-run card failed: {error}");
                        }
                    });
                }
                crate::acp::orchestrator::StopOutcome::Sent
            }
        }
    }

    /// Cancel every interrupted run of `root` (its chat closed or was
    /// deleted), so none is resumed into it later. Returns how many.
    pub(crate) async fn cancel_interrupted_of_root(&self, root: &str) -> usize {
        let interrupted: Vec<RunId> = {
            let ledger = self.ledger.lock();
            ledger
                .runs
                .values()
                .filter(|entry| entry.root == root && entry.is_interrupted())
                .map(|entry| entry.run.clone())
                .collect()
        };
        for run in &interrupted {
            self.cancel_interrupted(run).await;
        }
        interrupted.len()
    }

    /// A parent chat was deleted: cancel its interrupted runs, then forget
    /// its finished runs, here and in the ledger file, so no task or result
    /// of a deleted chat stays behind.
    pub(crate) async fn chat_deleted(&self, root: &str) {
        let cancelled = self.cancel_interrupted_of_root(root).await;
        let forgotten = {
            let mut ledger = self.ledger.lock();
            let finished: Vec<RunId> = ledger
                .runs
                .values()
                .filter(|entry| {
                    entry.root == root
                        && !entry.is_live()
                        && entry.durability.pending_from.is_none()
                })
                .map(|entry| entry.run.clone())
                .collect();
            for run in &finished {
                ledger.remove(run);
            }
            finished.len()
        };
        if let Some(write) = self.durable.stage_remove_root(root) {
            let _ = self.persist(write).await;
        }
        if cancelled + forgotten > 0 {
            log::info!(
                "[orchestrator] chat {} deleted: cancelled {cancelled} interrupted run(s), \
                 forgot {forgotten} run(s)",
                crate::logging::redact_session_id(root)
            );
        }
    }
}

#[cfg(test)]
#[path = "durable_tests.rs"]
mod durable_tests;
