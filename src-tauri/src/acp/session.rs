//! Per-agent driver-thread state.
//!
//! `DriverState` lives on a single agent's dedicated driver thread and is shared
//! (via `Arc<Mutex<..>>`) between that thread's connection event loop and its
//! inbound message handlers. It tracks:
//!   * pending permission requests, so `acp_respond_permission` /
//!     `acp_cancel_prompt` (and prompt completion / disconnect) can resolve them;
//!   * per-session workspace roots (canonicalized `cwd`), so agent-driven `fs`
//!     reads/writes can be scoped to the workspace; and
//!   * per-session active turns, so concurrent prompts on one session are
//!     rejected and an in-flight turn can be signalled to stop after a cancel.
//!
//! It is wrapped in a `Mutex` purely to satisfy the `Send` bound the ACP
//! handler closures require; in practice all access happens on the one driver
//! thread, so the lock is uncontended.

use agent_client_protocol::v1::schema::{
    AvailableCommand, CreateElicitationResponse, RequestPermissionResponse,
};
use agent_client_protocol::Responder;
use parking_lot::Mutex;
use serde_json::Value;
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::Arc;
use tokio::sync::{oneshot, watch};
use tokio_util::sync::CancellationToken;

use crate::acp::events::SessionModelState;
use crate::acp::session_persistence::SessionRegistration;

mod activity;
mod app_call;
mod ask_rules;
mod background_commands;
mod briefings;
pub(crate) mod child_requests;
mod claude_protocol;
mod opencode;
mod opencode_prompt;
mod commands;
mod inherited_approval;
mod drained;
mod mode_switches;
mod own_prompt;
mod outliving;
mod quota_hits;
mod reopening;
pub(crate) mod session_ext;
pub(crate) mod replay_import;
mod sign_in;
mod subagents;
mod tool_policy;
mod turn_models;
mod unprompted;
pub(crate) use activity::ActivityClock;
pub use activity::AgentActivity;
pub(crate) use ask_rules::HeldReopen;
pub use background_commands::{BackgroundCommandList, BackgroundCommandsSnapshot};
pub(crate) use background_commands::{BackgroundCommands, TurnEnd};
pub(crate) use drained::{
    cancel_permissions, ClosingReservation, DrainedPermissions, ReopenRefused,
};
pub(crate) use mode_switches::ReportedControls;
pub(crate) use reopening::ReopenReservation;
pub(crate) use sign_in::{RequestElicitationRoute, SignInPrompt, SignInSlot};
pub(crate) use subagents::ChildRoute;
pub use tool_policy::ToolAllowlist;
pub(crate) use tool_policy::{
    claude_tool_name, is_protected, CrewArguments, ToolDecision, PROTECTED_DIRS, PROTECTED_FILES,
    SUBAGENT_TOOL,
};
#[cfg(test)]
pub(crate) use unprompted::UNPROMPTED_QUIET;
pub(crate) use unprompted::{UnpromptedWork, UNPROMPTED_STALE};

/// A permission request awaiting the user's decision.
///
/// The `responder` completes the agent's in-flight `session/request_permission`
/// request once the user responds (or the turn is cancelled / drained).
pub(crate) struct PendingPermission {
    pub session_id: String,
    pub tool_call_id: String,
    pub responder: Responder<RequestPermissionResponse>,
}

/// What `begin_close_session` leaves the caller to announce or resolve.
pub(crate) struct ClosingSession {
    /// Whether the session was ephemeral (captured before the marks clear).
    pub was_ephemeral: bool,
    /// Permissions to resolve as cancelled.
    pub pending: DrainedPermissions,
    /// The session's emptied command list, when it listed any.
    pub cleared_commands: Option<BackgroundCommandList>,
}

/// What `dispose_session` leaves the caller to resolve or announce.
pub(crate) struct DisposedSession {
    pub permissions: DrainedPermissions,
    pub questions: Vec<PendingQuestion>,
    pub elicitations: Vec<PendingElicitation>,
    /// The session's emptied command list, when it listed any.
    pub cleared_commands: Option<BackgroundCommandList>,
}

/// A structured question (issue #411) awaiting the user's answer.
///
/// The `responder` completes the agent's in-flight `_session/question` extension
/// request once the user answers (or the turn is cancelled / drained). The
/// response is an untyped JSON value (the ACP extension surface has no typed
/// question response), so the `serde_json::Value` is `Send` and can cross the
/// driver thread boundary inside `DriverState`'s `Arc<Mutex<..>>`.
pub(crate) struct PendingQuestion {
    pub session_id: String,
    pub question_id: String,
    pub responder: Responder<Value>,
}

/// A form or URL elicitation waiting for the user.
pub(crate) struct PendingElicitation {
    pub session_id: String,
    pub responder: Responder<CreateElicitationResponse>,
}

/// A prompt turn that holds its session.
struct ActiveTurn {
    /// Tells it from a later turn of the same session.
    number: u64,
    /// The cancel signal, taken once a cancel has been signalled.
    cancel: Option<(oneshot::Sender<()>, CancellationToken)>,
    /// The texts of its prompt (`own_prompt`).
    prompt: Vec<String>,
    /// The host stopped it when the same step came so many times
    /// (`stop_in_circles`).
    in_circles: Option<u32>,
}

