//! The durable run ledger: one entry per orchestrated sub-agent run, kept in
//! `<data dir>/subagent-runs.json` so runs survive a host restart.
//!
//! The engine writes an entry on every state transition (live, settled,
//! interrupted, failed resume); this store is the file's one writer. A
//! transition is staged and the file replaced after the run lock is
//! released, newest snapshot wins. An end is written before the run in
//! memory changes (persist, then apply; see `durable.rs`). At boot every entry still
//! `running` turns `interrupted` (see [`RunLedgerStore::interrupt_running`])
//! and the engine resumes it (`durable.rs`).
//!
//! Finished runs are kept for [`KEEP_FINISHED_MS`] or the newest
//! [`KEEP_FINISHED_MIN`], whichever keeps more.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use parking_lot::Mutex;
use serde::{Deserialize, Serialize};

use crate::acp::atomic_file;
use crate::acp::config::SessionId;
use crate::acp::orchestrator::run::{ChildRun, RunBody, RunCapture, RunEnd, RunId};
use crate::acp::subagents::{SubagentAgent, SubagentWorkspace};
use crate::acp::work_turn::WorkTurn;

pub const FILE_NAME: &str = "subagent-runs.json";
const SCHEMA_VERSION: u32 = 1;

/// Finished runs younger than this are kept (7 days).
pub(crate) const KEEP_FINISHED_MS: u64 = 7 * 24 * 60 * 60 * 1000;
/// At least this many finished runs are kept, however old.
pub(crate) const KEEP_FINISHED_MIN: usize = 500;
/// Longest result text kept on disk: the live capture's own cap, so a
/// result reads the same before and after a restart.
pub(crate) const MAX_LEDGER_RESULT_CHARS: usize = crate::acp::orchestrator::run::MAX_RESULT_CHARS;
/// Host restarts one run may survive before it is failed instead of resumed.
pub(crate) const MAX_RESUMES: u32 = 3;

/// The persisted state of one run.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum LedgerState {
    Running,
    Completed,
    Failed,
    Cancelled,
    /// The host stopped while the run was working; the engine resumes it.
    Interrupted,
}

impl LedgerState {
    pub(crate) fn is_finished(self) -> bool {
        matches!(self, Self::Completed | Self::Failed | Self::Cancelled)
    }
}

/// One run's ledger entry.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct LedgerEntry {
    pub(crate) run_id: String,
    /// The chat the run renders in (the parent chat).
    pub(crate) root_chat_id: String,
    /// The session that spawned the run (the chat, or a nested parent run's
    /// child session).
    pub(crate) parent_session_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) parent_run_id: Option<String>,
    pub(crate) depth: u8,
    /// The chat turn the run works for.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) work_turn: Option<String>,
    /// The child's ACP session (the child chat), reloaded on resume.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) child_session_id: Option<String>,
    pub(crate) child_cwd: String,
    pub(crate) agent: SubagentAgent,
    pub(crate) profile_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) model: Option<String>,
    pub(crate) title: String,
    pub(crate) task: String,
    pub(crate) workspace: SubagentWorkspace,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) base_commit: Option<String>,
    pub(crate) state: LedgerState,
    pub(crate) started_at: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) ended_at: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) result: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) error: Option<String>,
    /// The boot that last sent this run its continue prompt: a second
    /// resume in the same boot sends nothing.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) continued_boot: Option<String>,
    /// Continue prompts sent so far, one per host restart.
    #[serde(default)]
    pub(crate) resumes: u32,
    /// The run ended and its parent chat was not told yet: saved with the
    /// end, so the next boot sends the wake a crash dropped.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) owed_wake: Option<OwedWake>,
}

/// The wake a parent chat is owed for one end of a run.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct OwedWake {
    /// The end it reports. A resumed run ends again, and that is another debt.
    pub(crate) ended_at: u64,
    /// The turn it was last sent in, saved before the prompt went out. The
    /// next boot sends it under the same id, so a chat that already took the
    /// turn does not run it again.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) turn_id: Option<String>,
}

