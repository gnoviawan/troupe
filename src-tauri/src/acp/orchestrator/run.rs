//! The run types and the ledger: one [`ChildRun`] per orchestrated
//! subagent, keyed by its host-minted [`RunId`], with pure state
//! transitions only. The engine (`engine.rs`) owns the ledger and every
//! side effect.

use std::collections::{BTreeMap, HashMap, VecDeque};
use std::sync::Arc;

use tokio::sync::oneshot;

use crate::acp::config::{AgentId, SessionId};
use crate::acp::subagents::{
    Subagent, SubagentAgent, SubagentCaps, SubagentEnd, SubagentEndReason, SubagentSource,
    SubagentState, SubagentStop, SubagentTranscript, SubagentUsage, SubagentWorkspace,
    SubagentWorkspaceMode, MAX_TEXT_CHARS,
};
use crate::acp::work_turn::WorkTurn;

/// Settled runs kept per chat; the durable chat history outlives the entry.
const MAX_SETTLED_PER_CHAT: usize = 64;

/// Host-minted run id, `sub-<12 hex>`: wide enough that an id is never
/// reused, though the in-memory ledger forgets evicted runs (the durable
/// ledger, `ledger.rs`, keeps them across restarts for a while). Also the
/// record id the renderer stops and looks up; the dispatch tool call id is
/// `termul-subagent:<run id>`.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct RunId(pub String);

impl RunId {
    pub(crate) fn mint() -> Self {
        Self(format!(
            "sub-{}",
            &uuid::Uuid::new_v4().simple().to_string()[..12]
        ))
    }

    pub(crate) fn as_str(&self) -> &str {
        &self.0
    }

    /// The dispatch tool call id of this run.
    pub(crate) fn dispatch_id(&self) -> String {
        format!("termul-subagent:{}", self.0)
    }
}

/// How a run ended. The first settle wins.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum RunEnd {
    Completed,
    Cancelled,
    Failed(String),
    /// The host stopped while the run worked (restored from the durable
    /// ledger at boot). Not terminal: the engine resumes it.
    Interrupted,
}

/// Why an interrupted run is not running, as status and the card report it.
pub(crate) const INTERRUPTED_ERROR: &str =
    "the host restarted while this subagent was working; Troupe is resuming it";

/// Who asked to stop a run before it settled, so the wake policy knows whether
/// a `Cancelled` settle was requested by the parent, the user, or a closing
/// chat rather than cancelled externally.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum StopOrigin {
    /// The parent agent called `subagent_stop` (or abandoned `subagent_start`).
    Parent,
    /// The user clicked Stop in the UI.
    User,
    /// The root chat closed.
    ChatClosed,
    /// A person stopped the job the run worked for (`stop_work.rs`).
    JobStopped,
}

impl StopOrigin {
    /// Nobody is told anything more of the run, however it ends.
    pub(crate) const fn tells_nobody(self) -> bool {
        matches!(self, Self::ChatClosed | Self::JobStopped)
    }
}

impl RunEnd {
    fn reason(&self) -> SubagentEndReason {
        match self {
            Self::Completed => SubagentEndReason::Completed,
            Self::Cancelled => SubagentEndReason::Cancelled,
            Self::Failed(_) => SubagentEndReason::Failed,
            Self::Interrupted => SubagentEndReason::Unexplained,
        }
    }
}

/// Follow-up prompts queued per live run before `subagent_send` refuses with `busy`.
pub(crate) const MAX_QUEUED_PROMPTS: usize = 8;

/// A follow-up prompt queued on a live run, delivered when the current turn ends.
#[derive(Debug, Clone)]
pub(crate) struct QueuedPrompt {
    pub(crate) message: String,
    pub(crate) sender: String,
}

/// One run's state machine.
#[derive(Debug, Clone)]
pub(crate) enum RunBody {
    /// Spawned, no session yet; capacity held.
    Spawning {
        child_agent: AgentId,
    },
    Live {
        child_agent: AgentId,
        session: SessionId,
        awaiting_permission: bool,
    },
    /// A stop was requested; the cancel is out, with a force-kill backstop.
    Stopping {
        child_agent: AgentId,
        session: SessionId,
        since_ms: u64,
    },
    /// Turn ended with no queued prompt; shutting down the child driver before
    /// settling so a subsequent `subagent_send` resume cannot race teardown.
    Settling {
        child_agent: AgentId,
        session: SessionId,
    },
    Settled {
        end: RunEnd,
        at_ms: u64,
    },
}