/// Mutable state shared across a single agent's driver thread.
#[derive(Default)]
pub(crate) struct DriverState {
    /// Permission requests keyed by a globally-unique correlation id.
    pending_permissions: HashMap<String, PendingPermission>,
    /// Structured questions (issue #411) keyed by a globally-unique question id.
    pending_questions: HashMap<String, PendingQuestion>,
    pending_elicitations: HashMap<String, PendingElicitation>,
    /// Which pending requests outlive their turn.
    outliving: outliving::Outliving,
    /// Canonicalized workspace root per active session, used to sandbox `fs`
    /// reads/writes to the session's `cwd`.
    session_roots: HashMap<String, PathBuf>,
    /// Authoritative set of non-durable sessions created by the manager.
    ephemeral_sessions: HashSet<String>,
    /// Sessions with an in-flight prompt turn. The key remains until the turn
    /// task finishes, also after a cancel, so a concurrent turn cannot slip in
    /// during the post-cancel grace window.
    active_turns: HashMap<String, ActiveTurn>,
    /// Number of the last turn of this connection.
    last_turn: u64,
    /// Client turn id of each active turn (`None` for turnless callers).
    /// Same lifecycle as `active_turns`; read by the teardown terminator.
    active_turn_ids: HashMap<String, Option<String>>,
    /// In-flight idle-reset signal senders per active turn. The
    /// `session/update`/`tool_call` notification callback fires these
    /// (non-blocking) so the turn task's idle deadline resets on agent
    /// activity — a wedged (silent) turn hits the idle timeout fast, an active
    /// (streaming) turn never does. Mirrors `active_turns`' lifecycle: created
    /// in `try_begin_turn`, dropped in `finish_turn`.
    idle_resets: HashMap<String, watch::Sender<()>>,
    /// One-shot waiters registered by turn-scoped operations. `finish_turn`
    /// removes and resolves the full waiter list exactly once.
    turn_idle_waiters: HashMap<String, Vec<oneshot::Sender<()>>>,
    /// Sessions associated with each tool call id for this connection. ACP tool
    /// call ids are session-scoped, so a set preserves collisions as ambiguous.
    /// Bindings remain for the connection lifetime so delayed updates cannot be
    /// reassigned to a different active turn after their original turn ends.
    tool_call_sessions: HashMap<String, HashSet<String>>,
    /// Per-session configId of the agent-advertised Model selector. ACP 0.14
    /// replaced `session/set_model` with `session/set_config_option`, whose
    /// `configId` is the agent-provided option id (conventionally `"model"` but
    /// not guaranteed). Caching it per session lets `set_model` target the
    /// agent's actual model selector id instead of hardcoding `"model"`.
    model_config_ids: HashMap<String, String>,
    /// Sessions whose model list came only from the legacy `models` field
    /// (issue #822), with that list. `set_model` switches them with the legacy
    /// `session/set_model` request and publishes the updated list.
    legacy_models: HashMap<String, SessionModelState>,
    /// Per-session replay windows for in-flight `session/load` /
    /// `session/resume` requests (story 3: replay contract). While a window is
    /// open, agent-replayed history arrives as `session/update` notifications
    /// that must be dropped before fan-out — never persisted, never forwarded
    /// to subscribers — so the persisted JSONL log stays the sole history
    /// source. The value is a refcount (overlapping reopens of one session
    /// keep the window open until ALL complete) plus a count of suppressed
    /// updates for the close-out summary log.
    /// Replay windows and prompt turns are mutually exclusive per session:
    /// admission goes through one atomic transition each
    /// (`try_begin_replay_window` rejects while a turn is active,
    /// `try_begin_turn` rejects while a window is open), so a live turn's
    /// updates can never be misclassified as replayed history and dropped.
    replay_windows: HashMap<String, ReplayWindow>,
    /// Per-session reopen reservations for admitted `session/load` /
    /// `session/resume` requests (story 3: replay contract). A reservation is
    /// taken at admission time — BEFORE the durable-writer reinstall await —
    /// so a prompt turn cannot slip in while the reopen prepares; the replay
    /// window (which actually suppresses updates) is opened separately,
    /// immediately before the ACP request is sent, so live updates are never
    /// dropped during the preparatory phase. Ref-counted like
    /// `replay_windows` so overlapping reopens of one session hold the
    /// reservation until ALL complete. Released on every outcome via
    /// [`ReopenReservation`]'s `Drop`.
    reopen_reservations: HashMap<String, reopening::Reopens>,
    /// Sessions with a close or delete in flight (see
    /// [`ClosingReservation`]), with the number of guards.
    closing: HashMap<String, usize>,
    /// Registration metadata captured at `session/new` for backend-ephemeral
    /// sessions, so `PromoteSession` can register durable metadata without
    /// trusting the client. Dropped on promotion (`unmark_ephemeral`) and on
    /// disposal (`remove_session_root`).
    promotable_sessions: HashMap<String, SessionRegistration>,
    /// When this agent last showed host-observed activity (see
    /// [`AgentActivity`]). The idle reaper's only clock.
    last_active: ActivityClock,
    /// Last `available_commands_update` set fanned out per session, so a
    /// repeat is dropped before it takes a seq. Forgotten when a replay
    /// window opens (load/resume) and in `remove_session_root`.
    last_commands: commands::LastCommands,
    claude: claude_protocol::ClaudeProtocol,
    opencode: opencode::OpenCodeState,
    /// Native subagent child sessions and the chat each one belongs to.
    subagents: subagents::SubagentRoutes,
    child_requests: child_requests::ChildRequests,
    inherited_calls: inherited_approval::InheritedCalls,
    /// Host answers to the permission requests of headless sessions.
    tool_policies: tool_policy::ToolPolicies,
    /// Subagent records per chat (`crate::acp::subagents`), for native child
    /// sessions and tool-mapped dispatches alike.
    subagent_records: crate::acp::subagents::SubagentRecords,
    /// The agent-level sign-in prompt and the `authenticate` requests that
    /// may raise one.
    sign_in: SignInSlot,
    /// Sessions the agent works in outside a prompt turn.
    unprompted: UnpromptedWork,
    /// Commands the agent left running, per session.
    background_commands: BackgroundCommands,
    /// Plan limits reported as turn text (Antigravity).
    quota_hits: quota_hits::QuotaHits,
    mode_switches: mode_switches::ModeSwitches,
    turn_models: turn_models::TurnModels,
    /// The ask rules and folders each session was opened with.
    opened_with: HashMap<String, crate::acp::manager::OpenedWith>,
    /// How many reopens of a live session are on their way (`HeldReopen`).
    held_reopens: HashMap<String, usize>,
    /// What each agent session knows of Troupe's contract (`briefings`).
    told: HashMap<String, crate::acp::host_mcp::contract::Told>,
    session_ext: session_ext::SessionExtState,
}

/// State of one session's replay window: how many reopens are in flight and
/// how many replayed updates have been suppressed since the window opened.
#[derive(Default)]
struct ReplayWindow {
    open_count: usize,
    suppressed: u64,
    /// Set while the reopen imports the replayed history as durable records.
    import: Option<replay_import::ImportWindow>,
}

