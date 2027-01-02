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
//!
//! The wake of every end is owed in the ledger, saved with the end, until the
//! chat took it: the next boot sends those a crash dropped, one turn per
//! chat, and one already sent under the turn id it had.
//!
//! Every end is persisted, then applied ([`PendingEnd`]): its ledger entry
//! is written while the run in memory keeps its earlier state, and only
//! then do readers, waiters, the task graph, cards and wakes see it. So no
//! caller learns an outcome a crash could undo.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

use tokio_util::sync::CancellationToken;

use crate::acp::config::{AgentConfig, AgentId, SessionId};
use crate::acp::orchestrator::engine::OrchestratorEngine;
use crate::acp::orchestrator::ledger::{
    ContinueClaim, LedgerEntry, LedgerState, LedgerWrite, OwedWake,
};
use crate::acp::orchestrator::lifecycle::now_millis;
use crate::acp::orchestrator::profiles::SubagentProfile;
use crate::acp::orchestrator::run::{
    bounded, CallerRef, ChildRun, RunEnd, RunId, RunLedger, RunSummary, SaveWarning, SendRequest,
    StopOrigin,
};
use crate::acp::orchestrator::send::HostResume;
use crate::acp::orchestrator::tasks::TaskRunOutcome;
use crate::acp::orchestrator::wake::{WakeNotice, WakeRun};
use crate::acp::subagents::Subagent;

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

    /// Boot: queue the wakes the last host still owed, those of a chat
    /// together. They go out after the first retry delay, once the rest of
    /// the host is up, or with the chat's own next turn end.
    pub(crate) fn resend_owed_wakes(self: &Arc<Self>) {
        let mut chats: BTreeMap<String, Vec<WakeNotice>> = BTreeMap::new();
        for entry in self.durable.entries() {
            // Not from the engine's own ledger, which keeps few ended runs.
            let run = entry.to_run();
            let Some(owed) = entry.owed_wake else {
                continue;
            };
            let summary = run.summary(self.durable.on_disk());
            let notice = settled_notice(&run, summary, Some(owed));
            chats.entry(entry.root_chat_id).or_default().push(notice);
        }
        for (root, notices) in chats {
            log::info!(
                "[orchestrator] {} run(s) ended before the restart and chat {} was not told; \
                 sending the wake again",
                notices.len(),
                crate::logging::redact_session_id(&root)
            );
            self.enqueue_for_retry(root, notices);
        }
    }

    /// The parent chats know the outcome of `ends` (run id, ended at).
    pub(super) fn clear_owed_wakes(&self, ends: &[(String, u64)]) {
        self.forget_owed(|entry, owed| is_one_of(ends, entry, owed));
    }

    /// Save that the owed wakes of `ends` go out in the turn `turn_id`. An
    /// error means a crash could send them again under another id. A ledger
    /// that is never written owes the next boot nothing, so there is none.
    pub(super) fn note_wake_turn(
        &self,
        ends: &[(String, u64)],
        turn_id: &str,
    ) -> Result<(), String> {
        let staged = self
            .durable
            .stage_owed(|entry, owed| is_one_of(ends, entry, owed), Some(turn_id));
        match staged {
            Some(write) if !self.durable.is_read_only() => self.durable.commit(write),
            _ => Ok(()),
        }
    }

    /// A closed chat is told nothing more.
    pub(super) fn forget_owed_wakes_of(&self, root: &str) {
        self.forget_owed(|entry, _| entry.root_chat_id == root);
    }

    /// The parent read the outcome `read` with a tool: no wake reports it. A
    /// run that was resumed since has another end, which still wakes.
    pub(super) fn outcome_read(&self, root: &str, read: &RunSummary) {
        let work = {
            let ledger = self.ledger.lock();
            let is_newest = ledger.runs.get(&read.run).is_none_or(|entry| {
                entry.summary(self.durable.on_disk()).ended_at == read.ended_at
            });
            if is_newest {
                self.wake.acknowledge(root, &read.run);
            }
            let entry = ledger.runs.get(&read.run);
            let of_chat = entry.filter(|entry| entry.parent_session_id == root);
            of_chat.and_then(|entry| entry.work.get())
        };
        // The chat may go on with it in a turn that is for something else.
        if let Some(turn) = work {
            crate::crew::rooms::reports_to(root, &turn);
        }
        self.forget_owed(|entry, owed| {
            entry.run_id == read.run.0 && read.ended_at == Some(owed.ended_at)
        });
    }

    /// Nothing is owed any more for the wakes `pick` names.
    pub(super) fn forget_owed(&self, pick: impl Fn(&LedgerEntry, &OwedWake) -> bool) {
        if let Some(write) = self.durable.stage_owed(pick, None) {
            self.durable.commit_logged(write);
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
        let Some((root, parent_session, profile_id, model, task, epoch)) = self
            .ledger
            .lock()
            .runs
            .get(run)
            .filter(|entry| entry.is_interrupted())
            .map(|entry| {
                (
                    entry.root.clone(),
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
        let policy = match self.restored_policy(&profile_id, model, (&owner, &root)) {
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
        (owner, root): (&AgentId, &str),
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
            .resolve_under(&profile.agent_id, None, owner, root)
            .map_err(|error| error.to_string())?;
        let model = model.or_else(|| profile.model.clone());
        Ok((config, profile, model))
    }

    /// End a still-interrupted run `failed` with `reason`: write the
    /// ledger, then resolve its waiters, update its card when the parent
    /// chat has an owner, and wake a depth-1 run's parent chat.
    pub(crate) async fn fail_interrupted(
        self: &Arc<Self>,
        run: &RunId,
        owner: Option<&AgentId>,
        reason: &str,
    ) {
        let end = RunEnd::Failed(bounded(reason, 512));
        let begun = {
            let mut ledger = self.ledger.lock();
            let entry = ledger.runs.get_mut(run).filter(|e| e.is_interrupted());
            entry.and_then(|entry| {
                let result = entry.result.clone();
                let (pending, mut record) = PendingEnd::begin(entry, end, now_millis(), result)?;
                if wakes_parent(entry, &pending.end) {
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
        let (root, record, notice) = {
            let mut ledger = self.ledger.lock();
            let Some(applied) = self.apply_end(&mut ledger, &pending, warning) else {
                return;
            };
            let Some(entry) = ledger.runs.get(run) else {
                return;
            };
            let notice = wakes_parent(entry, &pending.end)
                .then(|| settled_notice(entry, applied.summary.clone(), owed));
            let staged = (entry.root.clone(), entry.record(), notice);
            applied.wake();
            staged
        };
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
        } else {
            // The chat closed while the end was being saved.
            self.clear_owed_wakes(&[(run.0.clone(), pending.at_ms)]);
        }
    }
}

fn is_one_of(ends: &[(String, u64)], entry: &LedgerEntry, owed: &OwedWake) -> bool {
    ends.iter()
        .any(|(run, ended_at)| *run == entry.run_id && *ended_at == owed.ended_at)
}

/// Whether the parent chat of `run` is woken for its end `end`: a stop the
/// parent or the user asked for is no news, nor is one of a closed chat or of a
/// stopped job.
pub(super) fn wakes_parent(run: &ChildRun, end: &RunEnd) -> bool {
    let is_news = match (end, run.stop_origin) {
        (_, Some(StopOrigin::ChatClosed | StopOrigin::JobStopped)) => false,
        (RunEnd::Completed | RunEnd::Failed(_) | RunEnd::Interrupted, _) => true,
        (RunEnd::Cancelled, None) => true,
        (RunEnd::Cancelled, Some(StopOrigin::Parent | StopOrigin::User)) => false,
    };
    is_news && run.parent_run.is_none()
}

/// The wake notice of a run that ended.
pub(super) fn settled_notice(
    entry: &ChildRun,
    summary: RunSummary,
    owed: Option<OwedWake>,
) -> WakeNotice {
    WakeNotice::Settled {
        run: WakeRun {
            run_id: entry.run.clone(),
            title: entry.title.clone(),
            agent_name: entry.identity.name.clone(),
            agent_id: entry.identity.agent_id.clone(),
            config_id: entry.identity.config_id.clone(),
            work: entry.work.clone(),
        },
        state: summary.state,
        result: summary.result,
        error: summary.error,
        workspace: summary.workspace,
        graph_line: None,
        owed,
    }
}

/// An end whose ledger entry is built but not applied: step 1 of persist,
/// then apply. The run keeps its earlier state until `apply_end` runs with
/// this end's transition.
pub(super) struct PendingEnd {
    pub(super) run: RunId,
    pub(super) transition: u64,
    pub(super) end: RunEnd,
    pub(super) at_ms: u64,
    result: Option<String>,
}

/// An applied end's outcome and the waiters it resolves.
#[must_use = "wake the waiters once the end is fully applied"]
pub(super) struct Applied {
    pub(super) summary: RunSummary,
    waiters: Vec<tokio::sync::oneshot::Sender<RunSummary>>,
}

impl Applied {
    /// Resolve every waiter with this end's outcome.
    pub(super) fn wake(self) {
        for waiter in self.waiters {
            let _ = waiter.send(self.summary.clone());
        }
    }
}

impl PendingEnd {
    /// Under the run lock: claim the run's next end and build its ledger
    /// entry from the run as it is now. `None` when another end's write is
    /// already out (the first end wins).
    pub(super) fn begin(
        entry: &mut ChildRun,
        end: RunEnd,
        at_ms: u64,
        result: Option<String>,
    ) -> Option<(Self, LedgerEntry)> {
        let transition = entry.durability.begin_end()?;
        let record = LedgerEntry::ended(entry, &end, at_ms, result.as_deref());
        let pending = Self {
            run: entry.run.clone(),
            transition,
            end,
            at_ms,
            result,
        };
        Some((pending, record))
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

    /// Step 2 of an end, outside the run lock: write `records` with the
    /// retries of [`Self::persist`]. Returns the warning to apply with when
    /// the write still failed: waiters are not left hanging, they get the
    /// outcome marked not saved.
    pub(super) async fn save_ends(&self, records: Vec<LedgerEntry>) -> Option<SaveWarning> {
        #[cfg(test)]
        let _paused = self.durable.save_gate.read().await;
        let write = self.durable.stage_upserts(records, now_millis());
        let generation = write.generation();
        let error = self.persist(write).await.err()?;
        Some(save_warning(generation, &error))
    }

    /// Step 3 of an end, under the run lock: settle the run. The caller
    /// updates the task graph and stages cards and wakes from the same lock,
    /// then resolves the waiters with [`Applied::wake`]. `None` when the run
    /// is no longer at this end's transition: the stale apply changes nothing.
    pub(super) fn apply_end(
        &self,
        ledger: &mut RunLedger,
        pending: &PendingEnd,
        warning: Option<SaveWarning>,
    ) -> Option<Applied> {
        let Some(entry) = ledger
            .runs
            .get_mut(&pending.run)
            .filter(|entry| entry.durability.ending == Some(pending.transition))
        else {
            log::info!(
                "[orchestrator] run {} moved on; a stale end was dropped",
                crate::logging::redact_session_id(pending.run.as_str())
            );
            return None;
        };
        entry.durability.ending = None;
        entry.settle(pending.end.clone(), pending.at_ms);
        entry.result = pending.result.clone();
        entry.durability.save_warning = warning;
        Some(Applied {
            summary: entry.summary(self.durable.on_disk()),
            waiters: std::mem::take(&mut entry.waiters),
        })
    }

    /// Steps 2 and 3 for a sync teardown (`on_agent_gone`): one write here.
    /// When it lands, the ends apply now and their cards go back to the
    /// dying driver. A refused write is retried on a task and its ends apply
    /// after it; their cards are not sent, as the parent agent is gone.
    pub(super) fn end_at_teardown(
        self: &Arc<Self>,
        pending: Vec<PendingEnd>,
        records: Vec<LedgerEntry>,
    ) -> Vec<(Subagent, Option<String>)> {
        if pending.is_empty() {
            return Vec::new();
        }
        let write = self.durable.stage_upserts(records, now_millis());
        let generation = write.generation();
        match self.durable.commit(write) {
            Ok(()) => self.apply_teardown(&pending, None),
            Err(error) => {
                log::warn!("[orchestrator] run ledger write failed at agent teardown: {error}");
                let engine = Arc::clone(self);
                self.handle.spawn(async move {
                    let warning = engine
                        .persist(engine.durable.snapshot_now())
                        .await
                        .err()
                        .map(|error| save_warning(generation, &error));
                    let late = engine.apply_teardown(&pending, warning).len();
                    log::info!(
                        "[orchestrator] {late} run end(s) applied after the teardown; \
                         their parent agent is gone, so no card was sent"
                    );
                });
                Vec::new()
            }
        }
    }

    fn apply_teardown(
        &self,
        pending: &[PendingEnd],
        warning: Option<SaveWarning>,
    ) -> Vec<(Subagent, Option<String>)> {
        let mut ledger = self.ledger.lock();
        let mut cards = Vec::new();
        let mut roots = std::collections::BTreeSet::new();
        for end in pending {
            let Some(applied) = self.apply_end(&mut ledger, end, warning.clone()) else {
                continue;
            };
            let Some(entry) = ledger.runs.get(&end.run) else {
                continue;
            };
            let (_, record, content) = crate::acp::orchestrator::lifecycle::settle_card(entry);
            cards.push((record, content));
            let root = entry.root.clone();
            self.note_task_graph_settle(
                &root,
                &end.run,
                TaskRunOutcome::Cancelled { at_ms: end.at_ms },
            );
            roots.insert(root);
            applied.wake();
        }
        for root in roots {
            ledger.evict_settled(&root);
        }
        cards
    }

    /// End a still-interrupted run `cancelled`: fence off any host recovery
    /// already under way, write the ledger, then resolve its waiters. Its
    /// recovery task sees it is no longer interrupted and stops. Returns the
    /// card to send, when the run knows its parent agent; `None` when the
    /// run is not interrupted, or another end of it is being saved.
    pub(crate) async fn cancel_interrupted(
        &self,
        run: &RunId,
    ) -> Option<Option<(AgentId, Subagent)>> {
        let (pending, record) = {
            let mut ledger = self.ledger.lock();
            // A recovery that already reserved the run is cancelled with it.
            if let Some(start) = ledger.starting.get(run) {
                start.cancel.cancel();
            }
            let entry = ledger.runs.get_mut(run).filter(|e| e.is_interrupted())?;
            // The fence goes up before the write.
            entry.durability.recovery_epoch += 1;
            let result = entry.result.clone();
            PendingEnd::begin(entry, RunEnd::Cancelled, now_millis(), result)?
        };
        let warning = self.save_ends(vec![record]).await;
        let card = {
            let mut ledger = self.ledger.lock();
            let applied = self.apply_end(&mut ledger, &pending, warning)?;
            let card = ledger
                .runs
                .get(run)
                .filter(|entry| !entry.parent_agent.0.is_empty())
                .map(|entry| (entry.parent_agent.clone(), entry.record()));
            applied.wake();
            card
        };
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
    /// of a deleted chat stays behind. A run of it still live or ending is
    /// not written again when it settles (the ledger remembers the chat).
    pub(crate) async fn chat_deleted(&self, root: &str) {
        let cancelled = self.cancel_interrupted_of_root(root).await;
        let forgotten = {
            let mut ledger = self.ledger.lock();
            let finished: Vec<RunId> = ledger
                .runs
                .values()
                .filter(|entry| {
                    entry.root == root && !entry.is_live() && entry.durability.ending.is_none()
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

fn save_warning(generation: u64, error: &str) -> SaveWarning {
    SaveWarning {
        generation,
        message: bounded(
            &format!(
                "this outcome could not be saved ({error}); after a host restart the \
                 subagent may run again"
            ),
            512,
        ),
    }
}

#[cfg(test)]
#[path = "durable_tests.rs"]
mod durable_tests;