/// Longest result text kept, tail-capped.
pub(crate) const MAX_RESULT_CHARS: usize = 32_768;

/// The run's live capture: what the watcher sink collected from the child.
#[derive(Default)]
pub(crate) struct RunCapture {
    inner: parking_lot::Mutex<CaptureState>,
}

#[derive(Default)]
struct CaptureState {
    text: String,
    tool_uses: u64,
    usage: Option<crate::acp::opencode_turn::TurnUsage>,
}

impl RunCapture {
    pub(crate) fn note_chunk(&self, text: &str) {
        let mut capture = self.inner.lock();
        capture.text.push_str(text);
        let overflow = capture
            .text
            .chars()
            .count()
            .saturating_sub(MAX_RESULT_CHARS);
        if overflow > 0 {
            let cut = capture
                .text
                .char_indices()
                .nth(overflow)
                .map_or(capture.text.len(), |(index, _)| index);
            capture.text.replace_range(..cut, "");
        }
    }

    pub(crate) fn note_tool_call(&self) {
        self.inner.lock().tool_uses += 1;
    }

    pub(crate) fn result_text(&self) -> String {
        self.inner.lock().text.clone()
    }

    /// Clear captured text at the start of a follow-up turn while keeping
    /// cumulative `tool_uses`.
    pub(crate) fn clear_text(&self) {
        self.inner.lock().text.clear();
    }
}

/// What the durable ledger holds of a run's transitions. An end is
/// persisted, then applied: while its write is out, the run keeps its
/// earlier state and nothing starts a new turn on it.
#[derive(Debug, Default, Clone)]
pub(crate) struct RunDurability {
    /// Numbers the run's ends; an apply goes ahead only for the number its
    /// write was staged with.
    pub(crate) transition: u64,
    /// The number of the end whose write is out, if any.
    pub(crate) ending: Option<u64>,
    /// The last end could not be saved, even after retries.
    pub(crate) save_warning: Option<SaveWarning>,
    /// Bumped when an interrupted run is cancelled: a host recovery that
    /// read an older value must not resume it.
    pub(crate) recovery_epoch: u64,
}

impl RunDurability {
    /// Claim the next end. `None` while another end's write is out: the
    /// first end wins.
    pub(crate) fn begin_end(&mut self) -> Option<u64> {
        if self.ending.is_some() {
            return None;
        }
        self.transition += 1;
        self.ending = Some(self.transition);
        self.ending
    }

    /// The warning, unless a ledger write of generation `on_disk` or newer
    /// has landed since: every write is the whole store, so it carried the end.
    fn save_warning(&self, on_disk: u64) -> Option<String> {
        self.save_warning
            .as_ref()
            .filter(|warning| warning.generation > on_disk)
            .map(|warning| warning.message.clone())
    }
}

/// An end whose ledger write failed for good.
#[derive(Debug, Clone)]
pub(crate) struct SaveWarning {
    /// The ledger generation that staged the end.
    pub(crate) generation: u64,
    pub(crate) message: String,
}

/// One orchestrated child run. The record is derived ([`ChildRun::record`]),
/// never synced: state comes from the body, identity, workspace and result
/// are carried.
pub(crate) struct ChildRun {
    pub(crate) run: RunId,
    /// The chat the run renders in (the caller's root session).
    pub(crate) root: String,
    /// The driver that receives the cards (the root chat's agent).
    pub(crate) parent_agent: AgentId,
    /// The session that spawned this run (the chat or a nested parent run).
    pub(crate) parent_session_id: String,
    /// The spawning run, for nesting.
    pub(crate) parent_run: Option<RunId>,
    /// 1 = the chat's agent spawned it directly.
    pub(crate) depth: u8,
    /// The chat turn the run works for.
    pub(crate) work: WorkTurn,
    pub(crate) identity: SubagentAgent,
    /// Profile id resolved at start; re-checked against current settings on resume.
    pub(crate) profile_id: String,
    pub(crate) execution_policy: Option<(
        crate::acp::config::AgentConfig,
        super::profiles::SubagentProfile,
        Option<String>,
    )>,
    /// Working directory the child session ran in (worktree path or shared cwd).
    pub(crate) child_cwd: String,
    /// Kept ACP session id so `subagent_send` can reload the session after settle.
    pub(crate) session_id: Option<SessionId>,
    pub(crate) title: String,
    pub(crate) task: String,
    pub(crate) model: Option<String>,
    pub(crate) created_ms: u64,
    pub(crate) workspace: SubagentWorkspace,
    /// The snapshot commit a worktree run started from; the settle diff is
    /// taken against it. Absent for shared runs and empty repositories.
    pub(crate) base_commit: Option<String>,
    pub(crate) body: RunBody,
    pub(crate) stop_origin: Option<StopOrigin>,
    pub(crate) result: Option<String>,
    /// Resolved with the outcome of the end that wakes them.
    pub(crate) waiters: Vec<oneshot::Sender<RunSummary>>,
    pub(crate) capture: Arc<RunCapture>,
    /// Follow-up prompts queued while the run is live, delivered FIFO when the
    /// current turn ends.
    pub(crate) queued_prompts: VecDeque<QueuedPrompt>,
    pub(crate) durability: RunDurability,
}