/// RAII guard keeping a session's replay window open.
///
/// Created by the manager's `session/load` / `session/resume` handlers BEFORE
/// the request future is evaluated and dropped after the response resolves
/// (on success, agent error, or timeout alike), so the window covers exactly
/// the agent's history replay. Ref-counted: overlapping guards for one
/// session keep the window open until the last guard drops.
/// Admission is refused while a prompt turn is active for the session
/// (`try_new` returns `None`): replayed history and a live turn must never
/// overlap, or live updates would be misclassified as replayed history and
/// dropped. The manager holds a [`ReopenReservation`] from reopen admission
/// until the reopen resolves, so in practice this refusal is unreachable on
/// the deferred creation path — it stays as the total admission invariant.
///
/// NEVER drop this guard while holding the `DriverState` lock on the same
/// thread: `Drop` locks the (non-reentrant) `parking_lot` mutex, which would
/// deadlock.
pub(crate) struct ReplayWindowGuard {
    state: Arc<Mutex<DriverState>>,
    session_id: String,
}

impl ReplayWindowGuard {
    /// Open (or add a reference to) the replay window for `session_id`.
    /// Returns `None` — opening no window — when a prompt turn is active for
    /// the session; the caller must fail the reopen instead of replaying
    /// history into a live turn.
    pub(crate) fn try_new(state: Arc<Mutex<DriverState>>, session_id: String) -> Option<Self> {
        if !state.lock().try_begin_replay_window(&session_id) {
            return None;
        }
        Some(Self { state, session_id })
    }

    /// Like [`Self::try_new`], but the window imports the replayed history as
    /// durable records instead of dropping it.
    pub(crate) fn try_new_importing(
        state: Arc<Mutex<DriverState>>,
        session_id: String,
    ) -> Option<Self> {
        if !state.lock().try_begin_import_replay_window(&session_id) {
            return None;
        }
        Some(Self { state, session_id })
    }
}

impl Drop for ReplayWindowGuard {
    fn drop(&mut self) {
        let suppressed = self.state.lock().finish_replay_window(&self.session_id);
        // Summary log only when the window actually suppressed updates — an
        // empty window is normal (e.g. opencode's `session/resume` replays
        // nothing) and must stay silent.
        if suppressed > 0 {
            log::debug!(
                "[acp] session {} replay window closed: {suppressed} replayed update(s) suppressed",
                crate::logging::redact_session_id(&self.session_id)
            );
        }
    }
}

/// Signals handed to the turn task when a turn begins: the cancel receiver
/// (user/system cancel) and the idle-reset receiver (fired on agent activity
/// to push back the idle deadline).
pub(crate) struct TurnHandles {
    /// For [`DriverState::finish_own_turn`].
    pub number: u64,
    pub cancel_rx: oneshot::Receiver<()>,
    pub cancel_token: CancellationToken,
    pub idle_rx: watch::Receiver<()>,
}

impl DriverState {
    pub(crate) fn new() -> Self {
        Self::default()
    }

    pub(crate) fn sign_in(&mut self) -> &mut SignInSlot {
        &mut self.sign_in
    }

    pub(crate) fn mode_switches(&mut self) -> &mut mode_switches::ModeSwitches {
        &mut self.mode_switches
    }

    pub(crate) fn quota_hits(&mut self) -> &mut quota_hits::QuotaHits {
        &mut self.quota_hits
    }

    pub(crate) fn turn_models(&mut self) -> &mut turn_models::TurnModels {
        &mut self.turn_models
    }

    pub(crate) fn unprompted(&mut self) -> &mut UnpromptedWork {
        &mut self.unprompted
    }

    pub(crate) fn background_commands(&mut self) -> &mut BackgroundCommands {
        &mut self.background_commands
    }

    /// A prompt turn of `session_id` ended as `turn`: list the tool calls
    /// that outlive it. Returns the session's new list when it changed.
    pub(crate) fn end_turn_background_commands(
        &mut self,
        session_id: &str,
        turn: TurnEnd,
    ) -> Option<BackgroundCommandList> {
        let records = &self.subagent_records;
        // OpenCode's adapter marks the shells that go on; no other call does.
        let marked = self.opencode.on();
        self.background_commands.end_turn(session_id, turn, |call| {
            marked || records.get(session_id, call).is_some()
        })
    }

    /// Register a pending permission request and return its globally-unique
    /// correlation id.
    ///
    /// The id embeds a UUID so it never collides across agents (each agent has
    /// its own `DriverState`, but renderers and logs may key solely on the id).
    pub(crate) fn register_permission(
        &mut self,
        session_id: String,
        tool_call_id: String,
        responder: Responder<RequestPermissionResponse>,
    ) -> String {
        self.last_active.touch();
        let request_id = format!("perm-{}", uuid::Uuid::new_v4());
        self.pending_permissions.insert(
            request_id.clone(),
            PendingPermission {
                session_id,
                tool_call_id,
                responder,
            },
        );
        request_id
    }

    /// Remove and return a pending permission by its correlation id.
    /// Whether `request_id` still waits for an answer (not drained, not taken).
    pub(crate) fn has_pending_permission(&self, request_id: &str) -> bool {
        self.pending_permissions.contains_key(request_id)
    }

    pub(crate) fn take_permission(&mut self, request_id: &str) -> Option<PendingPermission> {
        self.last_active.touch();
        self.child_request_answered(request_id);
        self.pending_permissions.remove(request_id)
    }

    /// Register a pending structured question (issue #411) and return its
    /// globally-unique correlation id.
    ///
    /// The id embeds a UUID (mirroring `register_permission`'s `perm-{uuid}`
    /// style, but with a `q-` prefix) so it never collides across agents.
    pub(crate) fn register_question(
        &mut self,
        session_id: String,
        responder: Responder<Value>,
    ) -> String {
        self.last_active.touch();
        let question_id = format!("q-{}", uuid::Uuid::new_v4());
        self.pending_questions.insert(
            question_id.clone(),
            PendingQuestion {
                session_id,
                question_id: question_id.clone(),
                responder,
            },
        );
        question_id
    }

    /// Remove and return a pending question by its correlation id.
    pub(crate) fn take_question(&mut self, question_id: &str) -> Option<PendingQuestion> {
        self.last_active.touch();
        self.child_request_answered(question_id);
        self.pending_questions.remove(question_id)
    }

    /// Register a pending elicitation and return its correlation id.
    pub(crate) fn register_elicitation(
        &mut self,
        session_id: String,
        responder: Responder<CreateElicitationResponse>,
    ) -> String {
        self.last_active.touch();
        let request_id = format!("elicit-{}", uuid::Uuid::new_v4());
        self.pending_elicitations.insert(
            request_id.clone(),
            PendingElicitation {
                session_id,
                responder,
            },
        );
        request_id
    }

