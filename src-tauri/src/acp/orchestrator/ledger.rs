//! The durable run ledger: one entry per orchestrated sub-agent run, kept in
//! `<data dir>/subagent-runs.json` so runs survive a host restart.
//!
//! The engine writes an entry on every state transition (live, settled,
//! interrupted, failed resume); this store is the file's one writer and
//! replaces it atomically under its own lock. At boot every entry still
//! `running` turns `interrupted` (see [`RunLedgerStore::interrupt_running`])
//! and the engine resumes it (`durable.rs`).
//!
//! Finished runs are kept for [`KEEP_FINISHED_MS`] or the newest
//! [`KEEP_FINISHED_MIN`], whichever keeps more.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use parking_lot::Mutex;
use serde::{Deserialize, Serialize};

use crate::acp::atomic_file;
use crate::acp::config::SessionId;
use crate::acp::orchestrator::run::{ChildRun, RunBody, RunCapture, RunEnd, RunId};
use crate::acp::subagents::{SubagentAgent, SubagentWorkspace};

pub const FILE_NAME: &str = "subagent-runs.json";
const SCHEMA_VERSION: u32 = 1;

/// Finished runs younger than this are kept (7 days).
pub(crate) const KEEP_FINISHED_MS: u64 = 7 * 24 * 60 * 60 * 1000;
/// At least this many finished runs are kept, however old.
pub(crate) const KEEP_FINISHED_MIN: usize = 500;
/// Longest result text kept on disk, tail-capped like the live capture.
pub(crate) const MAX_LEDGER_RESULT_CHARS: usize = 8_000;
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
}

impl LedgerEntry {
    /// The entry of a run as it stands. Store-owned fields
    /// (`continued_boot`, `resumes`) are merged in by [`RunLedgerStore::upsert`].
    pub(crate) fn from_run(run: &ChildRun) -> Self {
        let (state, ended_at, error) = match &run.body {
            RunBody::Settled { end, at_ms } => {
                let (state, error) = match end {
                    RunEnd::Completed => (LedgerState::Completed, None),
                    RunEnd::Cancelled => (LedgerState::Cancelled, None),
                    RunEnd::Failed(error) => (LedgerState::Failed, Some(error.clone())),
                    RunEnd::Interrupted => (LedgerState::Interrupted, None),
                };
                let ended = (state != LedgerState::Interrupted).then_some(*at_ms);
                (state, ended, error)
            }
            _ => (LedgerState::Running, None, None),
        };
        Self {
            run_id: run.run.0.clone(),
            root_chat_id: run.root.clone(),
            parent_session_id: run.parent_session_id.clone(),
            parent_run_id: run.parent_run.as_ref().map(|parent| parent.0.clone()),
            depth: run.depth,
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
        }
    }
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
}

/// The ledger file and its one writer.
pub(crate) struct RunLedgerStore {
    /// `None`: in memory only (a host without a data dir, tests).
    path: Option<PathBuf>,
    runs: Mutex<BTreeMap<String, LedgerEntry>>,
}

impl RunLedgerStore {
    /// Load `<data_dir>/subagent-runs.json`. A missing file is empty; a
    /// corrupt one is copied aside and the ledger starts empty.
    pub(crate) fn open(data_dir: &Path) -> Self {
        let path = data_dir.join(FILE_NAME);
        let runs = match std::fs::read(&path) {
            Ok(bytes) => match serde_json::from_slice::<LedgerFile>(&bytes) {
                Ok(file) if file.schema_version <= SCHEMA_VERSION => file.runs,
                Ok(file) => {
                    log::warn!(
                        "[orchestrator] run ledger schema {} is newer than {SCHEMA_VERSION}; \
                         starting empty",
                        file.schema_version
                    );
                    Vec::new()
                }
                Err(error) => {
                    let backup = atomic_file::backup_corrupt(&path, &bytes);
                    log::warn!(
                        "[orchestrator] run ledger is corrupt ({error}); starting empty \
                         (backup: {})",
                        backup.is_ok()
                    );
                    Vec::new()
                }
            },
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Vec::new(),
            Err(error) => {
                log::warn!("[orchestrator] run ledger unreadable: {error}");
                Vec::new()
            }
        };
        Self {
            path: Some(path),
            runs: Mutex::new(
                runs.into_iter()
                    .map(|entry| (entry.run_id.clone(), entry))
                    .collect(),
            ),
        }
    }