impl ChildRun {
    pub(crate) fn session(&self) -> Option<&SessionId> {
        match &self.body {
            RunBody::Live { session, .. }
            | RunBody::Stopping { session, .. }
            | RunBody::Settling { session, .. } => Some(session),
            RunBody::Spawning { .. } | RunBody::Settled { .. } => None,
        }
    }

    pub(crate) fn child_agent(&self) -> Option<&AgentId> {
        match &self.body {
            RunBody::Spawning { child_agent }
            | RunBody::Live { child_agent, .. }
            | RunBody::Stopping { child_agent, .. }
            | RunBody::Settling { child_agent, .. } => Some(child_agent),
            RunBody::Settled { .. } => None,
        }
    }

    /// The run's observable state.
    pub(crate) fn state(&self) -> RunState {
        match &self.body {
            RunBody::Spawning { .. } | RunBody::Stopping { .. } | RunBody::Settling { .. } => {
                RunState::Running
            }
            RunBody::Live {
                awaiting_permission,
                ..
            } => {
                if *awaiting_permission {
                    RunState::RequiresAction
                } else {
                    RunState::Running
                }
            }
            RunBody::Settled { end, .. } => match end {
                RunEnd::Completed => RunState::Completed,
                RunEnd::Cancelled => RunState::Cancelled,
                RunEnd::Failed(_) => RunState::Failed,
                RunEnd::Interrupted => RunState::Interrupted,
            },
        }
    }

    pub(crate) fn is_live(&self) -> bool {
        !matches!(self.body, RunBody::Settled { .. })
    }

    /// Restored at boot and waiting to be resumed.
    pub(crate) fn is_interrupted(&self) -> bool {
        matches!(
            self.body,
            RunBody::Settled {
                end: RunEnd::Interrupted,
                ..
            }
        )
    }

    /// Settle a live or interrupted run: the first caller wins, so a
    /// repeated end report changes nothing.
    pub(crate) fn settle(&mut self, end: RunEnd, now_ms: u64) -> bool {
        if !self.is_live() && !self.is_interrupted() {
            return false;
        }
        self.queued_prompts.clear();
        self.body = RunBody::Settled { end, at_ms: now_ms };
        true
    }

    /// Move a live run into `Stopping` (the cancel is going out). Returns
    /// the cancel target, or `None` when the run is already stopping,
    /// settling, spawning (the lease drop stops it), settled, or its end is
    /// being saved.
    pub(crate) fn begin_stop(&mut self, now_ms: u64) -> Option<(AgentId, SessionId)> {
        if self.durability.ending.is_some() {
            return None;
        }
        match std::mem::replace(
            &mut self.body,
            RunBody::Settled {
                end: RunEnd::Cancelled,
                at_ms: now_ms,
            },
        ) {
            RunBody::Live {
                child_agent,
                session,
                ..
            } => {
                self.queued_prompts.clear();
                self.body = RunBody::Stopping {
                    child_agent: child_agent.clone(),
                    session: session.clone(),
                    since_ms: now_ms,
                };
                Some((child_agent, session))
            }
            other => {
                self.body = other;
                None
            }
        }
    }

    /// Set (or clear) the awaiting-permission flag of a live run. Returns
    /// true when the flag changed.
    pub(crate) fn set_awaiting(&mut self, awaiting: bool) -> bool {
        let RunBody::Live {
            awaiting_permission,
            ..
        } = &mut self.body
        else {
            return false;
        };
        if *awaiting_permission == awaiting {
            return false;
        }
        *awaiting_permission = awaiting;
        true
    }