    pub(crate) fn take_elicitation(&mut self, request_id: &str) -> Option<PendingElicitation> {
        self.last_active.touch();
        self.child_request_answered(request_id);
        self.pending_elicitations.remove(request_id)
    }

    pub(crate) fn drain_session_elicitations(
        &mut self,
        session_id: &str,
    ) -> Vec<PendingElicitation> {
        let ids: Vec<String> = self
            .pending_elicitations
            .iter()
            .filter(|(id, item)| self.parked_for(session_id, &item.session_id) && !self.spares(id))
            .map(|(id, _)| id.clone())
            .collect();
        self.withdraw(&ids);
        ids.into_iter()
            .filter_map(|id| self.pending_elicitations.remove(&id))
            .collect()
    }

    /// Remove and return all pending questions belonging to a session.
    ///
    /// Used on cancellation and on prompt completion to resolve every
    /// outstanding question for the session (cancelled).
    pub(crate) fn drain_session_questions(&mut self, session_id: &str) -> Vec<PendingQuestion> {
        let ids: Vec<String> = self
            .pending_questions
            .iter()
            .filter(|(id, q)| self.parked_for(session_id, &q.session_id) && !self.spares(id))
            .map(|(id, _)| id.clone())
            .collect();
        self.withdraw(&ids);
        ids.into_iter()
            .filter_map(|id| self.pending_questions.remove(&id))
            .collect()
    }

    /// Remove and return every pending question, regardless of session.
    pub(crate) fn drain_all_questions(&mut self) -> Vec<PendingQuestion> {
        self.pending_questions.drain().map(|(_, q)| q).collect()
    }

    /// Remove and return all pending permissions belonging to a session.
    ///
    /// Used on cancellation and on prompt completion to resolve every
    /// outstanding request for the session (cancelled). The tool calls they
    /// gated never run, so no turn end lists them as background commands.
    pub(crate) fn drain_session(&mut self, session_id: &str) -> DrainedPermissions {
        let ids: Vec<String> = self
            .pending_permissions
            .iter()
            .filter(|(id, p)| self.parked_for(session_id, &p.session_id) && !self.spares(id))
            .map(|(id, _)| id.clone())
            .collect();
        self.withdraw(&ids);
        let drained: Vec<(String, PendingPermission)> = ids
            .into_iter()
            .filter_map(|id| self.pending_permissions.remove_entry(&id))
            .collect();
        for (_, permission) in &drained {
            self.background_commands
                .permission_cancelled(&permission.session_id, &permission.tool_call_id);
        }
        DrainedPermissions::new(drained)
    }

    /// Remove and return every pending permission, regardless of session.
    ///
    /// Used on shutdown / disconnect so no responder (and no agent-side
    /// `session/request_permission`) is left dangling.
    pub(crate) fn drain_all(&mut self) -> DrainedPermissions {
        self.forget_child_requests();
        DrainedPermissions::new(self.pending_permissions.drain().collect())
    }

    /// Record the canonicalized workspace root for a session. Agent `fs`
    /// reads/writes for this session must stay within this root.
    pub(crate) fn set_session_root(&mut self, session_id: String, root: PathBuf) {
        self.last_active.touch();
        self.session_roots.insert(session_id, root);
    }

    pub(crate) fn mark_ephemeral(&mut self, session_id: String) {
        self.ephemeral_sessions.insert(session_id);
    }

    /// A native subagent session takes the mark of the chat it belongs to;
    /// an orchestrated child, whose chat lives on another connection, keeps
    /// its own.
    #[must_use]
    pub(crate) fn is_ephemeral(&self, session_id: &str) -> bool {
        self.ephemeral_sessions.contains(session_id)
            || self
                .ephemeral_sessions
                .contains(self.subagents.root_of(session_id))
    }

    /// Stash the durable registration metadata for a backend-ephemeral session
    /// (captured at `session/new`); consumed by `PromoteSession`.
    pub(crate) fn note_promotable_registration(
        &mut self,
        session_id: String,
        registration: SessionRegistration,
    ) {
        self.promotable_sessions.insert(session_id, registration);
    }

    /// The stashed registration metadata for a backend-ephemeral session.
    pub(crate) fn promotable_registration(&self, session_id: &str) -> Option<SessionRegistration> {
        self.promotable_sessions.get(session_id).cloned()
    }

    /// Clear the ephemeral mark (the session was promoted to durable). Also
    /// drops the stashed registration metadata. No-op for non-ephemeral
    /// sessions.
    pub(crate) fn unmark_ephemeral(&mut self, session_id: &str) {
        self.ephemeral_sessions.remove(session_id);
        self.promotable_sessions.remove(session_id);
        self.tool_policies.forget(session_id);
    }

    /// Answer the session's permission requests from `allowlist` instead of
    /// cancelling them. Only meaningful for an ephemeral session.
    pub(crate) fn set_tool_allowlist(&mut self, session_id: String, allowlist: ToolAllowlist) {
        self.tool_policies.set(session_id, allowlist);
    }

    /// Answer the orchestrated child session's own permission requests with
    /// their allow-once option, until the session closes.
    pub(crate) fn auto_approve(&mut self, session_id: String) {
        self.tool_policies.auto_approve(session_id);
    }

    /// The host's allow-once answer for an auto-approved session, or `None`
    /// when the request goes to the user.
    pub(crate) fn auto_approval(
        &self,
        session_id: &str,
        tool_call: &agent_client_protocol::v1::schema::ToolCallUpdate,
        options: &[agent_client_protocol::v1::schema::PermissionOption],
    ) -> Option<agent_client_protocol::v1::schema::RequestPermissionOutcome> {
        self.inherited_approval(session_id, tool_call, options)
    }

    /// Remember a tool call's kind, paths and tool name for a later
    /// permission request that omits them.
    pub(crate) fn note_tool_call(
        &mut self,
        session_id: &str,
        tool_call_id: &str,
        kind: Option<agent_client_protocol::v1::schema::ToolKind>,
        paths: Option<Vec<PathBuf>>,
        name: Option<&str>,
    ) {
        self.tool_policies
            .note_auto_call(session_id, tool_call_id, kind);
        let root = self.subagents.root_of(session_id).to_string();
        self.tool_policies
            .note_call(&root, tool_call_id, kind, paths, name);
    }