impl OwedWake {
    pub(crate) fn new(ended_at: u64) -> Self {
        Self {
            ended_at,
            turn_id: None,
        }
    }
}

impl LedgerEntry {
    /// The entry of a run as it stands. Store-owned fields
    /// (`continued_boot`, `resumes`) are merged in by [`RunLedgerStore::upsert`].
    pub(crate) fn from_run(run: &ChildRun) -> Self {
        let (state, ended_at, error) = match &run.body {
            RunBody::Settled { end, at_ms } => end_fields(end, *at_ms),
            _ => (LedgerState::Running, None, None),
        };
        Self {
            run_id: run.run.0.clone(),
            root_chat_id: run.root.clone(),
            parent_session_id: run.parent_session_id.clone(),
            parent_run_id: run.parent_run.as_ref().map(|parent| parent.0.clone()),
            depth: run.depth,
            work_turn: run.work.get(),
            child_session_id: run.session_id.as_ref().map(|session| session.0.clone()),
            child_cwd: run.child_cwd.clone(),
            agent: run.identity.clone(),
            profile_id: run.profile_id.clone(),
            model: run.model.clone(),
            title: run.title.clone(),
            task: run.task.clone(),
            workspace: run.workspace.clone(),
            base_commit: run.base_commit.clone(),
            state,
            started_at: run.created_ms,
            ended_at,
            result: run
                .result
                .as_deref()
                .map(|text| tail(text, MAX_LEDGER_RESULT_CHARS)),
            error,
            continued_boot: None,
            resumes: 0,
            owed_wake: None,
        }
    }

    /// The entry of `run` once `end` applies, built while the run in memory
    /// still holds its earlier state.
    pub(crate) fn ended(run: &ChildRun, end: &RunEnd, at_ms: u64, result: Option<&str>) -> Self {
        let (state, ended_at, error) = end_fields(end, at_ms);
        Self {
            state,
            ended_at,
            error,
            result: result.map(|text| tail(text, MAX_LEDGER_RESULT_CHARS)),
            ..Self::from_run(run)
        }
    }

    /// The in-memory run this entry restores after a restart. The parent
    /// agent is unknown until the parent chat has a live owner again, and
    /// the execution policy is resolved afresh on resume.
    pub(crate) fn to_run(&self) -> ChildRun {
        let at_ms = self.ended_at.unwrap_or(self.started_at);
        let end = match self.state {
            LedgerState::Completed => RunEnd::Completed,
            LedgerState::Cancelled => RunEnd::Cancelled,
            LedgerState::Failed => RunEnd::Failed(
                self.error
                    .clone()
                    .unwrap_or_else(|| "the subagent run failed".to_string()),
            ),
            LedgerState::Running | LedgerState::Interrupted => RunEnd::Interrupted,
        };
        ChildRun {
            run: RunId(self.run_id.clone()),
            root: self.root_chat_id.clone(),
            parent_agent: crate::acp::config::AgentId(String::new()),
            parent_session_id: self.parent_session_id.clone(),
            parent_run: self.parent_run_id.clone().map(RunId),
            depth: self.depth,
            work: WorkTurn::new(self.work_turn.clone()),
            identity: self.agent.clone(),
            profile_id: self.profile_id.clone(),
            execution_policy: None,
            child_cwd: self.child_cwd.clone(),
            session_id: self.child_session_id.clone().map(SessionId),
            title: self.title.clone(),
            task: self.task.clone(),
            model: self.model.clone(),
            created_ms: self.started_at,
            workspace: self.workspace.clone(),
            base_commit: self.base_commit.clone(),
            body: RunBody::Settled { end, at_ms },
            stop_origin: None,
            result: self.result.clone(),
            waiters: Vec::new(),
            capture: std::sync::Arc::new(RunCapture::default()),
            queued_prompts: std::collections::VecDeque::new(),
            durability: Default::default(),
        }
    }
}