    #[cfg(test)]
    pub(crate) fn in_memory() -> Self {
        Self {
            path: None,
            runs: Mutex::new(BTreeMap::new()),
        }
    }

    /// Every entry, oldest start first.
    pub(crate) fn entries(&self) -> Vec<LedgerEntry> {
        let mut entries: Vec<LedgerEntry> = self.runs.lock().values().cloned().collect();
        entries.sort_by(|a, b| (a.started_at, &a.run_id).cmp(&(b.started_at, &b.run_id)));
        entries
    }

    #[cfg(test)]
    pub(crate) fn get(&self, run: &str) -> Option<LedgerEntry> {
        self.runs.lock().get(run).cloned()
    }

    /// Write `entry`, keeping the store-owned resume fields of the entry it
    /// replaces, then prune and save.
    pub(crate) fn upsert(&self, mut entry: LedgerEntry, now_ms: u64) {
        let mut runs = self.runs.lock();
        if let Some(previous) = runs.get(&entry.run_id) {
            entry.continued_boot = previous.continued_boot.clone();
            entry.resumes = previous.resumes;
        }
        runs.insert(entry.run_id.clone(), entry);
        prune(&mut runs, now_ms);
        self.save(&runs);
    }

    /// Forget a run that never became visible (an abandoned start).
    pub(crate) fn remove(&self, run: &str) {
        let mut runs = self.runs.lock();
        if runs.remove(run).is_some() {
            self.save(&runs);
        }
    }

    /// Boot: every entry still `running` becomes `interrupted`, saved in one
    /// write. Returns the interrupted entries (also ones a previous boot
    /// left interrupted), oldest start first.
    pub(crate) fn interrupt_running(&self, now_ms: u64) -> Vec<LedgerEntry> {
        let mut runs = self.runs.lock();
        let mut changed = 0;
        for entry in runs.values_mut() {
            if entry.state == LedgerState::Running {
                entry.state = LedgerState::Interrupted;
                changed += 1;
            }
        }
        prune(&mut runs, now_ms);
        if changed > 0 {
            self.save(&runs);
            log::info!("[orchestrator] run ledger: {changed} run(s) interrupted by the restart");
        }
        let mut interrupted: Vec<LedgerEntry> = runs
            .values()
            .filter(|entry| entry.state == LedgerState::Interrupted)
            .cloned()
            .collect();
        interrupted.sort_by_key(|entry| entry.started_at);
        interrupted
    }

    /// Claim the one continue prompt of `run` in boot `boot`, on disk
    /// before the prompt goes out, so a second resume in the same boot (or a
    /// crash mid-resume replayed by the same boot) sends nothing.
    pub(crate) fn claim_continue(&self, run: &str, boot: &str) -> ContinueClaim {
        let mut runs = self.runs.lock();
        let Some(entry) = runs.get_mut(run) else {
            return ContinueClaim::Skip;
        };
        if entry.state != LedgerState::Interrupted || entry.continued_boot.as_deref() == Some(boot)
        {
            return ContinueClaim::Skip;
        }
        if entry.resumes >= MAX_RESUMES {
            return ContinueClaim::Exhausted(entry.resumes);
        }
        entry.continued_boot = Some(boot.to_string());
        entry.resumes += 1;
        self.save(&runs);
        ContinueClaim::Send
    }

    fn save(&self, runs: &BTreeMap<String, LedgerEntry>) {
        let Some(path) = &self.path else { return };
        let file = LedgerFile {
            schema_version: SCHEMA_VERSION,
            runs: runs.values().cloned().collect(),
        };
        let bytes = match serde_json::to_vec(&file) {
            Ok(bytes) => bytes,
            Err(error) => {
                log::warn!("[orchestrator] run ledger could not be encoded: {error}");
                return;
            }
        };
        if let Err(error) = atomic_file::replace_private(path, &bytes) {
            if !std::fs::read(path).is_ok_and(|on_disk| on_disk == bytes) {
                log::warn!("[orchestrator] run ledger could not be saved: {error}");
            }
        }
    }
}

/// Drop finished runs older than [`KEEP_FINISHED_MS`], keeping at least the
/// newest [`KEEP_FINISHED_MIN`]. Running and interrupted runs are never
/// dropped.
pub(crate) fn prune(runs: &mut BTreeMap<String, LedgerEntry>, now_ms: u64) {
    let mut finished: Vec<(u64, String)> = runs
        .values()
        .filter(|entry| entry.state.is_finished())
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