    /// The run's usage, merging what the watcher captured. Only OpenCode
    /// reports the tokens of its turns.
    pub(crate) fn usage(&self) -> Option<SubagentUsage> {
        let duration = match &self.body {
            RunBody::Settled { at_ms, .. } => at_ms.saturating_sub(self.created_ms),
            _ => 0,
        };
        let usage = SubagentUsage {
            tool_uses: Some(self.capture.tool_uses()),
            duration_ms: Some(duration),
            ..self.capture.tokens()
        };
        (usage != SubagentUsage::default()).then_some(usage)
    }

    /// The derived record. Never synced: the engine sends it on every card.
    pub(crate) fn record(&self) -> Subagent {
        let state = match &self.body {
            RunBody::Spawning { .. } | RunBody::Stopping { .. } | RunBody::Settling { .. } => {
                SubagentState::Running
            }
            RunBody::Live {
                awaiting_permission,
                ..
            } => {
                if *awaiting_permission {
                    SubagentState::RequiresAction
                } else {
                    SubagentState::Running
                }
            }
            RunBody::Settled { end, .. } => SubagentState::Idle {
                end: SubagentEnd {
                    reason: end.reason(),
                    error: match end {
                        RunEnd::Failed(error) => Some(bounded(error, MAX_TEXT_CHARS)),
                        RunEnd::Interrupted => Some(INTERRUPTED_ERROR.to_string()),
                        _ => None,
                    },
                },
            },
        };
        Subagent {
            id: self.run.0.clone(),
            root_session_id: self.root.clone(),
            parent_id: self.parent_run.as_ref().map(|run| run.0.clone()),
            dispatch_tool_call_id: self.run.dispatch_id(),
            source: SubagentSource::Orchestrated,
            title: self.title.clone(),
            description: Some(bounded(&self.task, 80)).filter(|text| !text.is_empty()),
            role: None,
            prompt: Some(self.task.clone()),
            background: true,
            state,
            started_at: Some(self.created_ms),
            ended_at: match &self.body {
                RunBody::Settled { at_ms, .. } => Some(*at_ms),
                _ => None,
            },
            model: self.model.clone(),
            usage: self.usage(),
            output_file: None,
            agent: Some(self.identity.clone()),
            workspace: Some(self.workspace.clone()),
            caps: SubagentCaps {
                stop: Some(SubagentStop::SessionCancel),
                transcript: SubagentTranscript::Live,
                live_progress: true,
                usage: true,
            },
        }
    }

    /// The engine-facing summary of the run. `on_disk` is the newest ledger
    /// generation written, which clears a stale save warning.
    pub(crate) fn summary(&self, on_disk: u64) -> RunSummary {
        let (ended_at, end_error) = match &self.body {
            RunBody::Settled {
                end: RunEnd::Interrupted,
                ..
            } => (None, Some(INTERRUPTED_ERROR.to_string())),
            RunBody::Settled {
                end: RunEnd::Failed(error),
                at_ms,
            } => (Some(*at_ms), Some(bounded(error, MAX_TEXT_CHARS))),
            RunBody::Settled { at_ms, .. } => (Some(*at_ms), None),
            _ => (None, None),
        };
        // A failed run whose failure was not saved reports both.
        let error = match (end_error, self.durability.save_warning(on_disk)) {
            (Some(end), Some(save)) => Some(format!("{end}; {save}")),
            (end, save) => end.or(save),
        };
        RunSummary {
            run: self.run.clone(),
            state: self.state(),
            title: self.title.clone(),
            ended_at,
            result: self.result.clone(),
            error,
            workspace: Some(self.workspace.clone()),
            usage: self.usage(),
        }
    }

    fn ended_at_ms(&self) -> u64 {
        match &self.body {
            RunBody::Settled { at_ms, .. } => *at_ms,
            _ => 0,
        }
    }
}

impl RunCapture {
    fn tool_uses(&self) -> u64 {
        self.inner.lock().tool_uses
    }
}

/// The observable state of a run, as the agent-facing tools report it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RunState {
    Running,
    RequiresAction,
    Completed,
    Cancelled,
    Failed,
    /// The host restarted while the run worked; it resumes on its own.
    Interrupted,
}

impl RunState {
    pub(crate) fn is_terminal(self) -> bool {
        matches!(self, Self::Completed | Self::Cancelled | Self::Failed)
    }
}

/// The engine-facing summary of one run.
#[derive(Debug, Clone, PartialEq)]
pub struct RunSummary {
    pub(crate) run: RunId,
    pub(crate) state: RunState,
    pub(crate) title: String,
    pub(crate) ended_at: Option<u64>,
    pub(crate) result: Option<String>,
    pub(crate) error: Option<String>,
    pub(crate) workspace: Option<SubagentWorkspace>,
    pub(crate) usage: Option<SubagentUsage>,
}