/// The persisted state, end time and error of a run that ended with `end`.
fn end_fields(end: &RunEnd, at_ms: u64) -> (LedgerState, Option<u64>, Option<String>) {
    let (state, error) = match end {
        RunEnd::Completed => (LedgerState::Completed, None),
        RunEnd::Cancelled => (LedgerState::Cancelled, None),
        RunEnd::Failed(error) => (LedgerState::Failed, Some(error.clone())),
        RunEnd::Interrupted => (LedgerState::Interrupted, None),
    };
    let ended = (state != LedgerState::Interrupted).then_some(at_ms);
    (state, ended, error)
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct LedgerFile {
    schema_version: u32,
    runs: Vec<LedgerEntry>,
}

/// What [`RunLedgerStore::claim_continue`] decided.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum ContinueClaim {
    /// Send the continue prompt; the claim is on disk.
    Send,
    /// Already continued in this boot, or no longer interrupted.
    Skip,
    /// Too many restarts: fail the run instead.
    Exhausted(u32),
    /// The claim could not be written: send nothing, fail the run with
    /// this reason.
    Unsaved(String),
}

/// A ledger snapshot taken under the store's lock, written by
/// [`RunLedgerStore::commit`] after the caller released its own locks.
/// Snapshots are numbered: an older one never overwrites a newer one on
/// disk, so dropping one uncommitted is fine once a later one commits.
#[must_use = "commit the snapshot once the run lock is released"]
pub(crate) struct LedgerWrite {
    generation: u64,
    /// `Ok(None)`: an in-memory store, nothing to write.
    bytes: Result<Option<Vec<u8>>, String>,
}

impl LedgerWrite {
    pub(crate) fn generation(&self) -> u64 {
        self.generation
    }
}

struct Runs {
    entries: BTreeMap<String, LedgerEntry>,
    /// Bumped on every change; numbers the snapshots.
    generation: u64,
    /// Chats deleted in this boot: no entry of theirs is written again.
    deleted_roots: BTreeSet<String>,
}

/// The ledger file and its one writer.
pub(crate) struct RunLedgerStore {
    /// `None`: in memory only (a host without a data dir, tests).
    path: Option<PathBuf>,
    /// Why the file must not be written (it could not be read, or its
    /// corrupt bytes could not be set aside): the store works in memory
    /// and leaves the file as it is.
    read_only: Option<String>,
    runs: Mutex<Runs>,
    /// The generation of the newest snapshot on disk; serializes writes.
    written: Mutex<u64>,
    /// `written`, readable without waiting for a write in progress.
    on_disk: AtomicU64,
    /// Tests hold this to pause terminal writes (`save_ends`).
    #[cfg(test)]
    pub(crate) save_gate: tokio::sync::RwLock<()>,
}

impl RunLedgerStore {
    /// Load `<data_dir>/subagent-runs.json`. A missing file is empty; a
    /// corrupt one is copied aside and the ledger starts empty. A file that
    /// cannot be read, is from a newer schema, or is corrupt and could not
    /// be copied aside is never overwritten: the store stays read-only.
    pub(crate) fn open(data_dir: &Path) -> Self {
        Self::open_with(data_dir, atomic_file::backup_corrupt)
    }