    /// Capture before native-child traffic is re-addressed to its root chat.
    pub(crate) fn note_crew_notification(&mut self, raw: &serde_json::Value) {
        use agent_client_protocol::v1::schema::{SessionNotification, SessionUpdate};
        use serde::Deserialize as _;
        // Most updates are text; only a tool call is worth reading.
        if !matches!(raw["update"]["sessionUpdate"].as_str(), Some("tool_call" | "tool_call_update")) { return; }
        let Ok(notification) = SessionNotification::deserialize(raw) else { return; };
        let session = notification.session_id.0.as_ref();
        let paths = |locations: &[agent_client_protocol::v1::schema::ToolCallLocation]| locations.iter().map(|l| l.path.clone()).collect::<Vec<_>>();
        match &notification.update {
            SessionUpdate::ToolCall(call) => {
                self.tool_policies.note_crew_report(session, call.tool_call_id.0.as_ref(), call.meta.as_ref(), Some(call.kind), Some(&call.title), call.raw_input.as_ref());
                self.tool_policies.note_crew_paths(session, call.tool_call_id.0.as_ref(), Some(paths(&call.locations)));
            }
            SessionUpdate::ToolCallUpdate(call) => {
                self.tool_policies.note_crew_report(session, call.tool_call_id.0.as_ref(), call.meta.as_ref(), call.fields.kind, call.fields.title.as_deref(), call.fields.raw_input.as_ref());
                self.tool_policies.note_crew_paths(session, call.tool_call_id.0.as_ref(), call.fields.locations.as_deref().map(paths));
            }
            _ => {}
        }
    }

    /// What the permission request `call` with this `meta` says that no report did.
    pub(crate) fn note_crew_question(&mut self, session: &str, meta: Option<&agent_client_protocol::v1::schema::Meta>, call: &agent_client_protocol::v1::schema::ToolCallUpdate) {
        self.tool_policies.note_crew_question(session, meta, call);
    }

    pub(crate) fn crew_tool_details(&self, session: &str, call: &agent_client_protocol::v1::schema::ToolCallUpdate) -> (Option<agent_client_protocol::v1::schema::ToolKind>, Option<String>, Option<String>, crate::crew::approvals::GuardContext) {
        let mut details = self.tool_policies.details(session, call);
        details.3.in_own_folder = self.tool_policies.crew_paths_permitted(session, self.canonical_root(session).as_deref(), call);
        details
    }

    /// The arguments with which a crew member asks for `call`.
    pub(crate) fn crew_arguments(&self, session: &str, call: &agent_client_protocol::v1::schema::ToolCallUpdate) -> CrewArguments {
        self.tool_policies.crew_arguments(session, call)
    }

    /// Put the arguments of a crew member's call into the request for it, when the agent left them
    /// out. The devices and the phone show what stands there, and a yes counts for that.
    pub(crate) fn fill_in_arguments(&self, session: &str, call: &mut agent_client_protocol::v1::schema::ToolCallUpdate) {
        if let Some(arguments) = self.tool_policies.arguments_left_out(session, call) { call.fields.raw_input = Some(arguments); }
    }

    fn canonical_root(&self, session_id: &str) -> Option<PathBuf> {
        self.session_root(session_id).map(|root| root.canonicalize().unwrap_or(root))
    }

    /// The host's answer to a permission request, or `None` when the session
    /// has no allowlist. A native subagent uses the allowlist of its chat.
    pub(crate) fn answer_permission(
        &self,
        session_id: &str,
        tool_call: &agent_client_protocol::v1::schema::ToolCallUpdate,
        options: &[agent_client_protocol::v1::schema::PermissionOption],
    ) -> Option<ToolDecision> {
        self.tool_policies.answer(
            self.subagents.root_of(session_id),
            self.canonical_root(session_id).as_deref(),
            tool_call,
            options,
        )
    }

    /// Look up the canonicalized workspace root for a session, if known. A
    /// native subagent session uses the root of the chat it belongs to; an
    /// orchestrated child keeps its own (its worktree).
    pub(crate) fn session_root(&self, session_id: &str) -> Option<PathBuf> {
        self.session_roots
            .get(session_id)
            .or_else(|| self.session_roots.get(self.subagents.root_of(session_id)))
            .cloned()
    }

    /// Begin closing a session: report whether it was ephemeral — captured
    /// BEFORE the marks are cleared, since the CloseSession arm's
    /// finalization gate depends on the pre-removal value — then finish any
    /// active turn, forget the workspace root + marks, and return the pending
    /// permissions to resolve as cancelled.
    pub(crate) fn begin_close_session(&mut self, session_id: &str) -> ClosingSession {
        let was_ephemeral = self.is_ephemeral(session_id);
        let (pending, cleared_commands) = self.release_session(session_id);
        ClosingSession {
            was_ephemeral,
            pending,
            cleared_commands,
        }
    }

    /// Finish the session's turn, then forget its commands and root. The
    /// turn's drained permissions note their calls on the command tracker,
    /// so the forget comes after them.
    fn release_session(
        &mut self,
        session_id: &str,
    ) -> (DrainedPermissions, Option<BackgroundCommandList>) {
        if let Some(reopens) = self.reopen_reservations.get_mut(session_id) {
            reopens.closes += 1;
        }
        let pending = self.finish_turn(session_id);
        let cleared_commands = self.background_commands.forget(session_id);
        self.remove_session_root(session_id);
        (pending, cleared_commands)
    }