/// One startable sub-agent profile in the engine's listing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AgentListing {
    /// The profile id `subagent_start`'s `agent` takes.
    pub(crate) agent_id: String,
    /// The display name of the profile's agent.
    pub(crate) name: String,
    /// The listing key of the profile's agent.
    pub(crate) agent: String,
    pub(crate) allowed: bool,
    /// The model a start that names none asks for.
    pub(crate) default_model: Option<String>,
    /// The user's note on what this profile is good at.
    pub(crate) description: Option<String>,
}

/// The caller of an engine operation, from the frame's session auth.
#[derive(Debug, Clone)]
pub struct CallerRef {
    pub(crate) agent: AgentId,
    pub(crate) session: SessionId,
}

/// What `start` was asked for (bounds validated host-side and re-checked
/// here).
#[derive(Debug, Clone)]
pub struct StartRequest {
    pub(crate) agent: String,
    pub(crate) task: String,
    pub(crate) workspace: SubagentWorkspaceMode,
    pub(crate) title: Option<String>,
    pub(crate) model: Option<String>,
}

pub use super::outcomes::{
    MessageParentError, RunLookupError, SendError, SendOutcome, SendRequest, StartError, StopError,
    StopOutcome, WaitOutcome,
};

/// A start in flight, from the capacity check until `start` returns. It
/// holds a capacity slot, and a closing chat or a dying parent agent
/// cancels it.
pub(crate) struct Starting {
    pub(crate) root: String,
    pub(crate) parent_agent: AgentId,
    pub(crate) parent_run: Option<RunId>,
    /// The chat turn it is for.
    pub(crate) work: WorkTurn,
    pub(crate) cancel: tokio_util::sync::CancellationToken,
}

/// The runs of every chat, under the engine's one mutex.
pub(crate) struct RunLedger {
    pub(crate) runs: HashMap<RunId, ChildRun>,
    pub(crate) by_root: BTreeMap<String, Vec<RunId>>,
    pub(crate) starting: HashMap<RunId, Starting>,
    /// When each parent agent's runs last showed activity, so the idle
    /// reaper does not cull a parent the moment its last run ends (#2222).
    /// Dropped when the parent agent goes.
    pub(crate) parent_touched: HashMap<AgentId, std::time::Instant>,
}

impl RunLedger {
    pub(crate) fn new() -> Self {
        Self {
            runs: HashMap::new(),
            by_root: BTreeMap::new(),
            starting: HashMap::new(),
            parent_touched: HashMap::new(),
        }
    }

    /// Stamp "a run of `agent` did something just now".
    pub(crate) fn touch_parent(&mut self, agent: &AgentId) {
        self.parent_touched
            .insert(agent.clone(), std::time::Instant::now());
    }

    /// Stamp the parent agent of `run`, when the run is known.
    pub(crate) fn touch_parent_of(&mut self, run: &RunId) {
        let parent = self
            .runs
            .get(run)
            .map(|entry| entry.parent_agent.clone())
            .or_else(|| {
                self.starting
                    .get(run)
                    .map(|start| start.parent_agent.clone())
            });
        if let Some(parent) = parent {
            self.touch_parent(&parent);
        }
    }

    /// Runs whose parent agent is `agent` that keep it busy: every run that
    /// has not settled (spawning, live, awaiting an approval, stopping,
    /// settling, or holding queued follow-ups) plus starts and resumes in
    /// flight that are not live runs yet.
    pub(crate) fn busy_runs_of_agent(&self, agent: &AgentId) -> usize {
        let live = self.live_runs_of_agent(agent);
        let pending = self
            .starting
            .iter()
            .filter(|(id, start)| &start.parent_agent == agent && !live.contains(id))
            .count();
        live.len() + pending
    }

    /// The capacity slots `root` holds: its live runs plus its starts that
    /// are not live runs yet.
    pub(crate) fn occupied_of_root(&self, root: &str) -> usize {
        let live = self.live_runs_of_root(root);
        let pending = self
            .starting
            .iter()
            .filter(|(id, start)| start.root == root && !live.contains(id))
            .count();
        live.len() + pending
    }

    /// Cancel every start `matches` selects.
    pub(crate) fn cancel_starts(&self, matches: impl Fn(&Starting) -> bool) -> usize {
        let mut cancelled = 0;
        for start in self.starting.values().filter(|start| matches(start)) {
            start.cancel.cancel();
            cancelled += 1;
        }
        cancelled
    }