    pub(crate) fn open_with(
        data_dir: &Path,
        backup: impl FnOnce(&Path, &[u8]) -> std::io::Result<PathBuf>,
    ) -> Self {
        let path = data_dir.join(FILE_NAME);
        let mut read_only = None;
        let runs = match std::fs::read(&path) {
            Ok(bytes) => match serde_json::from_slice::<LedgerFile>(&bytes) {
                Ok(file) if file.schema_version <= SCHEMA_VERSION => file.runs,
                Ok(file) => {
                    log::warn!(
                        "[orchestrator] run ledger schema {} is newer than {SCHEMA_VERSION}; \
                         keeping it untouched and running without a ledger",
                        file.schema_version
                    );
                    read_only = Some("the run ledger is from a newer Troupe".to_string());
                    Vec::new()
                }
                Err(error) => match backup(&path, &bytes) {
                    Ok(_) => {
                        log::warn!(
                            "[orchestrator] run ledger is corrupt ({error}); set aside, \
                             starting empty"
                        );
                        Vec::new()
                    }
                    Err(backup_error) => {
                        log::error!(
                            "[orchestrator] run ledger is corrupt ({error}) and could not be \
                             set aside ({backup_error}); leaving it untouched, runs are not \
                             saved until it is"
                        );
                        read_only = Some(
                            "the run ledger is corrupt and could not be set aside".to_string(),
                        );
                        Vec::new()
                    }
                },
            },
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Vec::new(),
            Err(error) => {
                log::warn!("[orchestrator] run ledger unreadable ({error}); leaving it untouched");
                read_only = Some(format!("the run ledger could not be read: {error}"));
                Vec::new()
            }
        };
        Self {
            path: Some(path),
            read_only,
            runs: Mutex::new(Runs {
                entries: runs
                    .into_iter()
                    .map(|entry| (entry.run_id.clone(), entry))
                    .collect(),
                generation: 0,
                deleted_roots: BTreeSet::new(),
            }),
            written: Mutex::new(0),
            on_disk: AtomicU64::new(0),
            #[cfg(test)]
            save_gate: tokio::sync::RwLock::new(()),
        }
    }

    #[cfg(test)]
    pub(crate) fn in_memory() -> Self {
        Self {
            path: None,
            read_only: None,
            runs: Mutex::new(Runs {
                entries: BTreeMap::new(),
                generation: 0,
                deleted_roots: BTreeSet::new(),
            }),
            written: Mutex::new(0),
            on_disk: AtomicU64::new(0),
            save_gate: tokio::sync::RwLock::new(()),
        }
    }

    /// Every entry, oldest start first.
    pub(crate) fn entries(&self) -> Vec<LedgerEntry> {
        let mut entries: Vec<LedgerEntry> = self.runs.lock().entries.values().cloned().collect();
        entries.sort_by(|a, b| (a.started_at, &a.run_id).cmp(&(b.started_at, &b.run_id)));
        entries
    }

    #[cfg(test)]
    pub(crate) fn get(&self, run: &str) -> Option<LedgerEntry> {
        self.runs.lock().entries.get(run).cloned()
    }

    /// Write `entry` now; see [`Self::stage_upsert`].
    #[cfg(test)]
    pub(crate) fn upsert(&self, entry: LedgerEntry, now_ms: u64) {
        let write = self.stage_upsert(entry, now_ms);
        self.commit_logged(write);
    }

    /// Put `entry` in the store and snapshot; see [`Self::stage_upserts`].
    pub(crate) fn stage_upsert(&self, entry: LedgerEntry, now_ms: u64) -> LedgerWrite {
        self.stage_upserts(vec![entry], now_ms)
    }

    /// Put `entries` in the store, keeping the store-owned resume fields of
    /// the entries they replace, and the wake owed for the same end. Then
    /// prune and snapshot. An entry of a deleted chat is dropped instead. The
    /// caller commits the snapshot after releasing its run lock.
    pub(crate) fn stage_upserts(&self, entries: Vec<LedgerEntry>, now_ms: u64) -> LedgerWrite {
        let mut runs = self.runs.lock();
        for mut entry in entries {
            if runs.deleted_roots.contains(&entry.root_chat_id) {
                runs.entries.remove(&entry.run_id);
                continue;
            }
            if let Some(previous) = runs.entries.get(&entry.run_id) {
                entry.continued_boot = previous.continued_boot.clone();
                entry.resumes = previous.resumes;
                let same_end = |owed: &OwedWake| Some(owed.ended_at) == entry.ended_at;
                if entry.owed_wake.is_none() {
                    entry.owed_wake = previous.owed_wake.clone().filter(same_end);
                }
            }
            runs.entries.insert(entry.run_id.clone(), entry);
        }
        prune(&mut runs.entries, now_ms);
        self.snapshot(&mut runs)
    }