    /// Why the host may not close the session on its own: the agent works on
    /// it, waits for an answer in it, or it is already closing.
    fn busy_with(&self, session_id: &str) -> Option<&'static str> {
        if self.active_turns.contains_key(session_id) {
            return Some("a turn runs there");
        }
        if self.replay_windows.contains_key(session_id)
            || self.reopen_reservations.contains_key(session_id)
        {
            return Some("it is being reopened there");
        }
        // Not the commands it left in the background: the chat that reopened
        // elsewhere already records them as stopped.
        let activity = self.activity(0);
        if activity.running_subagents > 0 || self.subagent_records.working_in(session_id) {
            return Some("its subagents still run");
        }
        if activity.unprompted_sessions > 0 {
            return Some("it works on its own");
        }
        if activity.pending_permissions + activity.pending_questions + activity.pending_elicitations
            > 0
        {
            return Some("it waits for an answer");
        }
        self.closing
            .contains_key(session_id)
            .then_some("it is already closing")
    }

    /// Forget a session's workspace root (on explicit close).
    pub(crate) fn remove_session_root(&mut self, session_id: &str) {
        self.session_roots.remove(session_id);
        self.opened_with.remove(session_id);
        self.told.remove(session_id);
        self.session_ext.forget(session_id);
        self.ephemeral_sessions.remove(session_id);
        self.model_config_ids.remove(session_id);
        self.legacy_models.remove(session_id);
        self.turn_models.forget(session_id);
        self.mode_switches.forget(session_id);
        self.promotable_sessions.remove(session_id);
        self.tool_policies.forget(session_id);
        self.last_commands.forget(session_id);
        self.claude.forget(session_id);
        for child in self.subagents.forget_root(session_id) {
            self.tool_policies.forget_crew(&child);
            self.inherited_calls.forget(&child);
        }
        self.subagent_records.forget_root(session_id);
        // A closed or deleted session no longer works. A close tells clients
        // with `session_closed`; a delete reports `agent_working` itself.
        // Close, delete and dispose take the command list first.
        self.unprompted.end(session_id);
        self.background_commands.forget(session_id);
    }

    /// Whether an `available_commands_update` repeats the set last fanned
    /// out for the session (order-insensitive). The caller drops a repeat
    /// before it touches the idle clock or allocates a seq.
    pub(crate) fn is_repeated_commands_update(
        &mut self,
        session_id: &str,
        commands: &[AvailableCommand],
    ) -> bool {
        self.claude.note_commands(session_id, commands);
        self.last_commands.is_repeat(session_id, commands)
    }

    /// Record the agent-advertised configId of the Model selector for a session
    /// (derived from the session's `config_options`). Updated whenever options
    /// are loaded, resumed, or refreshed via `session/set_config_option`.
    pub(crate) fn set_model_config_id(&mut self, session_id: String, config_id: String) {
        self.model_config_ids.insert(session_id, config_id);
    }

    /// Mark a session whose models came only from the legacy `models` field,
    /// keeping its list.
    pub(crate) fn mark_legacy_models(&mut self, session_id: String, models: SessionModelState) {
        self.legacy_models.insert(session_id, models);
    }

    /// Clear the legacy marker (the session now resolves to config-option models).
    pub(crate) fn clear_legacy_models(&mut self, session_id: &str) {
        self.legacy_models.remove(session_id);
    }

    /// Whether the session's model list is legacy-only (switched with the
    /// legacy `session/set_model` request).
    pub(crate) fn is_legacy_models(&self, session_id: &str) -> bool {
        self.legacy_models.contains_key(session_id)
    }

    /// Make `model_id` the current model of a legacy-only session after the
    /// agent accepted the switch, and return the updated list to publish.
    /// `None` when the session is not legacy-only.
    pub(crate) fn switch_legacy_model(
        &mut self,
        session_id: &str,
        model_id: &str,
    ) -> Option<SessionModelState> {
        let models = self.legacy_models.get_mut(session_id)?;
        models.current_model_id = model_id.to_string();
        Some(models.clone())
    }

    /// The cached Model-selector configId for a session, if one was advertised.
    /// Callers fall back to the `"model"` convention when `None`.
    pub(crate) fn model_config_id(&self, session_id: &str) -> Option<String> {
        self.model_config_ids.get(session_id).cloned()
    }

    /// A `session/load` / `session/resume` replay window is open for the
    /// session.
    pub(crate) fn in_replay_window(&self, session_id: &str) -> bool {
        self.replay_windows.contains_key(session_id)
    }

    /// Open a replay window for a session (or add a reference to an already
    /// open one). While open, inbound `session/update` notifications for the
    /// session are agent-replayed history and must be dropped before fan-out.
    /// Returns `false` — without opening the window — when a prompt turn is
    /// active for the session: replay-window and turn admission are mutually
    /// exclusive so live turn updates can never be swallowed as replayed
    /// history. Prefer [`ReplayWindowGuard`] so the window closes on every
    /// outcome.
    pub(crate) fn try_begin_replay_window(&mut self, session_id: &str) -> bool {
        if self.active_turns.contains_key(session_id) {
            return false;
        }
        // An import owns the window of its session: a second load would
        // replay the history again into the import's records.
        if self
            .replay_windows
            .get(session_id)
            .is_some_and(|window| window.import.is_some())
        {
            return false;
        }
        self.last_active.touch();
        // The reopened session re-advertises its commands: fan that out.
        self.last_commands.forget(session_id);
        self.replay_windows
            .entry(session_id.to_string())
            .or_default()
            .open_count += 1;
        true
    }

    /// Reserve a session for an admitted `session/load`/`session/resume`
    /// reopen (or add a reference to an existing reservation). While
    /// reserved, `try_begin_turn` rejects new prompt turns for the session,
    /// so the replay window — opened later, immediately before the ACP
    /// request is sent — can never collide with a live turn. Refuses — without
    /// reserving — when a prompt turn is already active: reopen and
    /// turn admission are mutually exclusive so a live turn's updates can
    /// never be misclassified as replayed history and dropped. A closing
    /// session is refused too: its cleanup would forget what the reopen set.
    /// Prefer [`ReopenReservation`] so the reservation is released on every
    /// outcome.
    pub(crate) fn try_begin_reopen_reservation(
        &mut self,
        session_id: &str,
    ) -> Result<(), ReopenRefused> {
        // First: the turn a close waits for is no turn to attach to.
        if self.closing.contains_key(session_id) {
            return Err(ReopenRefused::Closing);
        }
        if self.active_turns.contains_key(session_id) {
            return Err(ReopenRefused::TurnActive);
        }
        self.last_active.touch();
        self.reopen_reservations
            .entry(session_id.to_string())
            .or_default()
            .count += 1;
        Ok(())
    }

    /// Release one reference to a session's reopen reservation; the last
    /// release removes it so prompt turns are admitted again. Unknown
    /// sessions are ignored.
    pub(crate) fn finish_reopen_reservation(&mut self, session_id: &str) {
        self.last_active.touch();
        let Some(reopens) = self.reopen_reservations.get_mut(session_id) else {
            return;
        };
        reopens.count = reopens.count.saturating_sub(1);
        if reopens.count == 0 {
            self.reopen_reservations.remove(session_id);
        }
    }

    /// Release one reference to a session's replay window and return the
    /// number of replayed updates the window suppressed. The count is handed
    /// out exactly once, at final close; returns 0 for unknown sessions and
    /// while references remain.
    pub(crate) fn finish_replay_window(&mut self, session_id: &str) -> u64 {
        self.last_active.touch();
        let Some(window) = self.replay_windows.get_mut(session_id) else {
            return 0;
        };
        window.open_count = window.open_count.saturating_sub(1);
        if window.open_count > 0 {
            return 0;
        }
        let suppressed = window.suppressed;
        self.replay_windows.remove(session_id);
        suppressed
    }

    /// Record an inbound `session/update` for the session. Returns `true`
    /// (and counts the update) when a replay window is open, meaning the
    /// notification is agent-replayed history and the caller MUST drop it
    /// before fan-out; `false` for live events that proceed normally.
    pub(crate) fn note_replayed_update(&mut self, session_id: &str) -> bool {
        match self.replay_windows.get_mut(session_id) {
            Some(window) => {
                window.suppressed += 1;
                true
            }
            None => false,
        }
    }

    /// Whether a replay window is currently open for the session. Only the
    /// unit tests (here and in the manager) observe the window directly, so
    /// this is test-only.
    #[cfg(test)]
    #[must_use]
    pub(crate) fn is_replay_window_open(&self, session_id: &str) -> bool {
        self.replay_windows.contains_key(session_id)
    }

    /// Return all sessions that still have a registered workspace root. Used on
    /// disconnect to emit `acp:session_closed` for sessions that were active.
    pub(crate) fn active_session_ids(&self) -> Vec<String> {
        self.session_roots.keys().cloned().collect()
    }

    /// `(session id, workspace root)` for every session with a registered
    /// root (destructive-operation guard).
    pub(crate) fn session_roots_snapshot(&self) -> Vec<(String, PathBuf)> {
        self.session_roots
            .iter()
            .map(|(session_id, root)| (session_id.clone(), root.clone()))
            .collect()
    }

    /// Number of sessions that still have a registered workspace root. Kept
    /// separate from `active_session_ids()` so callers that only need the
    /// count (e.g. shutdown logging) do not pull the id strings — CodeQL
    /// treats the id vector as sensitive and taints even its `.len()` into
    /// log sinks, while this scalar carries no session data.
    pub(crate) fn active_session_count(&self) -> usize {
        self.session_roots.len()
    }

    /// Associate a tool call with its authoritative enclosing session.
    pub(crate) fn bind_tool_call(&mut self, tool_call_id: String, session_id: String) {
        self.tool_call_sessions
            .entry(tool_call_id)
            .or_default()
            .insert(session_id);
    }

    /// Attempt to begin a turn for a session. Returns `Some(TurnHandles)`
    /// (cancel + idle-reset receivers) when the turn may proceed, or `None` if
    /// a turn is already active for this session (concurrent turns are
    /// rejected), a replay window is open (a `session/load`/`session/resume`
    /// history replay is in flight — its updates are dropped before fan-out,
    /// so a live turn must never overlap it), a reopen reservation is held
    /// (an admitted reopen is preparing — e.g. reinstalling the durable
    /// writer — and will open its replay window immediately before the ACP
    /// request; a turn must not slip in during that preparatory phase), or
    /// the session is closing (see [`ClosingReservation`]). Both signals are
    /// created atomically so the notification callback can nudge the idle
    /// deadline from the moment the turn starts.
    pub(crate) fn try_begin_turn(&mut self, session_id: &str) -> Option<TurnHandles> {
        if self.active_turns.contains_key(session_id)
            || self.replay_windows.contains_key(session_id)
            || self.reopen_reservations.contains_key(session_id)
            || self.closing.contains_key(session_id)
        {
            return None;
        }
        self.last_active.touch();
        let (cancel_tx, cancel_rx) = oneshot::channel();
        let cancel_token = CancellationToken::new();
        let (idle_tx, idle_rx) = watch::channel(());
        self.last_turn += 1;
        let turn = ActiveTurn {
            number: self.last_turn,
            cancel: Some((cancel_tx, cancel_token.clone())),
            prompt: Vec::new(),
            in_circles: None,
        };
        self.active_turns.insert(session_id.to_string(), turn);
        self.idle_resets.insert(session_id.to_string(), idle_tx);
        Some(TurnHandles {
            number: self.last_turn,
            cancel_rx,
            cancel_token,
            idle_rx,
        })
    }

    /// Record the client turn id of the turn just admitted by
    /// [`Self::try_begin_turn`] (`None` for turnless callers). Lets the
    /// teardown path append a `crashed` terminator that names the turn.
    pub(crate) fn set_active_turn_id(&mut self, session_id: &str, turn_id: Option<String>) {
        if self.active_turns.contains_key(session_id) {
            self.active_turn_ids.insert(session_id.to_string(), turn_id);
        }
    }

    /// The client turn id of the session's active turn, if it has one.
    #[must_use]
    pub(crate) fn active_turn_id(&self, session_id: &str) -> Option<String> {
        self.active_turn_ids.get(session_id).cloned().flatten()
    }

    /// Remove and return every session that still has an active turn, with
    /// its turn id. Used when the connection ends: the turn tasks were
    /// dropped before emitting their terminator, so the teardown owns it.
    /// Draining makes the terminator exactly-once.
    pub(crate) fn drain_active_turns(&mut self) -> Vec<(String, Option<String>)> {
        let sessions: Vec<String> = self.active_turns.keys().cloned().collect();
        sessions
            .into_iter()
            .map(|session| {
                let turn_id = self.active_turn_ids.remove(&session).flatten();
                self.active_turns.remove(&session);
                self.idle_resets.remove(&session);
                (session, turn_id)
            })
            .collect()
    }

    /// Whether the session currently has an active turn, including cancel grace.
    #[must_use]
    pub(crate) fn is_turn_active(&self, session_id: &str) -> bool {
        self.active_turns.contains_key(session_id)
    }

    /// Whether the session has an active turn that is not being cancelled:
    /// the only turn new user input may still join (`_session/steering`).
    #[must_use]
    pub(crate) fn is_turn_steerable(&self, session_id: &str) -> bool {
        let turn = self.active_turns.get(session_id);
        turn.is_some_and(|turn| turn.cancel.is_some())
    }

    /// The session id of the only in-flight turn. `None` when zero or several
    /// turns are active, so a request-scoped elicitation is not fanned out
    /// without a session.
    pub(crate) fn sole_active_turn_session(&self) -> Option<String> {
        let mut ids = self.active_turns.keys();
        let first = ids.next()?.clone();
        if ids.next().is_some() {
            None
        } else {
            Some(first)
        }
    }

    /// Register a one-shot notification for the session becoming idle.
    /// Returns `None` when already idle so callers never wait for a completion
    /// that already happened.
    pub(crate) fn wait_turn_idle(&mut self, session_id: &str) -> Option<oneshot::Receiver<()>> {
        if !self.is_turn_active(session_id) {
            return None;
        }
        let (tx, rx) = oneshot::channel();
        self.turn_idle_waiters
            .entry(session_id.to_string())
            .or_default()
            .push(tx);
        Some(rx)
    }

    /// Signal the active turn for a session to wind down (a cancel was
    /// requested). Keeps the session marked active (so no concurrent turn can
    /// start during the grace window). No-op if there is no active turn. A
    /// person's stop that comes after the host's own ends the turn as theirs.
    pub(crate) fn signal_cancel(&mut self, session_id: &str) {
        if let Some(turn) = self.active_turns.get_mut(session_id) {
            turn.in_circles = None;
            if let Some((tx, token)) = turn.cancel.take() {
                token.cancel();
                let _ = tx.send(());
            }
        }
    }

    /// [`Self::signal_cancel`] by the host itself, because the member did the
    /// same step `times` times. `false` when the turn winds down already:
    /// whoever stopped it first says why it ended.
    pub(crate) fn stop_in_circles(&mut self, session_id: &str, times: u32) -> bool {
        if !self.is_turn_steerable(session_id) {
            return false;
        }
        self.signal_cancel(session_id);
        if let Some(turn) = self.active_turns.get_mut(session_id) {
            turn.in_circles = Some(times);
        }
        true
    }

    /// How many times the same step came, when [`Self::stop_in_circles`] ended
    /// the session's active turn.
    #[must_use]
    pub(crate) fn went_in_circles(&self, session_id: &str) -> Option<u32> {
        self.active_turns.get(session_id)?.in_circles
    }

    /// Nudge the active turn's idle deadline — the agent produced activity (a
    /// `session/update`/`tool_call` notification arrived), so push the idle
    /// deadline back. Non-blocking and a no-op when no turn is active for the
    /// session. `watch` coalesces: a burst of notifications resets once, which
    /// is all the idle clock needs ("activity happened since the last reset").
    pub(crate) fn signal_idle(&mut self, session_id: &str) {
        self.last_active.touch();
        if let Some(tx) = self.idle_resets.get(session_id) {
            let _ = tx.send(());
        }
    }

    /// Mark a session's turn finished and return any still-pending permissions
    /// for that session (to be resolved cancelled). Idempotent.
    pub(crate) fn finish_turn(&mut self, session_id: &str) -> DrainedPermissions {
        if self.active_turns.remove(session_id).is_some() {
            self.last_active.touch();
        }
        self.active_turn_ids.remove(session_id);
        self.idle_resets.remove(session_id);
        if let Some(waiters) = self.turn_idle_waiters.remove(session_id) {
            for waiter in waiters {
                let _ = waiter.send(());
            }
        }
        self.drain_session(session_id)
    }

    /// Whether another turn than `number` runs in the session: a forced close
    /// ended `number` before its own task did.
    #[must_use]
    pub(crate) fn is_turn_replaced(&self, session_id: &str, number: u64) -> bool {
        let turn = self.active_turns.get(session_id);
        turn.is_some_and(|turn| turn.number != number)
    }

    /// [`Self::finish_turn`] for the task of the turn `number`. `None` when
    /// that turn [is replaced](Self::is_turn_replaced): then everything the
    /// session holds is the later turn's.
    pub(crate) fn finish_own_turn(
        &mut self,
        session_id: &str,
        number: u64,
    ) -> Option<DrainedPermissions> {
        (!self.is_turn_replaced(session_id, number)).then(|| self.finish_turn(session_id))
    }

    /// Mark a session's turn finished and return any still-pending questions
    /// for that session (to be resolved cancelled). Idempotent.
    pub(crate) fn finish_turn_questions(&mut self, session_id: &str) -> Vec<PendingQuestion> {
        self.drain_session_questions(session_id)
    }

    pub(crate) fn finish_turn_elicitations(&mut self, session_id: &str) -> Vec<PendingElicitation> {
        self.drain_session_elicitations(session_id)
    }

    pub(crate) fn dispose_session(&mut self, session_id: &str) -> DisposedSession {
        let (permissions, cleared_commands) = self.release_session(session_id);
        DisposedSession {
            permissions,
            questions: self.finish_turn_questions(session_id),
            elicitations: self.finish_turn_elicitations(session_id),
            cleared_commands,
        }
    }

    /// Activity evidence for the idle reaper. `running_terminals` comes from
    /// the agent's terminal registry, which lives beside this state.
    pub(crate) fn activity(&self, running_terminals: usize) -> AgentActivity {
        AgentActivity {
            active_turns: self.active_turns.len(),
            pending_permissions: self.pending_permissions.len(),
            pending_questions: self.pending_questions.len(),
            pending_elicitations: self.blocking_elicitations()
                + usize::from(self.sign_in.is_pending()),
            running_terminals,
            running_subagents: self.subagents.running_count(),
            reopens_in_flight: self
                .reopen_reservations
                .values()
                .map(|r| r.count)
                .sum::<usize>()
                + self
                    .replay_windows
                    .values()
                    .map(|w| w.open_count)
                    .sum::<usize>(),
            unprompted_sessions: self.unprompted.count(),
            running_background_commands: self.background_commands.running_count(),
            // Filled by `AcpManager::agent_activity` from the orchestrator.
            running_orchestrated_runs: 0,
            last_active_at: self.last_active.last(),
        }
    }
}

#[cfg(test)]
mod tests;

#[cfg(test)]
mod replay_import_tests;
#[cfg(test)]
mod replay_window_props_tests;

#[cfg(test)]
mod subagents_tests;
#[cfg(test)]
mod subagents_props_tests;

#[cfg(test)]
mod sign_in_tests;