    pub(crate) fn insert(&mut self, run: ChildRun) {
        let id = run.run.clone();
        let root = run.root.clone();
        if self.runs.insert(id.clone(), run).is_some() {
            return;
        }
        self.by_root.entry(root.clone()).or_default().push(id);
        self.evict_settled(&root);
    }

    pub(crate) fn remove(&mut self, run: &RunId) -> Option<ChildRun> {
        let removed = self.runs.remove(run)?;
        let root = removed.root.clone();
        if let Some(ids) = self.by_root.get_mut(&root) {
            ids.retain(|id| id != run);
            if ids.is_empty() {
                self.by_root.remove(&root);
            }
        }
        Some(removed)
    }

    /// Keep at most [`MAX_SETTLED_PER_CHAT`] settled runs per chat: the
    /// earliest settled entries are evicted, insertion order breaking ties
    /// (live runs are never evicted). Called on insert and on every settle.
    pub(crate) fn evict_settled(&mut self, root: &str) {
        while self.settled_of_root(root) > MAX_SETTLED_PER_CHAT {
            let Some(victim) = self.by_root.get(root).and_then(|ids| {
                ids.iter()
                    .enumerate()
                    .filter_map(|(order, id)| {
                        let run = self.runs.get(id).filter(|run| {
                            !self.is_working(id) && !self.works_below(&run.run)
                        })?;
                        Some(((run.ended_at_ms(), order), id))
                    })
                    .min_by_key(|(key, _)| *key)
                    .map(|(_, id)| id.clone())
            }) else {
                return;
            };
            self.runs.remove(&victim);
            if let Some(ids) = self.by_root.get_mut(root) {
                ids.retain(|id| *id != victim);
            }
        }
    }

    /// Whether a run below `run` still works: a stop above it finds that run
    /// through this one.
    fn works_below(&self, run: &RunId) -> bool {
        let family = self.with_descendants(run);
        family.iter().skip(1).any(|below| self.is_working(below))
    }

    fn settled_of_root(&self, root: &str) -> usize {
        self.by_root
            .get(root)
            .map(|ids| ids.iter().filter(|id| self.is_settled(id)).count())
            .unwrap_or(0)
    }

    fn is_settled(&self, id: &RunId) -> bool {
        self.runs
            .get(id)
            .is_some_and(|run| !run.is_live() && !run.is_interrupted())
    }

    /// The live and settled runs of `root`: live first, then settled newest
    /// first.
    pub(crate) fn runs_of_root(&self, root: &str) -> Vec<&ChildRun> {
        let Some(ids) = self.by_root.get(root) else {
            return Vec::new();
        };
        let mut runs: Vec<&ChildRun> = ids.iter().filter_map(|id| self.runs.get(id)).collect();
        runs.sort_by(|a, b| {
            let key = |run: &ChildRun| (run.is_live(), run.ended_at_ms());
            key(b).cmp(&key(a))
        });
        runs
    }

    /// The run whose child is the caller: its session and its agent both
    /// match (the spawning run of a nested caller). Session ids come from
    /// each agent, so the session alone could name another agent's run.
    pub(crate) fn run_with_session(&self, caller: &CallerRef) -> Option<&ChildRun> {
        self.runs.values().find(|run| {
            run.session() == Some(&caller.session) && run.child_agent() == Some(&caller.agent)
        })
    }

    /// Live runs whose parent agent is `agent`.
    pub(crate) fn live_runs_of_agent(&self, agent: &AgentId) -> Vec<RunId> {
        self.runs
            .values()
            .filter(|run| run.is_live() && &run.parent_agent == agent)
            .map(|run| run.run.clone())
            .collect()
    }

    /// Live runs of `root`.
    pub(crate) fn live_runs_of_root(&self, root: &str) -> Vec<RunId> {
        self.runs
            .values()
            .filter(|run| run.is_live() && run.root == root)
            .map(|run| run.run.clone())
            .collect()
    }
}

/// Trimmed non-blank text, cut to `max` characters.
pub(crate) fn bounded(text: &str, max: usize) -> String {
    let trimmed = text.trim();
    let end = trimmed
        .char_indices()
        .nth(max)
        .map_or(trimmed.len(), |(index, _)| index);
    trimmed[..end].to_string()
}

#[cfg(test)]
#[path = "run_tests.rs"]
mod run_tests;

#[path = "run_usage.rs"]
mod usage;