    /// Forget every run of a deleted chat, and keep forgetting them: a run
    /// still live or ending writes nothing when it settles later.
    pub(crate) fn stage_remove_root(&self, root: &str) -> Option<LedgerWrite> {
        let mut runs = self.runs.lock();
        runs.deleted_roots.insert(root.to_string());
        let before = runs.entries.len();
        runs.entries.retain(|_, entry| entry.root_chat_id != root);
        (runs.entries.len() != before).then(|| self.snapshot(&mut runs))
    }

    /// Change the owed wakes `pick` names: to one sent in the turn `sent_in`,
    /// or to none, as the parent chat knows the outcome. `None` when nothing
    /// is owed for them.
    pub(crate) fn stage_owed(
        &self,
        pick: impl Fn(&LedgerEntry, &OwedWake) -> bool,
        sent_in: Option<&str>,
    ) -> Option<LedgerWrite> {
        let mut runs = self.runs.lock();
        let mut changed = false;
        for entry in runs.entries.values_mut() {
            let Some(owed) = entry.owed_wake.clone().filter(|owed| pick(entry, owed)) else {
                continue;
            };
            entry.owed_wake = sent_in.map(|turn_id| OwedWake {
                turn_id: Some(turn_id.to_string()),
                ..owed
            });
            changed = true;
        }
        changed.then(|| self.snapshot(&mut runs))
    }

    /// The generation of the newest snapshot on disk.
    pub(crate) fn on_disk(&self) -> u64 {
        self.on_disk.load(Ordering::Acquire)
    }

    /// A snapshot of the store as it is, to retry a failed write with.
    pub(crate) fn snapshot_now(&self) -> LedgerWrite {
        let mut runs = self.runs.lock();
        self.snapshot(&mut runs)
    }

    /// Whether every write is refused (see [`Self::open`]).
    pub(crate) fn is_read_only(&self) -> bool {
        self.read_only.is_some()
    }

    /// Forget a run that never became visible (an abandoned start).
    pub(crate) fn stage_remove(&self, run: &str) -> Option<LedgerWrite> {
        let mut runs = self.runs.lock();
        runs.entries.remove(run)?;
        Some(self.snapshot(&mut runs))
    }

    /// Boot: every entry still `running` becomes `interrupted`, saved in one
    /// write. Returns the interrupted entries (also ones a previous boot
    /// left interrupted), oldest start first.
    pub(crate) fn interrupt_running(&self, now_ms: u64) -> Vec<LedgerEntry> {
        let mut runs = self.runs.lock();
        let mut changed = 0;
        for entry in runs.entries.values_mut() {
            if entry.state == LedgerState::Running {
                entry.state = LedgerState::Interrupted;
                changed += 1;
            }
        }
        prune(&mut runs.entries, now_ms);
        let write = (changed > 0).then(|| self.snapshot(&mut runs));
        let mut interrupted: Vec<LedgerEntry> = runs
            .entries
            .values()
            .filter(|entry| entry.state == LedgerState::Interrupted)
            .cloned()
            .collect();
        drop(runs);
        if let Some(write) = write {
            self.commit_logged(write);
            log::info!("[orchestrator] run ledger: {changed} run(s) interrupted by the restart");
        }
        interrupted.sort_by_key(|entry| entry.started_at);
        interrupted
    }

    /// Claim the one continue prompt of `run` in boot `boot`, on disk
    /// before the prompt goes out, so a second resume in the same boot (or a
    /// crash mid-resume replayed by the same boot) sends nothing. A claim
    /// that did not reach the disk is [`ContinueClaim::Unsaved`]: nothing
    /// may be sent, or a restart would resume the run again uncounted.
    pub(crate) fn claim_continue(&self, run: &str, boot: &str) -> ContinueClaim {
        let write = {
            let mut runs = self.runs.lock();
            let Some(entry) = runs.entries.get_mut(run) else {
                return ContinueClaim::Skip;
            };
            if entry.state != LedgerState::Interrupted
                || entry.continued_boot.as_deref() == Some(boot)
            {
                return ContinueClaim::Skip;
            }
            if entry.resumes >= MAX_RESUMES {
                return ContinueClaim::Exhausted(entry.resumes);
            }
            entry.continued_boot = Some(boot.to_string());
            entry.resumes += 1;
            self.snapshot(&mut runs)
        };
        match self.commit(write) {
            Ok(()) => ContinueClaim::Send,
            Err(error) => {
                log::warn!("[orchestrator] run ledger: the continue claim was not saved: {error}");
                ContinueClaim::Unsaved(error)
            }
        }
    }

    fn snapshot(&self, runs: &mut Runs) -> LedgerWrite {
        runs.generation += 1;
        let bytes = match (&self.path, &self.read_only) {
            (None, _) => Ok(None),
            (Some(_), Some(reason)) => Err(reason.clone()),
            (Some(_), None) => serde_json::to_vec(&LedgerFile {
                schema_version: SCHEMA_VERSION,
                runs: runs.entries.values().cloned().collect(),
            })
            .map(Some)
            .map_err(|error| format!("the run ledger could not be encoded: {error}")),
        };
        LedgerWrite {
            generation: runs.generation,
            bytes,
        }
    }

    /// Write a snapshot unless a newer one is already on disk. Success means
    /// the replacement and its directory sync both completed: a file that
    /// reads back right after a failed sync is not durable, so it is an
    /// error (the claim path relies on this).
    pub(crate) fn commit(&self, write: LedgerWrite) -> Result<(), String> {
        let mut written = self.written.lock();
        if write.generation <= *written {
            return Ok(());
        }
        if let Some(bytes) = write.bytes? {
            let Some(path) = &self.path else {
                return Ok(());
            };
            atomic_file::replace_private(path, &bytes)
                .map_err(|error| format!("the run ledger could not be saved: {error}"))?;
        }
        *written = write.generation;
        self.on_disk.store(write.generation, Ordering::Release);
        Ok(())
    }

    /// [`Self::commit`] for a non-terminal transition, logging a failure.
    /// Nothing is lost by not retrying here: the change stays in memory and
    /// the next write (each one is the whole store) carries it. Terminal
    /// transitions go through the engine's retrying `save_ends`.
    pub(crate) fn commit_logged(&self, write: LedgerWrite) {
        if let Err(error) = self.commit(write) {
            log::error!("[orchestrator] {error}; the next ledger write retries it");
        }
    }
}

/// Drop finished runs older than [`KEEP_FINISHED_MS`], keeping at least the
/// newest [`KEEP_FINISHED_MIN`]. Running and interrupted runs are never
/// dropped, nor is one whose parent chat was not told yet.
pub(crate) fn prune(runs: &mut BTreeMap<String, LedgerEntry>, now_ms: u64) {
    let mut finished: Vec<(u64, String)> = runs
        .values()
        .filter(|entry| entry.state.is_finished() && entry.owed_wake.is_none())
        .map(|entry| {
            (
                entry.ended_at.unwrap_or(entry.started_at),
                entry.run_id.clone(),
            )
        })
        .collect();
    if finished.len() <= KEEP_FINISHED_MIN {
        return;
    }
    // Newest first; the first KEEP_FINISHED_MIN always stay.
    finished.sort_by(|a, b| b.cmp(a));
    let cutoff = now_ms.saturating_sub(KEEP_FINISHED_MS);
    for (ended, id) in finished.into_iter().skip(KEEP_FINISHED_MIN) {
        if ended < cutoff {
            runs.remove(&id);
        }
    }
}

/// The last `max` characters of `text`.
fn tail(text: &str, max: usize) -> String {
    let count = text.chars().count();
    if count <= max {
        return text.to_string();
    }
    text.chars().skip(count - max).collect()
}

#[cfg(test)]
#[path = "ledger_tests.rs"]
mod ledger_tests;
