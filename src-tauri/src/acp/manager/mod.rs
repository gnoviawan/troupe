//! `AcpManager`: per-agent dedicated-thread driver + command/event bridge.
//!
//! # Threading model (the central constraint)
//!
//! `agent-client-protocol` drives a connection through a scoped
//! `Builder::new(Client)...connect_with(transport, main_fn)` call: the connection
//! and the spawned agent subprocess live only for the duration of `main_fn`.
//! The connection's background actors run concurrently with `main_fn` and are
//! driven by a single `block_on`.
//!
//! Tauri commands run on a multithreaded runtime and must return `Send`
//! futures, so we cannot hold the connection in shared state and `.await` it
//! inside a command. Instead, **each agent owns a dedicated OS thread** running
//! a current-thread Tokio runtime. That thread owns the connection (via
//! `connect_with`) and the child stdio. Tauri commands talk to the thread by
//! sending [`AcpCommand`] variants (each carrying a `tokio::sync::oneshot`
//! reply sender) over a `tokio::sync::mpsc` channel, then `.await` the `Send`
//! oneshot reply. Streaming `session/update` notifications and inbound agent
//! requests (permission, fs) are fanned out to the WS relay (which serves the
//! renderer and any browser/phone) through a cloned `Vec<Arc<dyn EventSink>>` — NOT via a Tauri
//! `AppHandle` directly (Story 1.1 / architecture D2 decoupling).
//!
//! This mirrors how `PtyManager` isolates per-PTY I/O on its own threads.

use std::collections::HashMap;
use std::future::Future;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, LazyLock};
use std::thread::JoinHandle;
use std::time::Duration;

use agent_client_protocol::schema::ProtocolVersion;
use agent_client_protocol::v1::schema::{
    AgentCapabilities, AuthMethod, AuthenticateRequest, CancelNotification, CloseSessionRequest,
    ContentBlock, CreateElicitationResponse, DeleteSessionRequest, ElicitationAcceptAction,
    ElicitationAction, ElicitationContentValue, EnvVariable, Implementation, InitializeRequest,
    InitializeResponse, ListSessionsResponse, LoadSessionRequest, LoadSessionResponse,
    LogoutRequest, McpServer, McpServerStdio, Meta, NewSessionRequest, PromptRequest,
    RequestPermissionOutcome, RequestPermissionResponse, ResumeSessionRequest,
    ResumeSessionResponse, SelectedPermissionOutcome, SessionConfigOption,
    SetSessionConfigOptionRequest, SetSessionConfigOptionResponse, SetSessionModeRequest,
    StopReason,
};
use agent_client_protocol::{Agent, Client, ConnectionTo, LineDirection, UntypedMessage};
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use tokio::sync::{mpsc, oneshot, watch};

use crate::acp::client;
use crate::acp::config::{AgentConfig, AgentId, SessionId};
use crate::acp::events::{
    self, AgentDisconnectedEvent, AgentExitReason, AgentSpawnedEvent, AgentSwitchEvent,
    ApiKeyShape, AuthMethodInfo, ConfigOptionsUpdateEvent, PromptCompleteEvent, SessionClosedEvent,
    SessionCreatedEvent, SessionInfoUpdateEvent, SessionModelState,
};
use crate::acp::host_mcp::contract::title_without_note;
use crate::acp::session::{
    DriverState, HeldReopen, ReopenReservation, ReplayWindowGuard, ReportedControls,
};
use crate::acp::session_persistence::{
    is_protected_title_source, normalize_title, AgentSwitchRecord, PersistedSessionStatus,
    SessionPersistence, SessionPersistenceError, SessionRegistration, TitleSource,
};
use crate::crew::host_tools::only_the_hosts;
use crate::web::EventSink;

mod antigravity_sign_in;
mod ask_rules;
mod auth_status;
mod briefing;
mod chat_mcp;
mod command_loop;
mod driver;
mod gates;

mod activity;
pub(crate) use activity::{ParentActivity, ParentActivitySource};
mod close;
mod codex_removal;
mod discard_empty;
mod end_chat;
mod exit;
pub(crate) use gates::{
    gate_mcp_servers, is_claude_agent_acp, is_reopen_unsupported, is_unanswered, ApiKey, AuthCredential,
    ConfigOptionValue, GatewayAuthInput, SubagentSessions,
};
mod fork_launch;
pub(crate) use fork_launch::{ForkLaunch, NoForkLaunch};
mod handover;
mod history;
mod import_load;
mod import_session_history;
mod late_record;
mod launch;
mod member_apps;
pub use ask_rules::{AskRules, BackgroundWork, OpenedWith};
pub(crate) use ask_rules::{NoAskRules, ACP_SESSION_WORKING};
pub use chat_mcp::ChatMcpError;
pub use launch::{AgentLaunch, LaunchRecipe};
pub(crate) use member_apps::AppsNow;
mod import_steps;
mod child_requests;
mod native_subagents;
mod outliving;
mod option_restore;
mod claude_commands;
mod claude_setup;
mod initial_options;
pub use initial_options::InitialOptions;
mod lost_session;
pub(crate) use lost_session::{strip_lost_tag, ACP_SESSION_LOST};
mod mode_restore;
use mode_restore::Reopener;
#[cfg(test)]
mod claude_protocol_loop_tests;
mod npx_missing_bin;
mod npx_selfheal;
mod option_ack;
mod subagent_settle;
mod project_binding;
mod prompt_suggestions;
#[cfg(test)]
mod prompt_suggestions_tests;
mod codex_quota_error;
mod quota;
mod claude_status;
pub(crate) use claude_status::EVENT_CLAUDE_USAGE_UPDATE;
mod reopen;
mod reopen_gate;
mod session_ext;
pub(crate) use session_ext::{is_final_refusal, tagged_reopen_error, NotReopened, ReopenCall};
#[cfg(test)]
mod wire_error_props_tests;
pub use reopen_gate::HostMove;
pub use discard_empty::EmptyChatDiscard;
mod sign_in;
pub(crate) mod auth_cancel;
pub(crate) use auth_cancel::AUTH_CANCELLED;
mod codex_gateway;
mod spawn_error;
mod steer;
pub use steer::SteerResult;
pub(crate) use steer::{STEERING_METHOD, STEERING_UNSUPPORTED};
#[cfg(test)]
pub(crate) use steer::supports_steering;
#[cfg(test)]
mod steer_tests;
pub(crate) mod stderr_ring;
mod time_limits;
pub use time_limits::*;
mod timeouts;
mod turn;
#[cfg(test)]
mod race_turn_props_tests;
mod update_gate;
mod claude_signals;
mod opencode;
mod opencode_errors;
mod opencode_prompt;
pub(crate) mod opencode_safety;
mod opencode_sessions;
pub(crate) use opencode_sessions::{mend_gone_choices, skip_gone_choice};
mod opencode_status;
mod opencode_turns;
mod wire;
mod worktree_branch;

use crate::telemetry::catalog::{AgentFailure, AgentFailureClass, AgentKind, AgentStage};
use ask_rules::session_meta;
use briefing::{Briefing, Channel};
use close::*;
use command_loop::*;
use driver::*;
use exit::{ExitIntent, ExitSignal};
use gates::*;
use reopen_gate::{ReopenGates, ReopenMark};
use stderr_ring::*;
use turn::*;
use wire::*;

pub(crate) use turn::PromptAcceptHook;
#[cfg(test)]
mod test_driver;
#[cfg(test)]
pub(crate) use test_driver::{FakeAuth, FakeDriver, FakeTurn};
#[cfg(test)]
mod agent_tools_loop_tests;
#[cfg(test)]
mod vendor_loop_tests;
#[cfg(test)]
mod opencode_composer_loop_tests;
#[cfg(test)]
mod codex_contract_tests;
#[cfg(test)]
mod codex_vendor_loop_tests;
#[cfg(test)]
mod claude_wire_loop_tests;
#[cfg(test)]
mod opencode_tools_loop_tests;
#[cfg(test)]
mod background_commands_tests;
#[cfg(test)]
mod command_work_tests;
#[cfg(test)]
mod legacy_model_switch_tests;
#[cfg(test)]
mod native_messages_tests;
#[cfg(test)]
mod native_subagents_loop_tests;
#[cfg(test)]
mod native_subagent_message_tests;
#[cfg(test)]
mod native_subagent_work_tests;
#[cfg(test)]
mod outliving_loop_tests;
#[cfg(test)]
mod native_subagents_tests;
#[cfg(test)]
mod subagent_settle_tests;
#[cfg(test)]
mod child_approval_loop_tests;
#[cfg(test)]
mod child_requests_loop_tests;
#[cfg(test)]
mod crew_approvals_loop_tests;
#[cfg(test)]
mod orchestrated_cards_tests;
#[cfg(test)]
mod orchestrated_origin_tests;
#[cfg(test)]
pub(crate) mod real_loop_tests;

pub(crate) use history::*;
pub use reopen::*;
pub use spawn_error::*;
pub use timeouts::*;
pub(crate) use worktree_branch::*;

/// How long to wait for the agent to answer `initialize` before treating the
/// spawn as failed (and tearing the child down). Slow-starting agents get
/// more; see [`initialize_timeout`].
const INIT_TIMEOUT: Duration = Duration::from_secs(30);
/// How long to wait for `session/new` before returning an error to the caller.
///
/// 60s accommodates agents whose `session/new` handler fetches a model list
/// from a remote service on a cold start (e.g. `pi-acp`, which can exceed the
/// former 30s budget on first launch). Overridable for diagnostics via
/// [`session_new_timeout`].
const SESSION_NEW_TIMEOUT: Duration = Duration::from_secs(60);
/// How long to wait for `session/load` / `session/resume` before returning an
/// error to the caller. Without a bound, a wedged agent parks the renderer's
/// "reconnecting" state forever (the reopened chat can never recover). 60s
/// matches the `session/new` budget: a load replays the full conversation and
/// can legitimately take a while on large histories.
const SESSION_REOPEN_TIMEOUT: Duration = Duration::from_secs(60);
/// How long to wait, after `session/cancel`, for the agent to honor the cancel
/// and reply to the in-flight prompt before we forcibly resolve the turn.
const CANCEL_GRACE: Duration = Duration::from_secs(5);
/// Upper bound on joining a driver thread during `kill`/`kill_all`, so app exit
/// can never hang on a wedged agent.
const JOIN_TIMEOUT: Duration = Duration::from_secs(5);

/// Stable error-code prefix for issue #837's split-brain guard: `resume_session`
/// (and `load_session`) on a session whose owning live agent still has a turn
/// in flight. Conservative rejection — the caller may retry once the original
/// turn completes, or transfer ownership explicitly after stopping the old
/// agent. Renderers and the WS layer prefix-match this string.
pub const ACP_SESSION_OWNED_BY_OTHER: &str = "ACP_SESSION_OWNED_BY_OTHER";

/// Outcome of creating a new session, returned to the command caller.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NewSessionOutcome {
    pub session_id: SessionId,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub modes: Option<agent_client_protocol::v1::schema::SessionModeState>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub models: Option<SessionModelState>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub config_options: Option<Vec<SessionConfigOption>>,
    /// Canonical quick-chat folder. Absent for a project chat.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cwd: Option<String>,
    #[serde(skip)]
    pub antigravity_tier: Option<String>,
}

/// Trusted server-side context attached to durable session registration.
#[derive(Debug, Clone, Default)]
pub struct SessionCreationContext {
    pub project_id: Option<String>,
    pub ephemeral: bool,
    /// When set on an ephemeral session, the host still injects the plan-MCP
    /// server (normally skipped for ephemeral one-shots) so the session can be
    /// promoted to a durable chat later via `promote_session` without losing
    /// the plan tool. Meaningless for non-ephemeral sessions (always injected).
    pub promotable: bool,
    /// An ephemeral session that never becomes a chat (`session_ext`).
    pub throwaway: bool,
    /// Set by the subagent orchestrator: this session is an orchestrated
    /// child, routed under the chat named by the origin. The driver seeds
    /// the child route from it inside `session/new`, so the child's
    /// permission requests, questions and transcript surface in the chat.
    /// The host injects the `troupe` MCP server for such a session (it may
    /// recurse while the engine's depth setting allows).
    pub child_origin: Option<ChildOrigin>,
    /// Worktree path the agent runs in (CAP-3). When set, the durable record
    /// carries it so relaunch reattaches without a second `git worktree add`
    /// and the chat indicator (CAP-6) survives reload. State isolation still
    /// keys on `cwd` (the worktree path) — this field is for the indicator +
    /// deleted-worktree fallback only.
    pub worktree_path: Option<String>,
    /// Worktree branch (`chat/{id}`) — paired with `worktree_path`.
    pub worktree_branch: Option<String>,
    /// Extra absolute workspace roots. Applied only when the agent advertises
    /// `additionalDirectories`.
    pub additional_directories: Vec<String>,
    /// The client `commandId` of the creating request, stamped on the durable
    /// record so a resend finds the session after ledger eviction or a host
    /// restart. Ephemeral sessions are live-only and carry no durable stamp.
    pub command_id: Option<String>,
    /// How the host answers an ephemeral session's permission requests.
    /// `None` cancels every request.
    pub tool_allowlist: Option<crate::acp::session::ToolAllowlist>,
    /// Set when this session is a quick chat. The value is the host-minted
    /// folder id. The client does not choose it.
    pub quick_chat_id: Option<String>,
    /// Set by the host for a chat it opens in a folder it owns with no
    /// project (a crew member's home), to that folder's checked real path:
    /// registered as a quick chat with no quick-chat folder, and only when
    /// the chat's folder still resolves to it.
    pub home_chat: Option<std::path::PathBuf>,
    /// The chat whose agent started this one (`start_chat`).
    pub started_by: Option<String>,
    /// Set for a session the host opens only to read an account's limits. Its
    /// turns are not counted in usage stats.
    pub quota_probe: bool,
    /// What the chat asks about whatever the settings of the agent allow. A
    /// child session gets its own from the work it is for.
    pub ask_rules: AskRules,
    /// Values to open the session with, where the agent takes them with
    /// `session/new`. The caller sets what the answer does not show.
    pub initial_options: InitialOptions,
}

/// Where an orchestrated child session renders: every id the child's route
/// needs, supplied by the engine (no parent walk on the driver).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChildOrigin {
    /// The chat the child renders in (never itself a child session).
    pub root_session_id: String,
    /// The session that spawned the child: the chat, or another child.
    pub parent_session_id: String,
    /// The dispatch of the run that spawned this one (nested runs).
    pub parent_dispatch_id: Option<String>,
    /// This run's dispatch tool call id, `termul-subagent:<run id>`.
    pub dispatch_id: String,
    /// 1 = the chat's agent spawned the run directly.
    pub depth: u8,
    /// The user's profile for this run allows every tool: the host answers
    /// the child's own permission requests with their allow-once option
    /// instead of asking in the chat. Never set from an agent's input.
    pub auto_approve: bool,
    /// The chat turn the child works for.
    pub work: crate::acp::work_turn::WorkTurn,
}

impl ChildOrigin {
    fn ask_rules(&self) -> AskRules {
        if self.work.asking().is_some() {
            return AskRules::All;
        }
        // A sub-agent of a member runs in the mode of its own profile.
        crate::crew::asking::ask_rules_of(&self.root_session_id).min(AskRules::NoTimers)
    }
}

/// Commands sent from Tauri command handlers to an agent's driver thread.
///
/// Every variant that expects a result carries a `oneshot::Sender`; the driver
/// thread fulfills it after performing the protocol exchange. All payloads are
/// `Send`, so the awaiting command future stays `Send`.
enum AcpCommand {
    NewSession {
        cwd: String,
        mcp_servers: Vec<McpServer>,
        stable_agent_namespace: Option<String>,
        runtime_agent_id: String,
        project_id: Option<String>,
        ephemeral: bool,
        child_origin: Option<ChildOrigin>,
        worktree_path: Option<String>,
        worktree_branch: Option<String>,
        additional_directories: Vec<PathBuf>,
        command_id: Option<String>,
        tool_allowlist: Option<crate::acp::session::ToolAllowlist>,
        quick_chat_id: Option<String>,
        home_chat: Option<std::path::PathBuf>,
        started_by: Option<String>,
        quota_probe: bool,
        throwaway: bool,
        ask_rules: AskRules,
        initial: InitialOptions,
        reply: oneshot::Sender<Result<NewSessionOutcome, String>>,
    },
    LoadSession {
        session_id: SessionId,
        cwd: String,
        additional_directories: Vec<PathBuf>,
        /// `None` sends no MCP servers, the host's own included: only a
        /// history import does that. Every other reopen carries `Some`.
        mcp_servers: Option<Vec<McpServer>>,
        /// Record the replayed history as durable records of the session
        /// instead of dropping it (see `import_session_history`).
        import_history: bool,
        /// Set when reloading an orchestrated subagent's private session so the
        /// driver marks it ephemeral and seeds its child route once `session/load`
        /// succeeds (after replayed history is dropped).
        child_origin: Option<ChildOrigin>,
        ask_rules: AskRules,
        /// Held until the driver is done with it. `None` for a sub-agent, which
        /// no other agent has.
        mark: Option<Arc<ReopenMark>>,
        reply: oneshot::Sender<Result<SessionReopenOutcome, String>>,
    },
    ResumeSession {
        session_id: SessionId,
        cwd: String,
        additional_directories: Vec<PathBuf>,
        /// See [`AcpCommand::LoadSession`].
        mcp_servers: Option<Vec<McpServer>>,
        ask_rules: AskRules,
        /// Held until the driver is done with it. One in place asks the agent
        /// also when it holds the session live, to give it other ask rules. That
        /// is refused with [`ACP_SESSION_WORKING`] while it still does something
        /// there, and with a plain message when it no longer holds the session.
        mark: Arc<ReopenMark>,
        reply: oneshot::Sender<Result<SessionReopenOutcome, String>>,
    },
    DeleteSession {
        session_id: SessionId,
        reply: oneshot::Sender<Result<(), String>>,
    },
    CloseSession {
        session_id: SessionId,
        /// Refuse the close when the agent works on the session, instead of
        /// ending that work. A refusal changes nothing.
        only_idle: Option<launch::LeftCopy>,
        reply: oneshot::Sender<Result<(), String>>,
    },
    DisposeEphemeralSession {
        session_id: SessionId,
        reply: oneshot::Sender<Result<(), String>>,
    },
    ListSessions {
        cwd: Option<String>,
        cursor: Option<String>,
        reply: oneshot::Sender<Result<ListSessionsResponse, String>>,
    },
    SendPrompt {
        session_id: SessionId,
        content: Vec<ContentBlock>,
        /// Story 1.8 T3.2: optional client turn-id (echoed back on
        /// `prompt_complete` for the renderer's `seenTurnIds` idempotent dedup —
        /// FR11). `None` for desktop/older clients (dedup is a no-op).
        turn_id: Option<String>,
        /// Runs on the driver thread right after `try_begin_turn` succeeds and
        /// before the turn task is spawned (see [`PromptAcceptHook`]).
        on_accept: Option<PromptAcceptHook>,
        /// Resolves after the driver has claimed the session turn and
        /// registered its completion task. Callers can then process a
        /// following cancellation without racing prompt startup.
        accepted: oneshot::Sender<Result<(), String>>,
        reply: oneshot::Sender<Result<StopReason, String>>,
    },
    CancelPrompt {
        session_id: SessionId,
        /// Cancel only this turn: with another turn active, or none, nothing
        /// happens and the reply is `false`.
        turn_id: Option<String>,
        /// The host stops it itself, because the member did the same step so
        /// many times. With a turn that winds down already nothing happens, as
        /// above.
        in_circles: Option<u32>,
        reply: oneshot::Sender<Result<bool, String>>,
    },
    /// Send user input into the session's running turn
    /// (`_session/steering`, see `steer.rs`).
    Steer {
        session_id: SessionId,
        /// Only this turn may take it (client turn id). `None` for whichever
        /// turn runs.
        turn_id: Option<String>,
        content: Vec<ContentBlock>,
        reply: oneshot::Sender<Result<SteerResult, String>>,
    },
    /// Stop one subagent of chat `root_session_id` (`session/cancel` for its
    /// child session when the agent offers it).
    StopSubagent {
        root_session_id: String,
        subagent_id: String,
        reply: oneshot::Sender<
            Result<
                crate::acp::subagents::StopSubagentOutcome,
                crate::acp::subagents::StopSubagentError,
            >,
        >,
    },
    /// Stop the subagents inside the agent of the chat that work in one of its
    /// turns `turns`, as far as the agent lets the host.
    StopSubagentsIn {
        root_session_id: String,
        turns: std::collections::HashSet<String>,
    },
    /// Upsert an orchestrated subagent's record into the chat it renders in
    /// and deliver its card (announce, change, resume, or settle + result).
    /// Sent by the orchestrator engine to the chat's agent driver; registers
    /// no route.
    UpsertSubagent {
        record: crate::acp::subagents::Subagent,
        /// The settle result text, when this is the settle card.
        content: Option<String>,
        /// True only for an explicit resume (`subagent_send` on an idle run),
        /// which intentionally transitions `Idle -> Running`. Normal change
        /// cards leave this false so a late pre-settle card cannot undo settle.
        allow_resume: bool,
        reply: oneshot::Sender<Result<(), String>>,
    },
    /// Session ids whose workspace roots are registered on this agent's
    /// driver — the authoritative "which live agent owns which session" set
    /// (issue #837: `list_agents` payload extension). A session id appears
    /// here exactly when `OwnsSession` for it would answer `true`.
    SessionIds {
        reply: oneshot::Sender<Result<Vec<String>, String>>,
    },
    /// Session ids the agent works in outside a prompt turn now
    /// (`session::unprompted`).
    WorkingSessionIds {
        reply: oneshot::Sender<Result<Vec<String>, String>>,
    },
    /// The commands the agent left running, per owned session that lists any
    /// (`session::background_commands`).
    BackgroundCommands {
        reply: oneshot::Sender<Result<crate::acp::session::BackgroundCommandsSnapshot, String>>,
    },
    /// The canonical workspace root of every session registered on this
    /// agent's driver (`(session id, root)`), for the destructive-operation
    /// guard.
    SessionRoots {
        reply: oneshot::Sender<Result<Vec<(String, PathBuf)>, String>>,
    },
    OwnsSession {
        session_id: SessionId,
        reply: oneshot::Sender<Result<bool, String>>,
    },
    /// The ask rules and folders a session was opened with.
    OpenedWithOf {
        session_id: SessionId,
        reply: oneshot::Sender<Result<OpenedWith, String>>,
    },
    /// What the agent of a session does that ends with the session.
    BackgroundWorkOf {
        session_id: SessionId,
        reply: oneshot::Sender<Result<BackgroundWork, String>>,
    },
    IsEphemeralSession {
        session_id: SessionId,
        reply: oneshot::Sender<Result<bool, String>>,
    },
    /// Promote a backend-ephemeral session to durable: register the
    /// persistence metadata captured at `session/new` and clear the ephemeral
    /// mark. Idempotent for already-durable sessions; unknown sessions error.
    /// Replies whether the session went from ephemeral to durable just now
    /// (`false` for an idempotent promote of a durable session).
    PromoteSession {
        session_id: SessionId,
        reply: oneshot::Sender<Result<bool, String>>,
    },
    IsTurnActive {
        session_id: SessionId,
        reply: oneshot::Sender<Result<bool, String>>,
    },
    /// Report the activity evidence the idle reaper reads (see
    /// [`crate::acp::AgentActivity`]).
    ActivityProbe {
        reply: oneshot::Sender<Result<crate::acp::AgentActivity, String>>,
    },
    WaitTurnIdle {
        session_id: SessionId,
        reply: oneshot::Sender<Result<(), String>>,
    },
    /// The modes and options of a session, as its agent reports them now;
    /// `None` for one that is not open.
    ReportedControls {
        session_id: SessionId,
        reply: oneshot::Sender<Result<Option<ReportedControls>, String>>,
    },
    SetMode {
        session_id: SessionId,
        mode_id: String,
        /// Answers the modes the agent reported meanwhile.
        reply: oneshot::Sender<Result<Vec<String>, String>>,
    },
    SetModel {
        session_id: SessionId,
        model_id: String,
        reopens: Arc<ReopenGates>,
        /// Answers [`OptionSet::during_reopen`].
        reply: oneshot::Sender<Result<bool, String>>,
    },
    SetConfigOption {
        session_id: SessionId,
        config_id: String,
        value: ConfigOptionValue,
        reopens: Arc<ReopenGates>,
        reply: oneshot::Sender<Result<OptionSet, String>>,
    },
    RespondPermission {
        request_id: String,
        outcome: RequestPermissionOutcome,
        reply: oneshot::Sender<Result<(), String>>,
    },
    AnswerQuestion {
        question_id: String,
        values: Option<Vec<String>>,
        reply: oneshot::Sender<Result<(), String>>,
    },
    /// Run the ACP `authenticate` method with the given method id.
    Authenticate {
        method_id: String,
        credential: Option<AuthCredential>,
        reply: oneshot::Sender<Result<(), String>>,
    },
    Logout {
        reply: oneshot::Sender<Result<(), String>>,
    },
    RespondElicitation {
        request_id: String,
        action: String,
        content: Option<serde_json::Map<String, Value>>,
        reply: oneshot::Sender<Result<(), String>>,
    },
    SessionExt(session_ext::Job),
    /// Ask the driver thread to wind down its connection and exit.
    Shutdown,
}

/// The answer of an agent that took a config option.
pub(crate) struct OptionSet {
    /// All its options after that, if it answered with them.
    pub(crate) options: Option<Vec<SessionConfigOption>>,
    /// The modes it reported meanwhile.
    pub(crate) reported: Vec<String>,
    /// The host reopens the session now, and the agent may start it anew without
    /// this value.
    pub(crate) during_reopen: bool,
}

pub(crate) struct StartedPrompt {
    completion: oneshot::Receiver<Result<StopReason, String>>,
}

/// Result of a successful `initialize` handshake, carried back to the spawning
/// task: the negotiated capabilities plus every advertised authentication
/// method (opaque `id`/`name`/optional `description`). The renderer needs the
/// full method metadata to present a Sign-in action and call
/// `authenticate(methodId)` before `session/new`.
struct InitOutcome {
    capabilities: AgentCapabilities,
    auth_methods: Vec<AuthMethodInfo>,
}

/// A failed `initialize`. `class` is `None` for host-side failures, which
/// error reports leave out.
struct InitFailure {
    message: String,
    class: Option<AgentFailureClass>,
}

/// Authoritative spawn result returned by [`AcpManager::spawn`] and mirrored
/// verbatim by the WS `spawn_agent` handler (CAP-4: metadata delivery cannot depend on a session
/// subscription that does not yet exist). Carries everything the renderer needs
/// to populate the store synchronously: the negotiated capabilities, advertised
/// auth methods, host-auth readiness, and stable namespace. The
/// `acp:agent_spawned` event is still emitted for observers but is no longer the
/// source of truth — the spawn response is. Serialized camelCase on the wire
/// (the `WsReply` payload every carrier shares).
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SpawnOutcome {
    pub agent_id: AgentId,
    pub capabilities: AgentCapabilities,
    /// Every authentication method the agent advertised at `initialize`. Always
    /// serialized (as `[]` when empty) so the renderer sees a stable field.
    pub auth_methods: Vec<AuthMethodInfo>,
    /// True only when the host validated and prepared authentication for its
    /// managed Claude ACP installation before starting the agent.
    pub host_auth_ready: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stable_namespace: Option<String>,
}

/// Internal failure payload from a single [`AcpManager::spawn_attempt`] run.
struct SpawnAttemptError {
    message: String,
    diagnostic: String,
    stderr_tail: String,
    shutdown_refused: bool,
    /// Reported only when no retry follows, so a healed npx retry reports
    /// nothing and a failed one reports once.
    failure: Option<AgentFailure>,
}

fn report_agent_failure(failure: Option<AgentFailure>) {
    if let Some(failure) = failure {
        crate::telemetry::record(crate::telemetry::catalog::TelemetryEvent::AgentFailed(failure));
    }
}

impl SpawnAttemptError {
    fn plain(message: String) -> Self {
        Self {
            message,
            diagnostic: String::new(),
            stderr_tail: String::new(),
            shutdown_refused: false,
            failure: None,
        }
    }

    fn shutdown_refused(message: String) -> Self {
        Self {
            message,
            diagnostic: String::new(),
            stderr_tail: String::new(),
            shutdown_refused: true,
            failure: None,
        }
    }
}

/// What a spawn opens: the Project selects the Claude and Codex Account, and
/// the chat the agent is started for can select its own Account.
#[derive(Debug, Clone, Default)]
pub struct SpawnScope {
    pub project_id: Option<String>,
    pub chat: crate::acp::claude_agent::LaunchChat,
}

/// Identity-rich summary of a live agent (CAP-11). Returned by the WS
/// `list_agents` handler so
/// clients can render/agent-route without a second lookup. `configId` and
/// `namespace` are omitted when absent (`skip_serializing_if`).
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentSummary {
    pub id: AgentId,
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub config_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub namespace: Option<String>,
    pub capabilities: AgentCapabilities,
    /// Session ids whose workspace roots are registered on this agent's
    /// driver — the authoritative ownership set (issue #837). Always
    /// serialized (as `[]` when the agent owns no session) so web clients can
    /// answer "which live agent owns this session" from the `list_agents`
    /// reply alone, without a per-agent round-trip.
    pub owns_session: Vec<String>,
    /// Owned sessions the agent works in outside a prompt turn now, so a
    /// client that opens one later shows it busy. Always serialized.
    pub working_sessions: Vec<String>,
    /// The commands the agent left running, by owned session, so a client
    /// that opens the chat later lists them. Always serialized.
    pub background_commands: crate::acp::session::BackgroundCommandsSnapshot,
    /// The `commandId` of the `spawn_agent` that created this agent. In-process
    /// only: never serialized to clients.
    #[serde(skip)]
    pub command_id: Option<String>,
}

/// Test-only record of what the idle reaper did to a fake agent (issue #837
/// reaper tests): the sessions disposed before the stop, and whether the
/// driver observed the `Shutdown` command.
#[cfg(test)]
pub(crate) struct ReapRecord {
    pub disposed: parking_lot::Mutex<Vec<String>>,
    pub shut_down: parking_lot::Mutex<bool>,
    /// What the fake driver answers to an activity probe; tests edit it.
    pub activity: parking_lot::Mutex<crate::acp::AgentActivity>,
    /// Probes answered so far.
    pub probes: parking_lot::Mutex<usize>,
    /// When `Some(n)`, a turn begins as the n-th probe is answered (that
    /// answer already reports it), modelling activity landing mid-sweep.
    pub turn_begins_at_probe: parking_lot::Mutex<Option<usize>>,
    /// The fake driver refuses to dispose a session, as the real one does when a prompt came.
    pub refuses_disposal: parking_lot::Mutex<bool>,
}

/// Registry entry for a live agent.
struct AgentEntry {
    command_tx: mpsc::UnboundedSender<AcpCommand>,
    capabilities: AgentCapabilities,
    stable_namespace: Option<String>,
    /// Human-readable agent name + stable config identity captured from the
    /// spawn-time [`AgentConfig`] (surfaced by [`AcpManager::list_agent_summaries`]).
    name: String,
    config_id: Option<String>,
    join_handle: Option<JoinHandle<()>>,
    /// Why the host is stopping this agent, set before the driver is asked to
    /// shut down. The driver thread's teardown reads it to choose the events
    /// every sink receives (see [`ExitSignal`]).
    exit: Arc<ExitSignal>,
    /// The spawn's `commandId` and handshake facts (see [`SpawnStamp`]).
    stamp: SpawnStamp,
}

/// What a spawn stamps on its agent: the client `commandId` (a resent
/// `spawn_agent` finds the live agent by it) plus the handshake facts a
/// resend needs to rebuild the original [`SpawnOutcome`]. Carries no config,
/// env or credential.
#[derive(Debug, Clone, Default)]
struct SpawnStamp {
    command_id: Option<String>,
    auth_methods: Vec<AuthMethodInfo>,
    host_auth_ready: bool,
    /// Where an `agy acp` launch keeps the rules that let it act unasked.
    cli_guard: Option<crate::acp::antigravity_guard::CliGuard>,
}

/// Manages all ACP agents, mirroring the `PtyManager` ownership pattern.
///
/// # AppHandle coupling (Story 1.1 / architecture D2)
///
/// `AcpManager` is **transport-neutral**: it holds `Vec<Arc<dyn EventSink>>`
/// and fans every `acp:*` event out through them. It does NOT hold a Tauri
/// `AppHandle`. The desktop app and the standalone `termul-server` binary both
/// construct it with a `WsRelaySink`-backed sink list (see `lib.rs`,
/// `server_main.rs`).
///
/// No code under `src-tauri/src/acp/` may call `app.emit("acp:..")` directly
/// (AC7); all emission goes through [`events::fan_out`] against `self.sinks`.
pub struct AcpManager {
    sinks: Vec<Arc<dyn EventSink>>,
    agents: Arc<Mutex<HashMap<AgentId, AgentEntry>>>,
    /// Set by `kill_all_checked` under the `agents` lock before the map is
    /// drained; checked by `spawn_with_sinks` under the same lock at the
    /// insertion point so a spawn that finished initializing after the drain
    /// cannot register a driver `kill_all_checked` will never stop or join
    /// (its session writer would also outlive `shutdown_persistence` without
    /// a closed status). Mirrors the persistence-side `process_shutdown`
    /// flag so the gate also applies when persistence is absent.
    process_shutdown: AtomicBool,
    persistence: Option<Arc<SessionPersistence>>,
    /// Host-injected `troupe` MCP server (exposes the `plan` tool; one shared TCP listener across
    /// all sessions, started EAGERLY in the constructor so the first
    /// `new_session_with_context` doesn't block a Tokio worker thread on the
    /// bind + port-publish handshake). Injects a self-spawned stdio child
    /// into every non-ephemeral session's `mcp_servers`; the child forwards
    /// `plan` calls back here, and `host_mcp::emit_plan_update` emits a
    /// synthetic `acp:plan_update` so the existing renderer `PlanPanel`
    /// renders it. See `host_mcp::mod` + the spec
    /// `spec-acp-host-todo-plan-tool.md`.
    host_plan_server: Arc<crate::acp::host_mcp::parent::HostPlanServer>,
    /// Host-wide Claude auth and managed-install identity. Only the verified
    /// host-installed Claude entrypoint can receive its keychain credential.
    claude_agent: Arc<crate::acp::claude_agent::ClaudeAgentService>,
    /// Host-wide Codex Account homes. Only `acp-registry:codex-acp` receives
    /// a `CODEX_HOME`. Test managers leave this inactive.
    codex_agent: Arc<crate::acp::codex_agent::CodexAgentService>,
    /// Host-wide Antigravity Account homes. Only
    /// `acp-registry:antigravity-acp` receives a `GEMINI_HOME`. Test managers
    /// leave this inactive.
    antigravity_agent: Arc<crate::acp::antigravity_agent::AntigravityAgentService>,
    launches: Mutex<HashMap<AgentId, AgentLaunch>>,
    recipes: Arc<Mutex<HashMap<SessionId, LaunchRecipe>>>,
    /// The recipes of agents that still hold a chat which reopened on another
    /// agent, oldest first. The newest live one is used again once the agent
    /// of `recipes` stops (see `forget_recipes_without_agent`).
    earlier_recipes: launch::EarlierRecipes,
    /// Host records of chats with no history writer, waiting for one.
    late_records: Arc<late_record::LateRecords>,
    /// Chats whose launch recipe must survive an idle reap. Both the Claude
    /// and the Codex limit supervisors hold a chat here while it waits for
    /// its limit to reset, and release it when that wait ends.
    kept_recipes: Mutex<std::collections::HashSet<String>>,
    /// The mode and options of the chats that were reopened to ask about
    /// something else (`ask_rules`), until they are set again.
    lost_in_reopen: Mutex<HashMap<SessionId, ask_rules::Lost>>,
    /// The apps the live chats of crew members were opened with (`member_apps`).
    opened_apps: Mutex<HashMap<(AgentId, SessionId), member_apps::OpenedApps>>,
    claude_limit: std::sync::OnceLock<crate::acp::claude_limit::ClaudeLimitHandle>,
    codex_limit: std::sync::OnceLock<crate::acp::codex_limit::CodexLimitHandle>,
    antigravity_limit: std::sync::OnceLock<crate::acp::antigravity_limit::AntigravityLimitHandle>,
    /// The host MCP server list chats resolve their saved ids against (see
    /// `chat_mcp`); unset, the installed automation service's list.
    mcp_registry: std::sync::OnceLock<crate::automation::mcp::ProjectMcpServers>,
    reopen_gates: Arc<reopen_gate::ReopenGates>,
    starting_turns: Arc<crate::web::starting_turns::StartingTurns>,
    /// The orchestrator's view of the runs each agent parents (issue #2222).
    /// Weak: the engine owns an `Arc` of this manager.
    parent_activity: Mutex<Option<std::sync::Weak<dyn ParentActivitySource>>>,
    /// The chats and turns of [`Self::stop_subagents_in`].
    #[cfg(test)]
    pub(crate) stopped_in: Mutex<Vec<(String, std::collections::HashSet<String>)>>,
}

impl AcpManager {
    /// Loopback port of the in-process host tool listener the agents' MCP
    /// children connect to.
    #[must_use]
    pub fn host_plan_server_port(&self) -> u16 {
        self.host_plan_server.port()
    }

    /// Create a new manager that fans `acp:*` events out to the given sinks.
    ///
    /// Pass a `WsRelaySink`-backed list (the desktop app and the headless
    /// `termul-server` binary both do). An empty `vec![]` is legal (used by unit tests that only
    /// exercise the command channel) — `fan_out` over zero sinks is a no-op.
    #[must_use]
    pub fn new(sinks: Vec<Arc<dyn EventSink>>) -> Self {
        Self::with_claude_agent(
            sinks,
            Arc::new(crate::acp::claude_agent::ClaudeAgentService::without_host_state()),
        )
    }

    /// Create a manager that uses the host-wide Claude auth store and managed
    /// install root. Used by desktop and standalone server; browser sessions
    /// share this manager and can use the credentials but cannot manage them.
    #[must_use]
    pub fn with_claude_agent(
        sinks: Vec<Arc<dyn EventSink>>,
        claude_agent: Arc<crate::acp::claude_agent::ClaudeAgentService>,
    ) -> Self {
        #[cfg(unix)]
        let _ = crate::acp::browser_shim::host_shim_dir();
        let host_plan_server =
            crate::acp::host_mcp::parent::HostPlanServer::start(sinks.clone(), None);
        Self {
            sinks,
            agents: Arc::new(Mutex::new(HashMap::new())),
            process_shutdown: AtomicBool::new(false),
            persistence: None,
            host_plan_server,
            claude_agent,
            codex_agent: Arc::new(crate::acp::codex_agent::CodexAgentService::without_host_state()),
            antigravity_agent: Arc::new(
                crate::acp::antigravity_agent::AntigravityAgentService::without_host_state(),
            ),
            launches: Mutex::new(HashMap::new()),
            recipes: Arc::default(),
            earlier_recipes: Arc::default(),
            late_records: Arc::default(),
            kept_recipes: Mutex::new(std::collections::HashSet::new()),
            lost_in_reopen: Mutex::default(),
            opened_apps: Mutex::default(),
            claude_limit: std::sync::OnceLock::new(),
            codex_limit: std::sync::OnceLock::new(),
            antigravity_limit: std::sync::OnceLock::new(),
            mcp_registry: std::sync::OnceLock::new(),
            reopen_gates: Arc::default(),
            starting_turns: Arc::default(),
            parent_activity: Mutex::new(None),
            #[cfg(test)]
            stopped_in: Mutex::default(),
        }
    }

    /// [`with_claude_agent`](Self::with_claude_agent) plus the host Codex
    /// Account service. Desktop and `troupe-server` pass both.
    #[must_use]
    pub fn with_host_agents(
        sinks: Vec<Arc<dyn EventSink>>,
        claude_agent: Arc<crate::acp::claude_agent::ClaudeAgentService>,
        codex_agent: Arc<crate::acp::codex_agent::CodexAgentService>,
    ) -> Self {
        let mut manager = Self::with_claude_agent(sinks, claude_agent);
        manager.codex_agent = codex_agent;
        manager
    }

    /// Create the standalone manager sharing one durable store with the relay.
    #[must_use]
    pub fn with_persistence(
        sinks: Vec<Arc<dyn EventSink>>,
        persistence: Arc<SessionPersistence>,
    ) -> Self {
        Self::with_persistence_and_claude_agent(
            sinks,
            persistence,
            Arc::new(crate::acp::claude_agent::ClaudeAgentService::without_host_state()),
        )
    }

    /// Create the standalone manager with durable event storage and the shared
    /// host Claude auth/install state.
    #[must_use]
    pub fn with_persistence_and_claude_agent(
        sinks: Vec<Arc<dyn EventSink>>,
        persistence: Arc<SessionPersistence>,
        claude_agent: Arc<crate::acp::claude_agent::ClaudeAgentService>,
    ) -> Self {
        // Host start: claim this process's browser-shim dir and sweep the dirs
        // that killed hosts left behind. `with_claude_agent` does the same for
        // a desktop host whose session store failed to open.
        #[cfg(unix)]
        let _ = crate::acp::browser_shim::host_shim_dir();
        let host_plan_server = crate::acp::host_mcp::parent::HostPlanServer::start(
            sinks.clone(),
            Some(Arc::clone(&persistence)),
        );
        Self {
            sinks,
            agents: Arc::new(Mutex::new(HashMap::new())),
            process_shutdown: AtomicBool::new(false),
            persistence: Some(persistence),
            host_plan_server,
            claude_agent,
            codex_agent: Arc::new(crate::acp::codex_agent::CodexAgentService::without_host_state()),
            antigravity_agent: Arc::new(
                crate::acp::antigravity_agent::AntigravityAgentService::without_host_state(),
            ),
            launches: Mutex::new(HashMap::new()),
            recipes: Arc::default(),
            earlier_recipes: Arc::default(),
            late_records: Arc::default(),
            kept_recipes: Mutex::new(std::collections::HashSet::new()),
            lost_in_reopen: Mutex::default(),
            opened_apps: Mutex::default(),
            claude_limit: std::sync::OnceLock::new(),
            codex_limit: std::sync::OnceLock::new(),
            antigravity_limit: std::sync::OnceLock::new(),
            mcp_registry: std::sync::OnceLock::new(),
            reopen_gates: Arc::default(),
            starting_turns: Arc::default(),
            parent_activity: Mutex::new(None),
            #[cfg(test)]
            stopped_in: Mutex::default(),
        }
    }

    /// [`with_persistence_and_claude_agent`](Self::with_persistence_and_claude_agent)
    /// plus the host Codex Account service.
    #[must_use]
    pub fn with_persistence_and_host_agents(
        sinks: Vec<Arc<dyn EventSink>>,
        persistence: Arc<SessionPersistence>,
        claude_agent: Arc<crate::acp::claude_agent::ClaudeAgentService>,
        codex_agent: Arc<crate::acp::codex_agent::CodexAgentService>,
    ) -> Self {
        let mut manager = Self::with_persistence_and_claude_agent(sinks, persistence, claude_agent);
        manager.codex_agent = codex_agent;
        manager
    }

    /// Use the host Antigravity Account service. Desktop and `troupe-server`
    /// chain this after [`with_host_agents`](Self::with_host_agents) or
    /// [`with_persistence_and_host_agents`](Self::with_persistence_and_host_agents).
    #[must_use]
    pub fn with_antigravity_agent(
        mut self,
        antigravity_agent: Arc<crate::acp::antigravity_agent::AntigravityAgentService>,
    ) -> Self {
        self.antigravity_agent = antigravity_agent;
        self
    }

    /// The prompts that no agent has yet.
    pub(crate) fn starting_turns(&self) -> &Arc<crate::web::starting_turns::StartingTurns> {
        &self.starting_turns
    }

    #[must_use]
    pub fn persistence(&self) -> Option<Arc<SessionPersistence>> {
        self.persistence.clone()
    }

    /// The canvas call router renderers report their mounts and replies to.
    #[must_use]
    pub fn canvas_router(&self) -> Arc<crate::acp::host_mcp::canvas::CanvasRouter> {
        self.host_plan_server.canvas_router()
    }
    /// Host-authored durable agent-switch marker (CAP-2): the relay numbers,
    /// persists and delivers it through this manager's sinks, then the flush
    /// is the durability boundary. The relay is the only sink on desktop and on
    /// the standalone server.
    pub async fn record_agent_switch(
        &self,
        session_id: String,
        record: AgentSwitchRecord,
    ) -> Result<(), String> {
        let persistence = self
            .persistence
            .as_ref()
            .ok_or_else(|| "session persistence unavailable".to_string())?;
        // The runtime agent id on the event is the OLD session's agent (the
        // marker lands on the old transcript before teardown).
        let agent_id = persistence
            .metadata(&session_id)
            .ok()
            .and_then(|metadata| metadata.runtime_agent_id)
            .map(AgentId)
            .unwrap_or_default();
        record_agent_switch(persistence, &self.sinks, agent_id, session_id, record).await
    }

    /// Rename a worktree's branch by hand (story 16, CAP-5): git rename, rewrite
    /// every session on the worktree (source flips to `user`) and fan out
    /// `worktree_branch_renamed` through this manager's sinks. Shared by the
    /// Tauri command and the write-gated web route; callers own the outcome
    /// log. See [`rename_and_record`].
    pub async fn rename_worktree_branch(
        &self,
        worktree_path: &str,
        old_branch: &str,
        new_branch: &str,
    ) -> Result<(), RenameBranchError> {
        rename_and_record(
            self.persistence.as_deref(),
            &self.sinks,
            worktree_path,
            old_branch,
            new_branch,
            crate::acp::session_persistence::WorktreeBranchSource::User,
        )
        .await
    }

    /// The host's Claude auth and Account service.
    #[must_use]
    pub fn claude_agent(&self) -> &Arc<crate::acp::claude_agent::ClaudeAgentService> {
        &self.claude_agent
    }

    /// The host's Codex Account service.
    #[must_use]
    pub fn codex_agent(&self) -> &Arc<crate::acp::codex_agent::CodexAgentService> {
        &self.codex_agent
    }

    /// The host's Antigravity Account service.
    #[must_use]
    pub fn antigravity_agent(
        &self,
    ) -> &Arc<crate::acp::antigravity_agent::AntigravityAgentService> {
        &self.antigravity_agent
    }

    /// Spawn the Codex ACP agent against one Account's home without the
    /// signed-out gate. The client then calls `authenticate`. `host_auth_ready`
    /// is false so that call is not skipped. A resent `command_id` returns the
    /// agent already stamped with it.
    pub async fn spawn_codex_sign_in(
        &self,
        mut config: AgentConfig,
        account_id: &str,
        command_id: Option<String>,
    ) -> Result<SpawnOutcome, String> {
        if let Some(command_id) = command_id.as_deref() {
            if let Some(outcome) = self.spawn_outcome_by_command_id(command_id) {
                log::info!("[codex-accounts] sign-in spawn reused the agent for this command");
                return Ok(outcome);
            }
        }
        crate::acp::factory_key::normalize_launch_args(&mut config);
        crate::acp::factory_key::inject(&mut config)?;
        self.codex_agent
            .prepare_sign_in_config(&mut config, account_id)
            .await?;
        let outcome = self
            .spawn_with_sinks(
                config,
                false,
                self.sinks.clone(),
                command_id,
                SubagentSessions::Advertise,
            )
            .await?;
        self.admit_codex_sign_in(outcome, account_id).await
    }

    /// Spawn an ACP agent: launch the subprocess, complete `initialize`, and
    /// register the agent. Emits `acp:agent_spawned` on success. Returns a
    /// [`SpawnOutcome`] carrying the authoritative capabilities, auth methods,
    /// host-auth readiness, and stable namespace so the renderer can populate the store
    /// synchronously from the response (CAP-4: the spawn response — not the
    /// async event — is the source of truth).
    pub async fn spawn(&self, config: AgentConfig) -> Result<SpawnOutcome, String> {
        self.spawn_with_command_id(config, None, SpawnScope::default())
            .await
    }

    /// [`spawn`](Self::spawn) stamping the client `commandId` on the agent, so
    /// a resent `spawn_agent` finds it ([`Self::spawn_outcome_by_command_id`]).
    /// `scope` selects the Claude Account of a managed Claude agent and the
    /// Codex Account of `acp-registry:codex-acp`. The renderer reuse key
    /// already includes the project id, and the chat id when the agent opens
    /// one chat, and `renewAgentCredentials` bumps the credential epoch after
    /// a project account switch so a warm process is not reused.
    pub async fn spawn_with_command_id(
        &self,
        mut config: AgentConfig,
        command_id: Option<String>,
        scope: SpawnScope,
    ) -> Result<SpawnOutcome, String> {
        let launch_config = config.clone();
        let (host_auth_ready, claude, codex, antigravity) = self
            .prepare_spawn_config(&mut config, scope.project_id.as_deref(), &scope.chat)
            .await?;
        let outcome = self
            .spawn_with_sinks(
                config,
                host_auth_ready,
                self.sinks.clone(),
                command_id,
                SubagentSessions::Advertise,
            )
            .await?;
        self.record_agent_launch(
            &outcome.agent_id,
            AgentLaunch {
                config: launch_config,
                project_id: scope.project_id,
                claude,
                codex,
                antigravity,
            },
        );
        self.admit_codex_agent(&outcome.agent_id).await?;
        Ok(outcome)
    }

    pub fn set_claude_limit(&self, handle: crate::acp::claude_limit::ClaudeLimitHandle) {
        if self.claude_limit.set(handle).is_err() {
            log::warn!("[claude-limit] supervisor already installed; kept the first");
        }
    }

    #[must_use]
    pub fn claude_limit(&self) -> Option<&crate::acp::claude_limit::ClaudeLimitHandle> {
        self.claude_limit.get()
    }

    pub fn set_codex_limit(&self, handle: crate::acp::codex_limit::CodexLimitHandle) {
        if self.codex_limit.set(handle).is_err() {
            log::warn!("[codex-limit] supervisor already installed; kept the first");
        }
    }

    #[must_use]
    pub fn codex_limit(&self) -> Option<&crate::acp::codex_limit::CodexLimitHandle> {
        self.codex_limit.get()
    }

    pub fn set_antigravity_limit(
        &self,
        handle: crate::acp::antigravity_limit::AntigravityLimitHandle,
    ) {
        if self.antigravity_limit.set(handle).is_err() {
            log::warn!("[antigravity-limit] supervisor already installed; kept the first");
        }
    }

    #[must_use]
    pub fn antigravity_limit(
        &self,
    ) -> Option<&crate::acp::antigravity_limit::AntigravityLimitHandle> {
        self.antigravity_limit.get()
    }

    /// Keep or drop the launch recipe of a chat whose agent may be reaped
    /// while it waits, for example for a Codex limit to reset.
    pub fn keep_launch_recipe(&self, session_id: &str, keep: bool) {
        let mut held = self.kept_recipes.lock();
        if keep {
            held.insert(session_id.to_string());
        } else {
            held.remove(session_id);
        }
    }

    /// Hold the chat's recipe only while that recipe is still stored. The
    /// check and the hold use the same locks as [`Self::forget_recipes_without_agent`].
    /// The bool is whether this call added the hold. A refusal must release
    /// only a hold it added, so another supervisor's resume stays protected.
    pub fn keep_present_launch_recipe(
        &self,
        session_id: &SessionId,
    ) -> Option<(LaunchRecipe, bool)> {
        let _agents = self.agents.lock();
        let mut held = self.kept_recipes.lock();
        let recipe = self.recipes.lock().get(session_id).cloned()?;
        let added = held.insert(session_id.0.clone());
        Some((recipe, added))
    }

    /// Serve the `start_chat` and `send_to_chat` host tools with `chats`.
    pub fn set_worker_chats(&self, chats: Arc<crate::acp::worker_chats::WorkerChats>) {
        self.host_plan_server.set_worker_chats(chats);
    }

    /// The sinks every host-spawned agent reaches (the orchestrator's
    /// reroute filter forwards re-addressed child traffic to them).
    pub(crate) fn sinks(&self) -> &[Arc<dyn EventSink>] {
        &self.sinks
    }

    /// [`spawn`](Self::spawn) whose agent fans its events out to `sinks`
    /// only, never to this manager's own sinks (the relay): a headless caller
    /// owns the agent's whole event stream and nothing reaches a renderer.
    pub(crate) async fn spawn_private(
        &self,
        mut config: AgentConfig,
        project_id: Option<&str>,
        chat: &crate::acp::claude_agent::LaunchChat,
        sinks: Vec<Arc<dyn EventSink>>,
        sessions: SubagentSessions,
    ) -> Result<SpawnOutcome, String> {
        let (host_auth_ready, claude, codex, _) = self
            .prepare_spawn_config(&mut config, project_id, chat)
            .await?;
        let outcome = self
            .spawn_with_sinks(config, host_auth_ready, sinks, None, sessions)
            .await?;
        // It spends the same Account's limits as a chat's own agent.
        self.codex_agent.note_live_agent(&outcome.agent_id, &codex);
        claude_status::bind_private(&outcome.agent_id, &claude);
        self.admit_codex_agent(&outcome.agent_id).await?;
        Ok(outcome)
    }

    /// Launch-arg normalization, the persisted Factory key, and the managed
    /// Claude or Codex account of `chat` in `project_id`. Returns host-auth
    /// readiness and the account each spawn runs on.
    async fn prepare_spawn_config(
        &self,
        config: &mut AgentConfig,
        project_id: Option<&str>,
        chat: &crate::acp::claude_agent::LaunchChat,
    ) -> Result<
        (
            bool,
            crate::acp::claude_agent::ClaudeLaunchAuth,
            crate::acp::codex_agent::CodexLaunchAuth,
            crate::acp::antigravity_agent::AntigravityLaunchAuth,
        ),
        String,
    > {
        crate::acp::opencode_launch::refresh_for_spawn(config).await;
        crate::acp::factory_key::normalize_launch_args(config);
        crate::acp::factory_key::inject(config)?;
        let claude = self
            .claude_agent
            .prepare_managed_launch(config, project_id, chat)
            .await?;
        let codex = self
            .codex_agent
            .prepare_managed_launch(config, project_id, chat)
            .await?;
        let antigravity = self
            .antigravity_agent
            .prepare_managed_launch(config, project_id, chat)
            .await?;
        Ok((
            claude.host_auth_ready() || codex.applied() || antigravity.applied(),
            claude,
            codex,
            antigravity,
        ))
    }

    /// The [`SpawnOutcome`] of the live agent spawned under `command_id`, or
    /// `None` when no live agent carries it (never spawned, or since gone).
    #[must_use]
    pub fn spawn_outcome_by_command_id(&self, command_id: &str) -> Option<SpawnOutcome> {
        self.agents.lock().iter().find_map(|(id, entry)| {
            (entry.stamp.command_id.as_deref() == Some(command_id)).then(|| SpawnOutcome {
                agent_id: id.clone(),
                capabilities: entry.capabilities.clone(),
                auth_methods: entry.stamp.auth_methods.clone(),
                host_auth_ready: entry.stamp.host_auth_ready,
                stable_namespace: entry.stable_namespace.clone(),
            })
        })
    }

    /// Candidate validation bypasses the persisted-key overlay.
    pub(crate) async fn spawn_factory_candidate(
        &self,
        mut config: AgentConfig,
    ) -> Result<SpawnOutcome, String> {
        crate::acp::factory_key::normalize_launch_args(&mut config);
        self.spawn_with_sinks(config, false, vec![], None, SubagentSessions::Advertise)
            .await
    }

    /// Same as [`spawn`](Self::spawn) but lets the caller supply the sink list
    /// the background driver threads into. The public [`spawn`](Self::spawn)
    /// forwards `self.sinks` unchanged.
    ///
    /// When an `npx`-launched agent fails on the first attempt because its
    /// `_npx/<hash>` cache entry is damaged (missing `package.json` or broken
    /// `node_modules`, or a `.bin` shim the shell reported missing),
    /// [`npx_selfheal::heal_npx_cache`] validates and deletes
    /// that single entry and retries the spawn once.
    async fn spawn_with_sinks(
        &self,
        config: AgentConfig,
        host_auth_ready: bool,
        sinks: Vec<Arc<dyn EventSink>>,
        command_id: Option<String>,
        sessions: SubagentSessions,
    ) -> Result<SpawnOutcome, String> {
        let first_attempt_started = std::time::Instant::now();
        let first_err = match self
            .spawn_attempt(
                config.clone(),
                host_auth_ready,
                sinks.clone(),
                command_id.clone(),
                sessions,
            )
            .await
        {
            Ok(outcome) => return Ok(outcome),
            Err(err) => err,
        };

        if !first_err.shutdown_refused && npx_selfheal::is_npx_command(&config.command) {
            let probe_config = config.clone();
            let probe_diagnostic = first_err.diagnostic.clone();
            let candidate_path = match tokio::task::spawn_blocking(move || {
                npx_selfheal::find_valid_candidate_path(&probe_config, &probe_diagnostic)
            })
            .await
            {
                Ok(path) => path,
                Err(error) => {
                    log::warn!("[acp] npx self-heal probe task failed: {error}");
                    None
                }
            };

            if let Some(canonical_target) = candidate_path {
                // Serialize the full heal + retry sequence for this cache entry
                // so a stale concurrent failure cannot delete an entry repaired
                // by another spawn.
                let _repair_gate = npx_selfheal::acquire_entry_gate(&canonical_target).await;
                let heal_config = config.clone();
                let heal_diagnostic = first_err.diagnostic;
                let held_key = canonical_target.clone();
                let disposition = match tokio::task::spawn_blocking(move || {
                    npx_selfheal::heal_npx_cache_for_attempt(
                        &heal_config,
                        &heal_diagnostic,
                        first_attempt_started,
                        Some(&held_key),
                    )
                })
                .await
                {
                    Ok(outcome) => outcome,
                    Err(error) => {
                        log::warn!("[acp] npx self-heal task failed: {error}");
                        None
                    }
                };

                if disposition.is_some() {
                    return match self
                        .spawn_attempt(config, host_auth_ready, sinks, command_id, sessions)
                        .await
                    {
                        Ok(outcome) => Ok(outcome),
                        Err(retry_err) => {
                            report_agent_failure(retry_err.failure);
                            Err(npx_selfheal::preserve_first_stderr_tail(
                                retry_err.message,
                                &retry_err.stderr_tail,
                                &first_err.stderr_tail,
                            ))
                        }
                    };
                }
            }
        }

        report_agent_failure(first_err.failure);
        Err(first_err.message)
    }

    async fn spawn_attempt(
        &self,
        config: AgentConfig,
        host_auth_ready: bool,
        sinks: Vec<Arc<dyn EventSink>>,
        command_id: Option<String>,
        sessions: SubagentSessions,
    ) -> Result<SpawnOutcome, SpawnAttemptError> {
        // Fail fast once process shutdown began: the agent would register
        // (or worse, miss registration ordering) after `kill_all_checked`
        // already drained the map, leaving a driver nobody stops or joins.
        // The authoritative check is repeated under the `agents` lock at the
        // insertion point below so the drain cannot race past a concurrent
        // insert.
        if self.process_shutdown.load(Ordering::Acquire) {
            log::warn!("[acp] spawn refused at admission: process is shutting down");
            return Err(SpawnAttemptError::shutdown_refused(
                "agent spawn refused: process is shutting down".to_string(),
            ));
        }

        let spawn_sinks = sinks.clone();
        let agent_id = AgentId::new();
        let (command_tx, command_rx) = mpsc::unbounded_channel::<AcpCommand>();
        let (init_tx, init_rx) = oneshot::channel::<Result<InitOutcome, InitFailure>>();

        // Shared flag serialized by the `agents` lock: set true when the driver
        // thread removes itself (reaps) so a late `spawn` insert can't recreate
        // a ghost entry for an agent that already exited.
        let reaped = Arc::new(AtomicBool::new(false));
        // Set by `kill`/`reap_agent`/`kill_all` before the driver is asked to
        // stop; lets the driver teardown announce the right reason (or stay
        // silent on process shutdown) instead of reporting a crash.
        let exit = Arc::new(ExitSignal::default());
        // Carries the connection-level failure reason (e.g. the subprocess could
        // not be spawned) back to this await path. When `connect_with` fails,
        // `init_tx` is dropped without ever being sent, so `init_rx` resolves to
        // `Err(_)` with no detail; the driver records the real error here so we
        // can surface it instead of a generic "did not initialize" message.
        let start_error = Arc::new(Mutex::new(None::<String>));
        // The last lines the agent wrote to stderr. A profile that redacts
        // agent output (Factory Droid) captures nothing.
        let stderr_ring = Arc::new(StderrRing::new(
            !AgentRuntimeProfile::resolve(&config).redact_output,
        ));

        let thread_agent_id = agent_id.clone();
        let thread_config = config.clone();
        let thread_agents = self.agents.clone();
        let thread_reaped = reaped.clone();
        let thread_exit = exit.clone();
        let thread_start_error = start_error.clone();
        let thread_stderr_ring = stderr_ring.clone();
        let thread_persistence = self.persistence.clone();
        let thread_host_plan_server = self.host_plan_server.clone();
        let thread_codex_agent = self.codex_agent.clone();
        claude_status::attach(&self.claude_agent, &config, host_auth_ready, &agent_id, &sinks);
        let thread_mcp_registry = self.mcp_registry.get().cloned().unwrap_or_else(|| Arc::new(|project| {
            crate::automation::service::installed().map(|service| service.engine().mcp().servers(project)).unwrap_or_default()
        }));
        let stable_namespace = stable_agent_namespace(&config);
        let join_handle = std::thread::Builder::new()
            .name(format!("acp-agent-{agent_id}"))
            .spawn(move || {
                run_agent(
                    thread_config,
                    sinks,
                    thread_codex_agent,
                    thread_host_plan_server,
                    thread_mcp_registry,
                    thread_agent_id,
                    command_rx,
                    init_tx,
                    thread_agents,
                    thread_reaped,
                    thread_exit,
                    thread_start_error,
                    thread_stderr_ring,
                    thread_persistence,
                    sessions,
                );
            })
            .map_err(|e| SpawnAttemptError::plain(format!("failed to spawn agent thread: {e}")))?;

        // Wait for the handshake to complete (or fail) on the driver thread.
        let (capabilities, auth_methods) = match init_rx.await {
            Ok(Ok(outcome)) => (outcome.capabilities, outcome.auth_methods),
            Ok(Err(InitFailure { message: e, class })) => {
                // Initialize failed; the driver thread is exiting. Join it off
                // the async runtime so we never block a Tauri worker.
                join_thread_bounded(join_handle).await;
                let failure = class.map(|class| AgentFailure {
                    agent: AgentKind::of_config_id(config.config_id.as_deref()),
                    class,
                    stage: AgentStage::Initialize,
                });
                let raw_tail = stderr_ring.tail();
                let diagnostic = if raw_tail.is_empty() {
                    e.clone()
                } else {
                    format!("{e}\n{raw_tail}")
                };
                if crate::acp::factory_key::is_factory_droid(&config) {
                    // The renderer gets the generic message (agents may echo
                    // env values); the host log keeps the specific detail.
                    log::warn!("[acp] Factory Droid initialize failed: {e}");
                    return Err(SpawnAttemptError {
                        message: "Factory Droid initialize failed".to_string(),
                        diagnostic,
                        stderr_tail: String::new(),
                        shutdown_refused: false,
                        failure,
                    });
                }
                let stderr_tail = stderr_ring.tail_within(DETAIL_TAIL_BYTES);
                log_agent_failure(
                    "spawn failed",
                    agent_kind(&config),
                    &config.command,
                    &format!("agent initialize failed: {e}"),
                    &stderr_ring,
                );
                return Err(SpawnAttemptError {
                    message: with_stderr_tail(
                        format!("agent initialize failed: {e}"),
                        &stderr_ring,
                    ),
                    diagnostic,
                    stderr_tail,
                    shutdown_refused: false,
                    failure,
                });
            }
            Err(_) => {
                // Driver thread dropped the sender without initializing (e.g.
                // the subprocess failed to spawn). Join and report failure,
                // preferring the concrete connection error the driver recorded
                // (e.g. "program not found") over the generic fallback.
                join_thread_bounded(join_handle).await;
                let reason = start_error.lock().take();
                // Only a concrete launch refusal (missing / non-executable
                // program) is a definite rejection; any other start failure
                // may be transient and stays untagged so it can be retried.
                let definite = reason.as_deref().is_some_and(is_launch_refusal);
                let raw_tail = stderr_ring.tail();
                let diagnostic = match (&reason, raw_tail.is_empty()) {
                    (Some(detail), false) => format!("{detail}\n{raw_tail}"),
                    (Some(detail), true) => detail.clone(),
                    (None, false) => raw_tail,
                    (None, true) => String::new(),
                };
                let message = match reason {
                    Some(detail) => format!("agent failed to start: {detail}"),
                    None => "agent failed to start (process did not initialize)".to_string(),
                };
                let failure = Some(AgentFailure {
                    agent: AgentKind::of_config_id(config.config_id.as_deref()),
                    class: if definite {
                        AgentFailureClass::Unavailable
                    } else {
                        AgentFailureClass::StartFailed
                    },
                    stage: AgentStage::Spawn,
                });
                if crate::acp::factory_key::is_factory_droid(&config) {
                    // Same redaction convention as the initialize path: generic
                    // toward the renderer, specific detail in the host log.
                    log::warn!("[acp] Factory Droid start failed: {message}");
                    let generic = "Factory Droid start failed";
                    return Err(SpawnAttemptError {
                        message: if definite {
                            agent_unavailable(generic)
                        } else {
                            generic.to_string()
                        },
                        diagnostic,
                        stderr_tail: String::new(),
                        shutdown_refused: false,
                        failure,
                    });
                }
                let stderr_tail = stderr_ring.tail_within(DETAIL_TAIL_BYTES);
                log_agent_failure(
                    "spawn failed",
                    agent_kind(&config),
                    &config.command,
                    &message,
                    &stderr_ring,
                );
                let message = with_stderr_tail(message, &stderr_ring);
                return Err(SpawnAttemptError {
                    message: if definite {
                        agent_unavailable(message)
                    } else {
                        message
                    },
                    diagnostic,
                    stderr_tail,
                    shutdown_refused: false,
                    failure,
                });
            }
        };

        // Register the agent, unless the driver thread already exited (e.g. the
        // agent crashed in the gap between init and registration) or process
        // shutdown began while init was in flight. The `process_shutdown` /
        // `reaped` checks and the insert are serialized by the same `agents`
        // lock `kill_all_checked` drains under, so a spawn that lands after
        // the drain is refused and shut down here instead of leaking.
        {
            let mut agents = self.agents.lock();
            if self.process_shutdown.load(Ordering::Acquire) {
                // `kill_all_checked` already drained the map and will never
                // see this agent. Mark the stop as process shutdown (silent
                // teardown), wind the driver down, and join it — same cleanup
                // as an init failure.
                exit.set(ExitIntent::Shutdown);
                let _ = command_tx.send(AcpCommand::Shutdown);
                drop(command_tx);
                drop(agents);
                log::warn!(
                    "[acp] spawn refused for agent {agent_id}: process is shutting down; driver shut down without registration"
                );
                join_thread_bounded(join_handle).await;
                return Err(SpawnAttemptError::shutdown_refused(
                    "agent spawn refused: process is shutting down".to_string(),
                ));
            }
            if reaped.load(Ordering::Acquire) {
                drop(agents);
                join_thread_bounded(join_handle).await;
                let reason = "agent exited before it could be registered";
                let diagnostic = stderr_ring.tail();
                let stderr_tail = stderr_ring.tail_within(DETAIL_TAIL_BYTES);
                log_agent_failure(
                    "spawn failed",
                    agent_kind(&config),
                    &config.command,
                    reason,
                    &stderr_ring,
                );
                return Err(SpawnAttemptError {
                    message: with_stderr_tail(reason.to_string(), &stderr_ring),
                    diagnostic,
                    stderr_tail,
                    shutdown_refused: false,
                    failure: None,
                });
            }
            self.host_plan_server.name_agent(&agent_id.0, &config.name);
            agents.insert(
                agent_id.clone(),
                AgentEntry {
                    command_tx,
                    capabilities: capabilities.clone(),
                    stable_namespace: stable_namespace.clone(),
                    name: config.name.clone(),
                    config_id: config.config_id.clone(),
                    join_handle: Some(join_handle),
                    exit,
                    stamp: SpawnStamp {
                        command_id,
                        auth_methods: auth_methods.clone(),
                        host_auth_ready,
                        cli_guard: crate::acp::antigravity_guard::CliGuard::of(&config),
                    },
                },
            );
        }

        let event = AgentSpawnedEvent {
            agent_id: agent_id.clone(),
            capabilities: capabilities.clone(),
            auth_methods: auth_methods.clone(),
            host_auth_ready,
        };
        // `agent_spawned` is agent-level (no session yet) → sid = None. The event
        // stays for observers; the spawn response is now the authoritative source
        // of capabilities + authMethods + stableNamespace.
        events::fan_out(&spawn_sinks, None, events::EVENT_AGENT_SPAWNED, &event);

        // Log success at the host boundary with the agent id and auth-method ids
        // (never credentials). One line per spawn so a missing method list or an
        // unexpected auth-required agent is observable in the runtime log.
        let auth_method_ids: Vec<&str> = auth_methods.iter().map(|m| m.id.as_str()).collect();
        log::info!(
            "[acp] agent {agent_id} spawned (host_auth_ready={host_auth_ready}, auth_methods={:?})",
            auth_method_ids
        );

        Ok(SpawnOutcome {
            agent_id,
            capabilities,
            auth_methods,
            host_auth_ready,
            stable_namespace,
        })
    }

    /// Return the ids of all currently registered agents.
    #[must_use]
    pub fn list_agents(&self) -> Vec<AgentId> {
        self.agents.lock().keys().cloned().collect()
    }

    /// Return identity-rich summaries of all currently registered agents
    /// (CAP-11): `{ id, name, configId?, namespace?, capabilities }`. The WS
    /// `list_agents` handler serves these (clients that only need ids map
    /// `.id`).
    #[must_use]
    pub fn list_agent_summaries(&self) -> Vec<AgentSummary> {
        self.agents
            .lock()
            .iter()
            .map(|(id, entry)| AgentSummary {
                id: id.clone(),
                name: entry.name.clone(),
                config_id: entry.config_id.clone(),
                namespace: entry.stable_namespace.clone(),
                capabilities: entry.capabilities.clone(),
                owns_session: Vec::new(),
                working_sessions: Vec::new(),
                background_commands: Default::default(),
                command_id: entry.stamp.command_id.clone(),
            })
            .collect()
    }

    /// Session ids owned by one live agent's driver, via the authoritative
    /// `AcpCommand::SessionIds` round-trip (issue #837: web reload must reuse
    /// the host agent that owns the session instead of spawning a duplicate).
    /// `Ok(vec![])` when the agent owns no session.
    pub async fn agent_session_ids(&self, agent_id: &AgentId) -> Result<Vec<String>, String> {
        let tx = self.command_tx(agent_id)?;
        send_command(&tx, |reply| AcpCommand::SessionIds { reply }).await
    }

    /// `(session id, canonical workspace root)` for every session registered
    /// on one live agent's driver, via the authoritative
    /// `AcpCommand::SessionRoots` round-trip.
    pub async fn agent_session_roots(
        &self,
        agent_id: &AgentId,
    ) -> Result<Vec<(String, PathBuf)>, String> {
        let tx = self.command_tx(agent_id)?;
        send_command(&tx, |reply| AcpCommand::SessionRoots { reply }).await
    }

    /// Identity-rich summaries enriched with each agent's owned-session set
    /// (issue #837). Answers "which live agent owns session X" in one call —
    /// the web client's `ensureLiveAgent` uses it to reuse the original agent
    /// process after a reload instead of spawning a duplicate. An agent whose
    /// driver stopped mid-query degrades to an empty set (logged) rather than
    /// failing the whole listing.
    pub async fn list_agent_summaries_with_ownership(&self) -> Vec<AgentSummary> {
        self.host_moves_settled().await;
        let mut summaries = self.list_agent_summaries();
        for summary in &mut summaries {
            match self.agent_session_ids(&summary.id).await {
                Ok(ids) => summary.owns_session = ids,
                Err(error) => {
                    // The agent's driver may legitimately vanish between the
                    // registry snapshot and the query (crash, kill). An empty
                    // set only means "no reuse candidate from this agent" —
                    // never a failed listing.
                    log::warn!(
                        "[acp] session-ownership query failed for agent {}: {error}",
                        summary.id.0
                    );
                    continue;
                }
            }
            // Best effort like ownership: a failed query shows no session busy.
            if let Ok(tx) = self.command_tx(&summary.id) {
                if let Ok(ids) =
                    send_command(&tx, |reply| AcpCommand::WorkingSessionIds { reply }).await
                {
                    summary.working_sessions = ids;
                }
                if let Ok(commands) =
                    send_command(&tx, |reply| AcpCommand::BackgroundCommands { reply }).await
                {
                    summary.background_commands = commands;
                }
            }
        }
        summaries
    }

    /// Clone the command sender for an agent, or return a typed error.
    fn command_tx(&self, agent_id: &AgentId) -> Result<mpsc::UnboundedSender<AcpCommand>, String> {
        self.agents
            .lock()
            .get(agent_id)
            .map(|entry| entry.command_tx.clone())
            .ok_or_else(|| format!("unknown agent: {agent_id}"))
    }

    /// Clone an agent's negotiated capabilities, or return a typed error.
    fn capabilities(&self, agent_id: &AgentId) -> Result<AgentCapabilities, String> {
        self.agents
            .lock()
            .get(agent_id)
            .map(|entry| entry.capabilities.clone())
            .ok_or_else(|| format!("unknown agent: {agent_id}"))
    }

    /// Whether the agent says it takes pictures in a prompt.
    pub(crate) fn takes_pictures(&self, agent_id: &AgentId) -> bool {
        self.capabilities(agent_id)
            .is_ok_and(|caps| caps.prompt_capabilities.image)
    }

    /// Whether the agent says it can open a chat again that it had before.
    pub(crate) fn can_reopen_chats(&self, agent_id: &AgentId) -> bool {
        self.capabilities(agent_id).is_ok_and(|caps| {
            gate_resume_session(&caps).is_ok() || gate_load_session(&caps).is_ok()
        })
    }

    /// Resolve the stable agent namespace (config id or safe fallback) for a
    /// live agent. Returns `Ok(Some(namespace))` when the agent has a stable
    /// namespace, `Ok(None)` when it has none, or `Err` when the agent is
    /// unknown. A discovered session registered for this agent records the
    /// namespace so a later resume finds the same agent identity.
    pub fn stable_agent_namespace(&self, agent_id: &AgentId) -> Result<Option<String>, String> {
        self.agents
            .lock()
            .get(agent_id)
            .map(|entry| entry.stable_namespace.clone())
            .ok_or_else(|| format!("unknown agent: {agent_id}"))
    }

    fn telemetry_agent(&self, agent_id: &AgentId) -> crate::telemetry::catalog::AgentKind {
        crate::telemetry::catalog::AgentKind::of_config_id(
            self.agents
                .lock()
                .get(agent_id)
                .and_then(|entry| entry.config_id.as_deref()),
        )
    }

    /// Create a new session on the given agent.
    pub async fn new_session(
        &self,
        agent_id: &AgentId,
        cwd: String,
        mcp_servers: Vec<McpServer>,
    ) -> Result<NewSessionOutcome, String> {
        self.new_session_with_context(
            agent_id,
            cwd,
            mcp_servers,
            SessionCreationContext::default(),
        )
        .await
    }

    pub async fn new_session_with_context(
        &self,
        agent_id: &AgentId,
        cwd: String,
        mcp_servers: Vec<McpServer>,
        context: SessionCreationContext,
    ) -> Result<NewSessionOutcome, String> {
        let (caps, stable_agent_namespace) = self
            .agents
            .lock()
            .get(agent_id)
            .map(|entry| (entry.capabilities.clone(), entry.stable_namespace.clone()))
            .ok_or_else(|| format!("unknown agent: {agent_id}"))?;
        let ask_rules = match &context.child_origin {
            Some(origin) => origin.ask_rules(),
            None => context.ask_rules,
        };
        let person_started =
            !context.ephemeral && context.child_origin.is_none() && context.started_by.is_none();

        // Host-injected `plan` MCP tool: prepend a self-spawned stdio
        // child to every non-ephemeral session's mcp_servers so the agent
        // discovers + calls it as a first-class tool (see `host_mcp::mod` +
        // spec `spec-acp-host-todo-plan-tool.md`). The real ACP session_id
        // isn't known until the response, so register with a provisional id
        // now + bind after `session/new` returns. If session creation fails,
        // evict the token so it doesn't leak (CodeRabbit #6).
        // Story 8: a promotable ephemeral session (warm pool) still gets the
        // plan tool — it becomes a durable chat on promotion, and plan-MCP
        // injection is `session/new`-time only. An orchestrated child session
        // gets it too: it may spawn subagents of its own while the engine's
        // depth setting allows, and its own tool calls route through the
        // same host.
        let recipe_mcp = mcp_servers.clone();
        let throwaway = session_ext::is_throwaway(&context);
        let recipe_cwd = cwd.clone();
        let recipe_directories = context.additional_directories.clone();
        let inject_host_tools =
            !context.ephemeral || context.promotable || context.child_origin.is_some();
        let (combined_mcp_servers, plan_token): (Vec<McpServer>, Option<String>) =
            if inject_host_tools {
                let (port, token, provisional_sid) =
                    self.host_plan_server.register_session(&agent_id.0);
                // No client subscribes to a child's private session: its
                // `ask_user` and `mcp_install` cards show on its chat.
                if let Some(origin) = &context.child_origin {
                    self.host_plan_server
                        .route_cards_to_chat(&token, &origin.root_session_id);
                }
                // A sub-agent works in the home of its member, and has neither
                // skills nor jobs of its own.
                let is_members = context.child_origin.is_none() && is_members_chat(&cwd);
                let internal = build_internal_plan_stdio(
                    &agent_id.0,
                    port,
                    &token,
                    &provisional_sid,
                    is_members,
                );
                // Prepend so the internal server is first in the agent's tool list.
                let mut combined = internal;
                combined.extend(only_the_hosts(mcp_servers));
                (combined, Some(token))
            } else {
                (mcp_servers, None)
            };

        let outcome = async {
            // Inject OAuth Bearer tokens into HTTP/SSE MCP server configs so
            // authenticated servers (e.g., Mobbin) work in agent sessions.
            // #2950: cold-start boundary timing for MCP preparation.
            let mcp_started = std::time::Instant::now();
            // Count before OAuth injection: the injected list carries bearer
            // tokens, so even its length must not reach the log.
            let server_count = combined_mcp_servers.len();
            let combined_mcp_servers = inject_oauth_tokens(combined_mcp_servers).await;
            log::info!(
                "[acp] {agent_id} session/new mcp prepared in {}ms servers={server_count}",
                mcp_started.elapsed().as_millis(),
            );

            gate_mcp_servers(&caps, &combined_mcp_servers)?;
            let tx = self.command_tx(agent_id)?;
            let additional_directories =
                filter_additional_directories(&caps, &cwd, &context.additional_directories);
            send_command(&tx, |reply| AcpCommand::NewSession {
                cwd,
                mcp_servers: combined_mcp_servers,
                stable_agent_namespace,
                runtime_agent_id: agent_id.0.clone(),
                project_id: context.project_id,
                ephemeral: context.ephemeral,
                child_origin: context.child_origin,
                worktree_path: context.worktree_path,
                worktree_branch: context.worktree_branch,
                additional_directories,
                command_id: context.command_id,
                tool_allowlist: context.tool_allowlist,
                quick_chat_id: context.quick_chat_id,
                home_chat: context.home_chat,
                started_by: context.started_by,
                quota_probe: context.quota_probe,
                throwaway,
                ask_rules,
                initial: context.initial_options.for_agent(&caps),
                reply,
            })
            .await
        }
        .await;

        match outcome {
            Ok(outcome) => {
                // Bind the real session_id to the plan token so the parent can
                // emit plan_update for the right session when the agent calls
                // plan.
                if let Some(token) = plan_token {
                    self.host_plan_server
                        .bind_session(&token, &outcome.session_id.0);
                }
                self.antigravity_agent.record_session_tier(
                    self.agent_launch(agent_id).map(|launch| launch.antigravity),
                    outcome.antigravity_tier.clone(),
                );
                self.remember_chat_mcp(&outcome.session_id.0, &recipe_mcp)
                    .await;
                self.record_launch_recipe(
                    agent_id,
                    &outcome.session_id.0,
                    recipe_cwd,
                    Some(recipe_mcp),
                    recipe_directories,
                );
                if person_started {
                    crate::telemetry::chat_started(self.telemetry_agent(agent_id));
                }
                Ok(outcome)
            }
            Err(e) => {
                // Evict the registered token on failure so it doesn't leak +
                // the provisional id can't be reused by a later session.
                if let Some(token) = plan_token {
                    self.host_plan_server.unregister_by_token(&token);
                }
                Err(e)
            }
        }
    }

    /// Load an existing session. Gated on the agent's `loadSession` capability.
    ///
    /// `mcp_servers`: `Some` connects those servers, `None` the chat's saved
    /// list. The host's own server is connected either way.
    pub async fn load_session(
        &self,
        agent_id: &AgentId,
        session_id: SessionId,
        cwd: String,
        additional_directories: Vec<String>,
        mcp_servers: Option<Vec<McpServer>>,
    ) -> Result<SessionReopenOutcome, String> {
        self.load_session_with(
            agent_id,
            session_id,
            cwd,
            additional_directories,
            mcp_servers,
            false,
            None,
        )
        .await
    }

    /// [`Self::load_session`] of a chat `moving` holds.
    pub async fn load_session_in_move(
        &self,
        moving: &HostMove,
        agent_id: &AgentId,
        session_id: SessionId,
        cwd: String,
        additional_directories: Vec<String>,
        mcp_servers: Option<Vec<McpServer>>,
    ) -> Result<SessionReopenOutcome, String> {
        self.load_session_with(
            agent_id,
            session_id,
            cwd,
            additional_directories,
            mcp_servers,
            false,
            Some(moving),
        )
        .await
    }

    #[allow(clippy::too_many_arguments)]
    async fn load_session_with(
        &self,
        agent_id: &AgentId,
        session_id: SessionId,
        cwd: String,
        additional_directories: Vec<String>,
        mcp_servers: Option<Vec<McpServer>>,
        import_history: bool,
        moving: Option<&HostMove>,
    ) -> Result<SessionReopenOutcome, String> {
        let _held = self.hold_unless_moving(moving, &session_id).await;
        // Until the other agents gave up their copies.
        let mark = self.begin_taking(agent_id, &session_id).await?;
        self.reject_session_owned_by_other_mid_turn(agent_id, &session_id)
            .await?;
        let caps = self.capabilities(agent_id)?;
        gate_load_session(&caps)?;
        let session_key = session_id.0.clone();
        let additional_directories = self
            .member_directories(agent_id, &session_key, None)
            .await
            .unwrap_or(additional_directories);
        let directories = filter_additional_directories(&caps, &cwd, &additional_directories);
        // No client list: the chat's saved list (`chat_mcp`), so a reopen the
        // host starts keeps the servers the user picked. A host move (account
        // switch, reopen on send) passes the saved list itself, else the
        // recipe's list or a fallback, and only a client's list replaces the
        // saved one.
        // The chat of a crew member has the apps of the member, whatever list a
        // client still knows.
        let apps = self.member_apps(&session_key);
        let client_list = mcp_servers.is_some() && moving.is_none() && apps.is_none();
        let mcp_servers = match (&apps, mcp_servers) {
            (Some(apps), _) => {
                Some(self.servers_of_apps(&session_key, apps, Some(agent_id)).await)
            }
            (None, Some(list)) => Some(list),
            (None, None) => self.mcp_servers_for_chat(&session_key, Some(agent_id)).await,
        };
        let recipe = (cwd.clone(), mcp_servers.clone(), additional_directories);
        let ask_rules = crate::crew::asking::ask_rules_of(&session_key);
        // Resolve the command channel BEFORE a new plan token exists, so an
        // unknown agent returns without leaving a registered token behind.
        let tx = self.command_tx(agent_id)?;
        // An import only reads the session's history, then closes it.
        let (mcp_servers, plan_token) = if import_history {
            (None, None)
        } else {
            self.prepare_reopen_mcp(agent_id, &session_id.0, &cwd, &caps, mcp_servers)
                .await?
        };
        let saved = self
            .saved_for_reopen(agent_id, &session_id, &mark, &caps, Reopener::of(moving, import_history))
            .await;
        let opening = self.begin_opening(agent_id, &session_id, apps);
        let mut outcome = send_command(&tx, |reply| AcpCommand::LoadSession {
            session_id: session_id.clone(),
            cwd,
            additional_directories: directories,
            mcp_servers,
            import_history,
            child_origin: None,
            ask_rules,
            mark: Some(Arc::clone(&mark)),
            reply,
        })
        .await;
        self.settle_reopen_plan_token(&session_key, plan_token.as_deref(), reached_agent(&outcome));
        self.end_opening(agent_id, &session_id, opening, &outcome);
        // An agent may build a session that it loads anew from its history. Where the host answered,
        // the agent loaded nothing.
        if !matches!(&outcome, Ok(outcome) if outcome.answered_by_host) {
            crate::crew::told::forget(&session_key);
        }
        if let Ok(reopen) = &mut outcome {
            self.restore_saved(agent_id, &session_id, saved, reopen).await;
            let (orig_cwd, mcp_servers, directories) = recipe;
            if let (true, Some(list)) = (client_list, mcp_servers.as_deref()) {
                self.remember_chat_mcp(&session_key, list).await;
            }
            let effective_cwd = reopen.recovered_cwd.clone().unwrap_or(orig_cwd);
            let left = self.keep_left_recipes(agent_id, &session_id).await;
            self.record_launch_recipe(
                agent_id,
                &session_key,
                effective_cwd,
                mcp_servers,
                directories,
            );
            self.close_left_copies(agent_id, &session_id, left).await;
        }
        self.note_reopen_outcome(agent_id, &session_key, &outcome);
        outcome
    }

    /// Reload an orchestrated subagent's private session on a newly spawned
    /// child agent (`session/load`), injecting the host `troupe` MCP server
    /// routed to the child's chat plus the servers the child inherits (see
    /// `mcp_servers_for_child`), and seeding its child route once the load
    /// succeeds.
    pub(crate) async fn load_child_session(
        &self,
        agent_id: &AgentId,
        session_id: SessionId,
        cwd: String,
        origin: ChildOrigin,
    ) -> Result<SessionReopenOutcome, String> {
        self.reject_session_owned_by_other_mid_turn(agent_id, &session_id)
            .await?;
        let caps = self.capabilities(agent_id)?;
        gate_load_session(&caps)?;
        let tx = self.command_tx(agent_id)?;
        let inherited = self
            .mcp_servers_for_child(&origin.parent_session_id, &origin.root_session_id, agent_id)
            .await;
        let (port, token, provisional_sid) = self.host_plan_server.register_session(&agent_id.0);
        self.host_plan_server
            .route_cards_to_chat(&token, &origin.root_session_id);
        self.host_plan_server
            .bind_reopen_session(&token, &session_id.0);
        let mut combined =
            build_internal_plan_stdio(&agent_id.0, port, &token, &provisional_sid, false);
        combined.extend(only_the_hosts(inherited));
        let combined = inject_oauth_tokens(combined).await;
        if let Err(error) = gate_mcp_servers(&caps, &combined) {
            self.settle_reopen_plan_token(&session_id.0, Some(&token), false);
            return Err(error);
        }
        let session_key = session_id.0.clone();
        let ask_rules = origin.ask_rules();
        let outcome = send_command(&tx, |reply| AcpCommand::LoadSession {
            session_id,
            cwd,
            additional_directories: Vec::new(),
            mcp_servers: Some(combined),
            import_history: false,
            child_origin: Some(origin),
            ask_rules,
            mark: None,
            reply,
        })
        .await;
        self.settle_reopen_plan_token(&session_key, Some(&token), reached_agent(&outcome));
        outcome
    }

    /// The running agent's saved config id, such as `acp-registry:codex-acp`.
    pub(crate) fn agent_config_id(&self, agent_id: &AgentId) -> Option<String> {
        self.agents
            .lock()
            .get(agent_id)
            .and_then(|entry| entry.config_id.clone())
    }

    /// Display name of a live agent, if registered.
    pub(crate) fn agent_name(&self, agent_id: &AgentId) -> Option<String> {
        self.agents
            .lock()
            .get(agent_id)
            .map(|entry| entry.name.clone())
    }

    /// Resume a session. Gated on the agent's `sessionCapabilities.resume`.
    ///
    /// Issue #837 split-brain guard: when ANOTHER live agent owns this session
    /// and its driver reports an in-flight prompt turn, reject with the
    /// [`ACP_SESSION_OWNED_BY_OTHER`] prefix instead of letting a second agent
    /// accept prompts on the same session (the reload-duplicate scenario: the
    /// original agent is still streaming, a fresh `spawn_agent` + `resume`
    /// would race it). Same-session-ownership (the agent itself owns it) and
    /// idle owners pass through, and an idle owner's copy is closed once this
    /// agent has the chat (`handover`, #3501) — the driver-side `ReopenReservation` admission
    /// still rejects overlapping turns on the SAME agent.
    pub async fn resume_session(
        &self,
        agent_id: &AgentId,
        session_id: SessionId,
        cwd: String,
        additional_directories: Vec<String>,
        mcp_servers: Option<Vec<McpServer>>,
    ) -> Result<SessionReopenOutcome, String> {
        self.resume_session_with(
            agent_id,
            session_id,
            cwd,
            additional_directories,
            mcp_servers,
            None,
        )
        .await
    }

    /// [`Self::resume_session`] of a chat `moving` holds.
    pub async fn resume_session_in_move(
        &self,
        moving: &HostMove,
        agent_id: &AgentId,
        session_id: SessionId,
        cwd: String,
        additional_directories: Vec<String>,
        mcp_servers: Option<Vec<McpServer>>,
    ) -> Result<SessionReopenOutcome, String> {
        self.resume_session_with(
            agent_id,
            session_id,
            cwd,
            additional_directories,
            mcp_servers,
            Some(moving),
        )
        .await
    }

    async fn resume_session_with(
        &self,
        agent_id: &AgentId,
        session_id: SessionId,
        cwd: String,
        additional_directories: Vec<String>,
        mcp_servers: Option<Vec<McpServer>>,
        moving: Option<&HostMove>,
    ) -> Result<SessionReopenOutcome, String> {
        let _held = self.hold_unless_moving(moving, &session_id).await;
        // Until the other agents gave up their copies.
        let mark = self.begin_taking(agent_id, &session_id).await?;
        self.reject_session_owned_by_other_mid_turn(agent_id, &session_id)
            .await?;
        let caps = self.capabilities(agent_id)?;
        gate_resume_session(&caps)?;
        let session_key = session_id.0.clone();
        let additional_directories = self
            .member_directories(agent_id, &session_key, None)
            .await
            .unwrap_or(additional_directories);
        let directories = filter_additional_directories(&caps, &cwd, &additional_directories);
        // No client list: the chat's saved list (`chat_mcp`), so a reopen the
        // host starts keeps the servers the user picked. A host move (account
        // switch, reopen on send) passes the saved list itself, else the
        // recipe's list or a fallback, and only a client's list replaces the
        // saved one.
        // The chat of a crew member has the apps of the member, whatever list a
        // client still knows.
        let apps = self.member_apps(&session_key);
        let client_list = mcp_servers.is_some() && moving.is_none() && apps.is_none();
        let mcp_servers = match (&apps, mcp_servers) {
            (Some(apps), _) => {
                Some(self.servers_of_apps(&session_key, apps, Some(agent_id)).await)
            }
            (None, Some(list)) => Some(list),
            (None, None) => self.mcp_servers_for_chat(&session_key, Some(agent_id)).await,
        };
        let recipe = (cwd.clone(), mcp_servers.clone(), additional_directories);
        let ask_rules = crate::crew::asking::ask_rules_of(&session_key);
        // Resolve the command channel BEFORE a new plan token exists, so an
        // unknown agent returns without leaving a registered token behind.
        let tx = self.command_tx(agent_id)?;
        let (mcp_servers, plan_token) = self
            .prepare_reopen_mcp(agent_id, &session_id.0, &cwd, &caps, mcp_servers)
            .await?;
        let saved = self
            .saved_for_reopen(agent_id, &session_id, &mark, &caps, Reopener::of(moving, false))
            .await;
        let opening = self.begin_opening(agent_id, &session_id, apps);
        let mut outcome = send_command(&tx, |reply| AcpCommand::ResumeSession {
            session_id: session_id.clone(),
            cwd,
            additional_directories: directories,
            mcp_servers,
            ask_rules,
            mark: Arc::clone(&mark),
            reply,
        })
        .await;
        self.settle_reopen_plan_token(&session_key, plan_token.as_deref(), reached_agent(&outcome));
        self.end_opening(agent_id, &session_id, opening, &outcome);
        if let Ok(reopen) = &mut outcome {
            self.restore_saved(agent_id, &session_id, saved, reopen).await;
            let (orig_cwd, mcp_servers, directories) = recipe;
            if let (true, Some(list)) = (client_list, mcp_servers.as_deref()) {
                self.remember_chat_mcp(&session_key, list).await;
            }
            let effective_cwd = reopen.recovered_cwd.clone().unwrap_or(orig_cwd);
            let left = self.keep_left_recipes(agent_id, &session_id).await;
            self.record_launch_recipe(
                agent_id,
                &session_key,
                effective_cwd,
                mcp_servers,
                directories,
            );
            self.close_left_copies(agent_id, &session_id, left).await;
        }
        self.note_reopen_outcome(agent_id, &session_key, &outcome);
        outcome
    }

    /// Build the MCP list for a reopen.
    ///
    /// Prepends the host plan server, injects OAuth headers, and gates
    /// transports. `None` (neither the client nor the chat's record names a
    /// list, as in every chat from before lists were saved) still gets the host
    /// plan server: without it the agent loses the canvas tools and every other
    /// `troupe` tool in the middle of the chat (#1420, #2881).
    ///
    /// When this agent already holds a settled plan token for the session, the
    /// reopen passes the same token again and returns no token to settle, so
    /// the session's plan cache, title flags, asks and browser tabs stay.
    /// Otherwise a new pending token is bound to the session right away. The
    /// session's earlier token is NOT removed here; the caller settles both
    /// through `settle_reopen_plan_token` once the reopen's outcome is known.
    /// A reopen the driver answers without the agent (it already holds the
    /// session live) settles as not reopened, so the agent keeps its token.
    async fn prepare_reopen_mcp(
        &self,
        agent_id: &AgentId,
        session_id: &str,
        cwd: &str,
        caps: &AgentCapabilities,
        mcp_servers: Option<Vec<McpServer>>,
    ) -> Result<(Option<Vec<McpServer>>, Option<String>), String> {
        // A token from an earlier create or reload on another agent stays
        // valid here: that agent's child can still hold it, and the reopen can
        // fail. `settle_reopen_plan_token` drops it once the reopen succeeds.
        let (port, token, provisional_sid, new_token) = match self
            .host_plan_server
            .bound_credentials(&agent_id.0, session_id)
        {
            Some((port, token, provisional_sid)) => (port, token, provisional_sid, None),
            None => {
                let (port, token, provisional_sid) =
                    self.host_plan_server.register_session(&agent_id.0);
                self.host_plan_server
                    .bind_reopen_session(&token, session_id);
                (port, token.clone(), provisional_sid, Some(token))
            }
        };
        let is_members = is_members_chat(cwd);
        let mut combined =
            build_internal_plan_stdio(&agent_id.0, port, &token, &provisional_sid, is_members);
        combined.extend(only_the_hosts(mcp_servers.unwrap_or_default()));
        // Count before OAuth injection. `inject_oauth_tokens` returns servers
        // that can carry bearer tokens. Logging that value, including its
        // length, is clear-text logging of the tokens.
        let server_count = combined.len();
        let combined = inject_oauth_tokens(combined).await;
        if let Err(error) = gate_mcp_servers(caps, &combined) {
            // The failure path of the settle: evict only a new token, so the
            // session's earlier token, plan cache and title flags stay.
            self.settle_reopen_plan_token(session_id, new_token.as_deref(), false);
            return Err(error);
        }
        log::info!(
            "[acp] session {} reopen attaches {} mcp servers (plan token {})",
            crate::logging::redact_session_id(session_id),
            server_count,
            if new_token.is_some() { "new" } else { "kept" }
        );
        Ok((Some(combined), new_token))
    }

    /// Finish the plan-token bookkeeping of a reopen started by
    /// `prepare_reopen_mcp`. On success the session's earlier token(s) are
    /// dropped and the new one kept; on failure the new token is evicted and
    /// the earlier one stays valid for a still-live agent child. A reopen that
    /// kept the agent's token has nothing to settle.
    fn settle_reopen_plan_token(&self, session_id: &str, plan_token: Option<&str>, reopened: bool) {
        if let Some(token) = plan_token {
            self.host_plan_server
                .settle_reopen_token(session_id, token, reopened);
        }
    }

    /// Delete an agent session. Gated on `sessionCapabilities.delete`.
    pub async fn delete_agent_session(
        &self,
        agent_id: &AgentId,
        session_id: SessionId,
    ) -> Result<(), String> {
        let caps = self.capabilities(agent_id)?;
        gate_delete_session(&caps)?;
        let tx = self.command_tx(agent_id)?;
        send_command(&tx, |reply| AcpCommand::DeleteSession { session_id, reply }).await
    }

    /// End the agent's authenticated state. Gated on `auth.logout`.
    pub async fn logout(&self, agent_id: &AgentId) -> Result<(), String> {
        if let Some(sign_in) = self.antigravity_agent.sign_in(agent_id) {
            return self.logout_sign_in(agent_id, &sign_in).await;
        }
        let result = self.logout_agent(agent_id).await;
        self.antigravity_login_touched(agent_id);
        result
    }

    async fn logout_agent(&self, agent_id: &AgentId) -> Result<(), String> {
        let caps = self.capabilities(agent_id)?;
        gate_logout(&caps)?;
        let tx = self.command_tx(agent_id)?;
        let managed = self.is_managed_codex(agent_id);
        let result = send_command(&tx, |reply| AcpCommand::Logout { reply }).await;
        self.codex_login_settled(agent_id, managed, result)
    }

    /// Close a session. Gated on the agent's `sessionCapabilities.close`.
    pub async fn close_session(
        &self,
        agent_id: &AgentId,
        session_id: SessionId,
    ) -> Result<(), String> {
        // The client treats the chat as closed whatever the agent answers.
        self.forget_launch_recipe(&session_id.0, Some(agent_id));
        self.close_session_keeping_recipe(agent_id, session_id)
            .await
    }

    /// [`close_session`](Self::close_session) for a host move of the chat to
    /// another agent: the move reopens the chat from its launch recipe, so
    /// the recipe stays.
    pub(crate) async fn close_session_keeping_recipe(
        &self,
        agent_id: &AgentId,
        session_id: SessionId,
    ) -> Result<(), String> {
        let caps = self.capabilities(agent_id)?;
        gate_close_session(&caps)?;
        let tx = self.command_tx(agent_id)?;
        let closed_session = session_id.0.clone();
        let closed = send_command(&tx, |reply| AcpCommand::CloseSession { session_id, only_idle: None, reply }).await;
        // A closed chat stops its orchestrated subagents, whatever the agent
        // answered: their own agents are private and would otherwise keep
        // running unnoticed. A chat that moved to another agent is not
        // closed: only what this agent started or raised goes (#3485).
        let moved = self.persistence.as_ref().is_some_and(|persistence| {
            persistence.held_by_another(&closed_session, &agent_id.0)
        });
        if moved {
            log::info!(
                "[acp] agent {agent_id} closed its copy of session {}, which another agent holds",
                crate::logging::redact_session_id(&closed_session)
            );
        }
        if let Some(engine) = crate::acp::orchestrator::installed() {
            if moved {
                engine.agent_left_chat(&closed_session, agent_id).await;
            } else {
                engine.chat_closed(&closed_session).await;
            }
        }
        // An agent that does not answer the close loses the session all the same.
        let chat = SessionId(closed_session.clone());
        if closed.is_ok() || self.owns_session(agent_id, chat.clone()).await == Ok(false) {
            self.reopen_gates.closed_on(agent_id, &chat);
        }
        closed?;
        self.release_session_tickets(&closed_session, moved.then_some(agent_id));
        Ok(())
    }

    pub async fn dispose_ephemeral_session(
        &self,
        agent_id: &AgentId,
        session_id: SessionId,
    ) -> Result<(), String> {
        let tx = self.command_tx(agent_id)?;
        send_command(&tx, |reply| AcpCommand::DisposeEphemeralSession {
            session_id,
            reply,
        })
        .await
    }

    pub async fn is_ephemeral_session(
        &self,
        agent_id: &AgentId,
        session_id: SessionId,
    ) -> Result<bool, String> {
        let tx = self.command_tx(agent_id)?;
        send_command(&tx, |reply| AcpCommand::IsEphemeralSession {
            session_id,
            reply,
        })
        .await
    }

    /// Promote a backend-ephemeral session to durable (story 8 — warm pool):
    /// the driver registers the persistence metadata captured at
    /// `session/new` and clears the ephemeral mark, so the first real prompt
    /// persists. Idempotent for already-durable sessions; errors for sessions
    /// the driver never created.
    pub async fn promote_session(
        &self,
        agent_id: &AgentId,
        session_id: SessionId,
    ) -> Result<(), String> {
        let tx = self.command_tx(agent_id)?;
        let session_key = session_id.0.clone();
        let promoted = send_command(&tx, |reply| AcpCommand::PromoteSession {
            session_id,
            reply,
        })
        .await?;
        if !promoted {
            // Already durable: its saved list may be newer than the recipe.
            return Ok(());
        }
        crate::telemetry::chat_started(self.telemetry_agent(agent_id));
        // A warm chat had no record when it opened; save its list now.
        let opened_with = self
            .recipes
            .lock()
            .get(&SessionId(session_key.clone()))
            .and_then(|recipe| recipe.mcp_servers.clone());
        if let Some(list) = opened_with {
            self.remember_chat_mcp(&session_key, &list).await;
        }
        Ok(())
    }

    /// List sessions on the given agent. Gated on the agent's
    /// `sessionCapabilities.list`. Pass `cwd` to filter by working directory;
    /// pass `cursor` for pagination (opaque token from a prior response).
    /// Sessions Troupe opened for itself are left out.
    pub async fn list_sessions(
        &self,
        agent_id: &AgentId,
        cwd: Option<String>,
        cursor: Option<String>,
    ) -> Result<ListSessionsResponse, String> {
        let caps = self.capabilities(agent_id)?;
        gate_list_sessions(&caps)?;
        let tx = self.command_tx(agent_id)?;
        let mut listed: ListSessionsResponse =
            send_command(&tx, |reply| AcpCommand::ListSessions { cwd, cursor, reply }).await?;
        opencode_sessions::drop_children(&mut listed);
        if let Some(persistence) = &self.persistence {
            listed
                .sessions
                .retain(|info| !persistence.is_temporary_session(&info.session_id.0));
        }
        for info in &mut listed.sessions {
            info.title = info.title.as_deref().and_then(title_without_note);
        }
        Ok(listed)
    }

    /// Register a prompt turn with the driver without awaiting the long agent
    /// completion. Success means the driver's single-flight marker and prompt
    /// task are installed, so a subsequently queued cancellation cannot no-op
    /// before the turn starts. Streaming updates arrive as `acp:*` events; the
    /// turn ends with exactly one `acp:prompt_complete` (an ACP stop reason,
    /// or the host terminators `error`/`timeout`/`crashed`).
    ///
    /// `turn_id` (Story 1.8 T3.2): optional client turn-id, echoed back on the
    /// `prompt_complete` event for the renderer's `seenTurnIds` idempotent dedup
    /// (FR11 — "no duplicate completion on reconnect replay"). `None` for
    /// older clients (dedup is a no-op).
    ///
    /// `on_accept` runs on the driver thread right after the driver admits the
    /// prompt and before the turn task is spawned; it is dropped unrun when the
    /// driver rejects the prompt (e.g. `ACP_TURN_IN_PROGRESS`).
    ///
    /// Title generation is NOT triggered here: the host-injected
    /// `set_session_title` MCP tool (host_mcp) sets the title in-process during
    /// the agent's own turn. If the agent never calls the tool, the title falls
    /// back to `DerivedFirstMessage` (AD-6).
    pub(crate) async fn start_prompt(
        self: &Arc<Self>,
        agent_id: &AgentId,
        session_id: SessionId,
        content: Vec<ContentBlock>,
        turn_id: Option<String>,
        on_accept: Option<PromptAcceptHook>,
    ) -> Result<StartedPrompt, String> {
        if content.is_empty() {
            return Err("prompt content must not be empty".to_string());
        }
        self.options_restored(agent_id, &session_id).await?;
        let tx = self.command_tx(agent_id)?;
        // A turn of a durable chat (one with an accept hook) ends its
        // scheduled resume. The driver runs the hook before the agent sees
        // the prompt, so the signal precedes any limit the turn reaches.
        let on_accept = match on_accept {
            Some(hook) => {
                let claude = self.claude_limit.get().cloned();
                let codex = self.codex_limit.get().cloned();
                let antigravity = self.antigravity_limit.get().cloned();
                let session = session_id.clone();
                Some(Box::new(move || {
                    if let Some(limit) = &claude {
                        limit.turn_started(session.clone());
                    }
                    if let Some(limit) = &codex {
                        limit.turn_started(session.clone());
                    }
                    if let Some(limit) = &antigravity {
                        limit.turn_started(session);
                    }
                    hook();
                }) as PromptAcceptHook)
            }
            None => None,
        };
        let (accepted_tx, accepted_rx) = oneshot::channel();
        let (completion_tx, completion_rx) = oneshot::channel();
        tx.send(AcpCommand::SendPrompt {
            session_id: session_id.clone(),
            content,
            turn_id,
            on_accept,
            accepted: accepted_tx,
            reply: completion_tx,
        })
        .map_err(|_| "agent thread is no longer running".to_string())?;
        accepted_rx
            .await
            .map_err(|_| "agent thread dropped the prompt acceptance".to_string())??;
        Ok(StartedPrompt {
            completion: completion_rx,
        })
    }

    pub(crate) async fn wait_prompt(
        self: &Arc<Self>,
        started: StartedPrompt,
    ) -> Result<StopReason, String> {
        let StartedPrompt { completion } = started;
        let stop_reason = completion
            .await
            .map_err(|_| "agent thread dropped the prompt reply".to_string())??;
        Ok(stop_reason)
    }

    /// Release the relay tickets of `session_id` after the driver resolved its
    /// parked approvals and questions as cancelled (turn cancel or session
    /// close). Tickets have no timer, so this frees the session's queue slot.
    /// A turn cancel names `agent_id`: only that agent's approvals were
    /// cancelled, and an orchestrated subagent's under the chat stay.
    fn release_session_tickets(&self, session_id: &str, agent_id: Option<&AgentId>) {
        for sink in &self.sinks {
            if let Some(relay) = sink.as_ws_relay() {
                relay.release_session_tickets(session_id, agent_id);
            }
        }
    }

    /// Cancel the active turn for a session, resolving pending permissions with
    /// the `cancelled` outcome. A turn whose prompt the agent does not have yet
    /// is not sent. No-op (Ok) if there is no active turn.
    pub async fn cancel_prompt(
        &self,
        agent_id: &AgentId,
        session_id: SessionId,
    ) -> Result<(), String> {
        self.starting_turns.stop(&session_id.0, None);
        let tx = self.command_tx(agent_id)?;
        let cancelled_session = session_id.0.clone();
        let result = send_command(&tx, |reply| AcpCommand::CancelPrompt {
            session_id,
            turn_id: None,
            in_circles: None,
            reply,
        })
        .await;
        // The driver resolved every parked approval and question of the session
        // as cancelled before it replied, whatever the reply says.
        for relay in self.sinks.iter().filter_map(|sink| sink.as_ws_relay()) {
            relay.release_stopped_tickets(&cancelled_session, agent_id);
        }
        result.map(|_| ())
    }

    /// [`Self::cancel_prompt`] for turn `turn_id` only. The driver compares it
    /// with the active turn as it cancels, so a turn that began meanwhile goes
    /// on. The relay tickets of the turn go when it ends: once the driver has
    /// replied, the next turn may have raised some. Answers whether the turn
    /// was still active.
    pub(crate) async fn cancel_turn(
        &self,
        agent_id: &AgentId,
        session_id: SessionId,
        turn_id: String,
    ) -> Result<bool, String> {
        let was_starting = self.starting_turns.stop(&session_id.0, Some(&turn_id));
        let tx = self.command_tx(agent_id)?;
        let was_active = send_command(&tx, |reply| AcpCommand::CancelPrompt {
            session_id,
            turn_id: Some(turn_id),
            in_circles: None,
            reply,
        })
        .await?;
        Ok(was_active || was_starting)
    }

    /// Stop turn `turn_id` of a member that did the same step `times` times. The
    /// turn ends with that reason and not as cancelled, unless a person stopped it too.
    pub(crate) async fn stop_in_circles(
        &self,
        agent_id: &AgentId,
        session_id: SessionId,
        turn_id: String,
        times: u32,
    ) -> Result<bool, String> {
        let tx = self.command_tx(agent_id)?;
        send_command(&tx, |reply| AcpCommand::CancelPrompt {
            session_id,
            turn_id: Some(turn_id),
            in_circles: Some(times),
            reply,
        })
        .await
    }

    /// Stop subagent `subagent_id` of chat `root_session_id`. Converges: a
    /// subagent whose work already ended answers `AlreadyEnded` and nothing
    /// is sent. The agent confirms a stop on the subagent's record. An
    /// orchestrated run answers from the orchestrator engine first; only a
    /// run the engine does not know falls through to the agent.
    pub(crate) async fn stop_subagent(
        &self,
        agent_id: &AgentId,
        root_session_id: String,
        subagent_id: String,
    ) -> Result<crate::acp::subagents::StopSubagentOutcome, crate::acp::subagents::StopSubagentError>
    {
        use crate::acp::subagents::StopSubagentError;
        if let Some(engine) = crate::acp::orchestrator::installed() {
            if let Some(result) = engine.stop_from_ui(&root_session_id, &subagent_id).await {
                return result.map(stop_outcome_to_wire).map_err(stop_error_from_engine);
            }
        }
        let subagent = crate::logging::redact_session_id(&subagent_id);
        let chat = crate::logging::redact_session_id(&root_session_id);
        log::info!("[acp] stop of subagent {subagent} in chat {chat} requested");
        let result = match self.command_tx(agent_id) {
            Err(_) => Err(StopSubagentError::UnknownAgent),
            Ok(tx) => {
                let (reply, reply_rx) = oneshot::channel();
                let command = AcpCommand::StopSubagent {
                    root_session_id,
                    subagent_id,
                    reply,
                };
                match tx.send(command) {
                    Err(_) => Err(StopSubagentError::Failed(
                        "agent thread is no longer running".to_string(),
                    )),
                    Ok(()) => reply_rx.await.unwrap_or_else(|_| {
                        Err(StopSubagentError::Failed(
                            "agent thread dropped the reply".to_string(),
                        ))
                    }),
                }
            }
        };
        match &result {
            Ok(outcome) => {
                log::info!("[acp] stop of subagent {subagent} in chat {chat}: {outcome:?}")
            }
            Err(StopSubagentError::Failed(error)) => {
                log::warn!("[acp] stop of subagent {subagent} in chat {chat} failed: {error}")
            }
            Err(refusal) => {
                log::info!("[acp] stop of subagent {subagent} in chat {chat} refused: {refusal:?}")
            }
        }
        result
    }

    /// Tells `agent_id` to stop its own subagents that work in one of the turns
    /// `turns` of the chat `root_session_id`. Each confirms on its record.
    pub(crate) fn stop_subagents_in(
        &self,
        agent_id: &AgentId,
        root_session_id: String,
        turns: std::collections::HashSet<String>,
    ) {
        #[cfg(test)]
        self.stopped_in
            .lock()
            .push((root_session_id.clone(), turns.clone()));
        let command = AcpCommand::StopSubagentsIn {
            root_session_id,
            turns,
        };
        let sent = self.command_tx(agent_id).map(|tx| tx.send(command).is_ok());
        if sent != Ok(true) {
            log::info!("[acp] an agent that is gone has no subagents to stop");
        }
    }

    /// Upsert an orchestrated subagent's record into the chat it renders in,
    /// on the chat's agent driver, and deliver its card. The engine's one
    /// write path into a chat: persistence, relay and reopened chats read
    /// the same record.
    pub(crate) async fn upsert_subagent_record(
        &self,
        agent_id: &AgentId,
        record: crate::acp::subagents::Subagent,
        content: Option<String>,
    ) -> Result<(), String> {
        self.upsert_subagent_record_with(agent_id, record, content, false)
            .await
    }

    /// Deliver an orchestrated subagent card that explicitly transitions an
    /// idle run back to running (`subagent_send` resume).
    pub(crate) async fn resume_subagent_record(
        &self,
        agent_id: &AgentId,
        record: crate::acp::subagents::Subagent,
    ) -> Result<(), String> {
        self.upsert_subagent_record_with(agent_id, record, None, true)
            .await
    }

    async fn upsert_subagent_record_with(
        &self,
        agent_id: &AgentId,
        record: crate::acp::subagents::Subagent,
        content: Option<String>,
        allow_resume: bool,
    ) -> Result<(), String> {
        let tx = self.command_tx(agent_id)?;
        send_command(&tx, |reply| AcpCommand::UpsertSubagent {
            record,
            content,
            allow_resume,
            reply,
        })
        .await
    }

    /// Issue #837 split-brain guard: reject a reopen (`session/load` /
    /// `session/resume`) when a DIFFERENT live agent owns the session and its
    /// driver still has a prompt turn in flight for it, or the host still gets
    /// one ready there. Reusing the same
    /// agent, an owner that went idle, or an unowned session all pass. The
    /// conservative rejection keeps the original agent as the sole prompt
    /// receiver instead of transferring ownership silently.
    async fn reject_session_owned_by_other_mid_turn(
        &self,
        agent_id: &AgentId,
        session_id: &SessionId,
    ) -> Result<(), String> {
        for owner in self.other_holders(agent_id, session_id).await {
            // First: a turn is no longer starting once the driver has it.
            let turn_active = self.starting_turns.any_on(&owner, &session_id.0)
                || self
                    .is_turn_active(&owner, session_id.clone())
                    .await
                    .unwrap_or(false);
            if turn_active {
                log::warn!(
                    "[acp] session {} reopen rejected: owned by live agent {} with a turn in \
                     flight ({})",
                    crate::logging::redact_session_id(&session_id.0),
                    owner.0,
                    ACP_SESSION_OWNED_BY_OTHER
                );
                return Err(format!(
                    "{ACP_SESSION_OWNED_BY_OTHER}: session {} is owned by live agent {} with a \
                     turn in flight; stop that agent or wait for the turn to complete",
                    session_id.0, owner.0
                ));
            }
        }
        Ok(())
    }

    /// Verify that a live agent's authoritative driver owns this session.
    /// Web prompt handling calls this before claiming a turn or mutating replay.
    pub async fn owns_session(
        &self,
        agent_id: &AgentId,
        session_id: SessionId,
    ) -> Result<bool, String> {
        let tx = self.command_tx(agent_id)?;
        send_command(&tx, |reply| AcpCommand::OwnsSession { session_id, reply }).await
    }

    /// Query the authoritative driver turn state through the agent channel.
    pub async fn is_turn_active(
        &self,
        agent_id: &AgentId,
        session_id: SessionId,
    ) -> Result<bool, String> {
        let tx = self.command_tx(agent_id)?;
        send_command(&tx, |reply| AcpCommand::IsTurnActive { session_id, reply }).await
    }

    /// Await authoritative turn completion without polling or sleeps.
    pub async fn wait_turn_idle(
        &self,
        agent_id: &AgentId,
        session_id: SessionId,
    ) -> Result<(), String> {
        let tx = self.command_tx(agent_id)?;
        send_command(&tx, |reply| AcpCommand::WaitTurnIdle { session_id, reply }).await
    }

    /// The modes and options of a session, as its agent reports them now.
    pub(crate) async fn reported_controls(
        &self,
        agent_id: &AgentId,
        session_id: SessionId,
    ) -> Result<Option<ReportedControls>, String> {
        let tx = self.command_tx(agent_id)?;
        send_command(&tx, |reply| AcpCommand::ReportedControls {
            session_id,
            reply,
        })
        .await
    }

    /// Set the session's active mode.
    pub async fn set_mode(
        &self,
        agent_id: &AgentId,
        session_id: SessionId,
        mode_id: String,
    ) -> Result<(), String> {
        self.switch_mode(agent_id, session_id, mode_id).await?;
        Ok(())
    }

    /// [`Self::set_mode`]. Answers the modes the agent reported while it
    /// switched: one that takes a switch may stay where it was.
    pub(crate) async fn switch_mode(
        &self,
        agent_id: &AgentId,
        session_id: SessionId,
        mode_id: String,
    ) -> Result<Vec<String>, String> {
        let tx = self.command_tx(agent_id)?;
        let reported: Vec<String> = send_command(&tx, |reply| AcpCommand::SetMode {
            session_id: session_id.clone(),
            mode_id: mode_id.clone(),
            reply,
        })
        .await?;
        if reported.is_empty() || reported.contains(&mode_id) {
            self.mode_was_set(&session_id);
        }
        Ok(reported)
    }

    /// Set the session's active model.
    pub async fn set_model(
        &self,
        agent_id: &AgentId,
        session_id: SessionId,
        model_id: String,
    ) -> Result<(), String> {
        let tx = self.command_tx(agent_id)?;
        let during_reopen = send_command(&tx, |reply| AcpCommand::SetModel {
            session_id: session_id.clone(),
            model_id: model_id.clone(),
            reopens: Arc::clone(&self.reopen_gates),
            reply,
        })
        .await?;
        self.model_was_set(&session_id, during_reopen.then_some(model_id.as_str()));
        Ok(())
    }

    /// Set an option, returning its snapshot if the agent supplied one.
    pub(crate) async fn set_config_option(
        &self,
        agent_id: &AgentId,
        session_id: SessionId,
        config_id: String,
        value: ConfigOptionValue,
    ) -> Result<Option<Vec<SessionConfigOption>>, String> {
        let set = self
            .switch_option(agent_id, session_id, config_id, value)
            .await?;
        Ok(set.options)
    }

    /// [`Self::set_config_option`], with the modes the agent reported while it
    /// did so.
    pub(crate) async fn switch_option(
        &self,
        agent_id: &AgentId,
        session_id: SessionId,
        config_id: String,
        value: ConfigOptionValue,
    ) -> Result<OptionSet, String> {
        let tx = self.command_tx(agent_id)?;
        let set = send_command(&tx, |reply| AcpCommand::SetConfigOption {
            session_id: session_id.clone(),
            config_id: config_id.clone(),
            value: value.clone(),
            reopens: Arc::clone(&self.reopen_gates),
            reply,
        })
        .await?;
        self.option_was_set(&session_id, &config_id, set.during_reopen.then_some(&value));
        Ok(set)
    }

    /// Route a permission decision back to a waiting agent request.
    ///
    /// `option_id == None` resolves the request with `cancelled`; `Some(id)`
    /// resolves it with the selected option.
    pub async fn respond_permission(
        &self,
        agent_id: &AgentId,
        request_id: String,
        option_id: Option<String>,
    ) -> Result<(), String> {
        let outcome = match option_id {
            Some(id) => RequestPermissionOutcome::Selected(SelectedPermissionOutcome::new(id)),
            None => RequestPermissionOutcome::Cancelled,
        };
        let tx = self.command_tx(agent_id)?;
        send_command(&tx, |reply| AcpCommand::RespondPermission {
            request_id,
            outcome,
            reply,
        })
        .await
    }

    /// Route a chat MCP-install decision to the parked host tool. Secret
    /// values stay inside `decision` and are not logged here. `session_id`
    /// must be the session the install is parked on.
    pub fn answer_mcp_install(
        &self,
        request_id: &str,
        session_id: &str,
        decision: crate::acp::host_mcp::mcp_install::McpInstallDecision,
    ) -> Result<(), crate::acp::host_mcp::mcp_install::McpInstallAnswerError> {
        self.host_plan_server
            .answer_mcp_install(request_id, session_id, decision)
    }

    #[cfg(test)]
    pub fn host_plan_server_for_tests(&self) -> Arc<crate::acp::host_mcp::parent::HostPlanServer> {
        Arc::clone(&self.host_plan_server)
    }

    /// The shared host tool server, for wiring the orchestrator at install.
    pub(crate) fn host_plan_server(&self) -> Arc<crate::acp::host_mcp::parent::HostPlanServer> {
        Arc::clone(&self.host_plan_server)
    }

    /// Route a structured-question answer (issue #411) back to a waiting agent
    /// request.
    ///
    /// `values == None` resolves the question as cancelled; `Some(values)`
    /// resolves it with the selected option values (exactly-once: the first
    /// answer wins; a later `answer_question` for the same id gets
    /// `"unknown question request"`, surfaced as `Ok(())` by the command
    /// wrapper).
    pub async fn answer_question(
        &self,
        agent_id: &AgentId,
        question_id: String,
        values: Option<Vec<String>>,
    ) -> Result<(), String> {
        let tx = self.command_tx(agent_id)?;
        send_command(&tx, |reply| AcpCommand::AnswerQuestion {
            question_id,
            values,
            reply,
        })
        .await
    }

    /// Run the ACP `authenticate` method for an agent with the given method id
    /// (one of the ids advertised in the `initialize` response).
    pub async fn authenticate(
        &self,
        agent_id: &AgentId,
        method_id: String,
        credential: Option<AuthCredential>,
    ) -> Result<(), String> {
        if let Some(sign_in) = self.antigravity_agent.sign_in(agent_id) {
            return self
                .authenticate_sign_in(agent_id, &sign_in, method_id, credential)
                .await;
        }
        let result = self.authenticate_agent(agent_id, method_id, credential).await;
        self.antigravity_login_touched(agent_id);
        result
    }

    async fn authenticate_agent(
        &self,
        agent_id: &AgentId,
        method_id: String,
        credential: Option<AuthCredential>,
    ) -> Result<(), String> {
        let tx = self.command_tx(agent_id)?;
        let managed = self.is_managed_codex(agent_id);
        let result = send_command(&tx, |reply| AcpCommand::Authenticate {
            method_id,
            credential,
            reply,
        })
        .await;
        self.codex_login_settled(agent_id, managed, result)
    }

    /// Complete a pending elicitation. `action` is `accept`, `decline`, or `cancel`.
    pub async fn respond_elicitation(
        &self,
        agent_id: &AgentId,
        request_id: String,
        action: String,
        content: Option<serde_json::Map<String, Value>>,
    ) -> Result<(), String> {
        let tx = self.command_tx(agent_id)?;
        send_command(&tx, |reply| AcpCommand::RespondElicitation {
            request_id,
            action,
            content,
            reply,
        })
        .await
    }

    /// Replay a user-pasted loopback OAuth redirect against the agent's own
    /// callback listener (the paste-back half of the headless browser-auth
    /// flow, spec-acp-terminal-auth).
    ///
    /// The agent's listener binds the port embedded in the pasted URL, so the
    /// replay needs no port knowledge: `browser_shim::deliver_auth_redirect`
    pub async fn deliver_auth_redirect(
        &self,
        agent_id: &AgentId,
        url: String,
    ) -> Result<u16, String> {
        if !self.agents.lock().contains_key(agent_id) {
            return Err(format!("unknown agent: {agent_id}"));
        }
        if let Some(sign_in) = self.antigravity_agent.sign_in(agent_id) {
            if sign_in.link {
                return sign_in.deliver(&url).map(|()| 200);
            }
        }
        let result = crate::acp::browser_shim::deliver_auth_redirect(&url).await;
        self.codex_login_settled(agent_id, self.is_managed_codex(agent_id), result)
    }

    /// Kill an agent: stop its driver thread and join it. Idempotent. Every
    /// sink sees `session_closed` for each live session, then
    /// `agent_disconnected` with reason `killed`.
    pub async fn kill(&self, agent_id: &AgentId) -> Result<(), String> {
        self.stop_agent(agent_id, ExitIntent::Killed).await
    }

    /// Delete a persisted session. A quick chat stops every live agent that
    /// owns the session, and the agent id stored at create, before the folder
    /// and the record are removed. A project chat and an older unassigned
    /// chat only remove the record.
    pub async fn delete_persisted_session(
        &self,
        persistence: &SessionPersistence,
        session_id: &str,
    ) -> Result<(), SessionPersistenceError> {
        self.forget_launch_recipe(session_id, None);
        self.claude_agent.forget_chat_account(session_id);
        self.codex_agent.forget_chat_account(session_id);
        self.antigravity_agent.forget_chat_account(session_id);
        if let Ok(metadata) = persistence.metadata(session_id) {
            if metadata.kind == crate::acp::session_persistence::SessionKind::Quick {
                // `runtime_agent_id` is the agent from create. Reopen starts a
                // new agent and does not rewrite that field.
                self.stop_quick_chat_agents(session_id, metadata.runtime_agent_id.as_deref())
                    .await;
            }
        }
        persistence.delete_session(session_id).await?;
        crate::acp::vendor::opencode::relink::forget(persistence, session_id);
        // At once: a queued edit must not go out while the rest is cleaned up.
        if let Some(crew) = crate::crew::installed() {
            crew.requests.chat_deleted(session_id);
        }
        // A deleted chat's interrupted subagent runs are never resumed.
        if let Some(engine) = crate::acp::orchestrator::installed() {
            engine.chat_deleted(session_id).await;
        }
        Ok(())
    }

    /// Stop the live owners of a quick chat, then the stored create-time id.
    /// An unknown or already-stopped id is success. The caller removes the
    /// folder only after this returns.
    async fn stop_quick_chat_agents(&self, session_id: &str, recorded_agent_id: Option<&str>) {
        let live: Vec<AgentId> = self.agents.lock().keys().cloned().collect();
        let mut stop = Vec::new();
        for agent_id in live {
            match self
                .owns_session(&agent_id, SessionId::new(session_id))
                .await
            {
                Ok(true) => stop.push(agent_id),
                Ok(false) => {}
                Err(error) => {
                    log::warn!(
                        "[quick-chat] ownership query failed before delete session_id={} \
                         agent_id={} error={error}",
                        crate::logging::redact_session_id(session_id),
                        agent_id.0
                    );
                }
            }
        }
        if let Some(agent_id) = recorded_agent_id.filter(|id| !id.is_empty()) {
            let recorded = AgentId(agent_id.to_string());
            // It may run other chats by now, and this one is not on it.
            if !stop.contains(&recorded) && !self.holds_another_chat(&recorded, session_id).await {
                stop.push(recorded);
            }
        }
        for agent_id in stop {
            log::info!(
                "[quick-chat] stopping agent before delete session_id={} agent_id={}",
                crate::logging::redact_session_id(session_id),
                agent_id.0
            );
            let _ = self.kill(&agent_id).await;
        }
    }

    /// Stop an agent for the idle reaper: same teardown as [`Self::kill`], but
    /// announced with reason `reaped`. Refused while a turn is being made ready
    /// for the agent.
    pub async fn reap_agent(&self, agent_id: &AgentId) -> Result<(), String> {
        self.stop_agent(agent_id, ExitIntent::Reaped).await
    }

    /// [`Self::kill`] without the join, for callers that cannot await (a
    /// `Drop`). The driver still winds down and kills the agent process; only
    /// the wait for its thread is skipped. Idempotent.
    pub(crate) fn kill_detached(&self, agent_id: &AgentId) {
        if let Ok(entry) = self.take_entry(agent_id, ExitIntent::Killed) {
            drop(self.wind_down(agent_id, ExitIntent::Killed, entry));
        }
    }

    async fn stop_agent(&self, agent_id: &AgentId, intent: ExitIntent) -> Result<(), String> {
        let entry = self.take_entry(agent_id, intent)?;
        if let Some(handle) = self.wind_down(agent_id, intent, entry) {
            // Bounded join: a wedged agent must never make `kill` hang.
            join_thread_bounded(handle).await;
        }
        Ok(())
    }

    /// Deregister the agent. `None` when it is already gone.
    fn take_entry(
        &self,
        agent_id: &AgentId,
        intent: ExitIntent,
    ) -> Result<Option<AgentEntry>, String> {
        let mut agents = self.agents.lock();
        // Under the lock: a turn is noted before it looks the agent up, so it
        // is either seen here or finds the agent gone.
        if intent == ExitIntent::Reaped && self.starting_turns.on(agent_id) > 0 {
            return Err("a turn is being made ready for it".to_string());
        }
        self.antigravity_agent.end_sign_in(agent_id);
        // The exit intent is recorded under the same `agents` lock the
        // driver's self-reap removes its entry under, so a teardown that races
        // this stop either removed the entry first (nothing to stop) or reads
        // the intent already set and announces `killed`/`reaped`.
        let entry = agents.remove(agent_id);
        if let Some(entry) = &entry {
            entry.exit.set(intent);
        }
        Ok(entry)
    }

    /// Ask the driver of an agent that [`Self::take_entry`] deregistered to
    /// shut down. Returns the driver thread to join, or `None` when the agent
    /// was already gone.
    fn wind_down(
        &self,
        agent_id: &AgentId,
        intent: ExitIntent,
        entry: Option<AgentEntry>,
    ) -> Option<JoinHandle<()>> {
        // Orchestrated runs whose parent agent is this one stop with it in
        // the driver teardown (`settle_orphaned_runs`), which every exit runs.
        //
        // The agent's prompts can never be answered, so release them and
        // their queue slots now instead of waiting for the teardown's
        // `agent_disconnected` (a wedged driver may take the whole join bound
        // to tear down). This runs even when the agent already reaped itself:
        // an orchestrated child's own disconnect reaches only its private
        // sinks, so the kill its run's settle sends is the only release of
        // the prompts it raised on its chat.
        for sink in &self.sinks {
            if let Some(relay) = sink.as_ws_relay() {
                relay.release_agent_tickets(agent_id);
            }
        }
        let mut entry = entry?;
        log::info!("[acp] stopping agent {agent_id} ({intent:?})");

        // Ask the driver loop to wind down, then drop the sender so the loop
        // ends even if the Shutdown was not observed.
        let _ = entry.command_tx.send(AcpCommand::Shutdown);
        drop(entry.command_tx);
        entry.join_handle.take()
    }

    /// Kill all agents and surface join/persistence durability failures.
    ///
    /// This is the process-exit path (standalone SIGTERM and desktop exit),
    /// not a single-agent kill. It flags process shutdown under the `agents`
    /// lock BEFORE draining so a spawn that finishes init concurrently is
    /// refused at registration rather than inserted past the drain (a driver
    /// nobody stops/joins, and a session writer that would outlive
    /// `shutdown_persistence` without a closed status). The persistence flag
    /// tells each live driver to leave its session writer installed so
    /// `shutdown_persistence` can append the #842 interrupted marker and
    /// persist status `Closed`. [`Self::kill`] sets neither flag.
    pub async fn kill_all_checked(&self) -> Result<(), String> {
        let entries: Vec<(AgentId, AgentEntry)> = {
            let mut agents = self.agents.lock();
            // Both stores happen under the same lock `spawn_with_sinks` checks
            // them under, so a registration cannot interleave between the flag
            // being set and the map being emptied.
            self.process_shutdown.store(true, Ordering::Release);
            if let Some(persistence) = &self.persistence {
                persistence.begin_process_shutdown();
            }
            agents.drain().collect()
        };

        let mut handles = Vec::new();
        for (_, mut entry) in entries {
            entry.exit.set(ExitIntent::Shutdown);
            let _ = entry.command_tx.send(AcpCommand::Shutdown);
            drop(entry.command_tx);
            if let Some(handle) = entry.join_handle.take() {
                handles.push(handle);
            }
        }

        if handles.is_empty() {
            if let Some(persistence) = &self.persistence {
                persistence
                    .flush_all()
                    .await
                    .map_err(|error| error.to_string())?;
            }
            return Ok(());
        }

        // Bounded join across all threads so app exit can't hang on one stuck
        // agent. We join concurrently and cap the total wait at JOIN_TIMEOUT.
        let join_all = tokio::task::spawn_blocking(move || {
            for handle in handles {
                let _ = handle.join();
            }
        });
        tokio::time::timeout(JOIN_TIMEOUT, join_all)
            .await
            .map_err(|_| format!("agent shutdown exceeded {JOIN_TIMEOUT:?}"))?
            .map_err(|error| error.to_string())?;
        if let Some(persistence) = &self.persistence {
            persistence
                .flush_all()
                .await
                .map_err(|error| error.to_string())?;
        }
        Ok(())
    }

    #[cfg(test)]
    pub(crate) fn install_test_agent_with_sessions(
        &self,
        agent_id: AgentId,
        sessions: std::collections::HashSet<String>,
    ) {
        self.install_test_agent_with_turns(agent_id, sessions, Vec::new(), false);
    }

    /// Prompt-flow fake driver: answers the commands `handle_send_prompt`
    /// needs without a real agent binary, and reproduces the real command
    /// loop for `SendPrompt` through [`FakeDriver`] (real `DriverState`
    /// single-flight → `ACP_TURN_IN_PROGRESS`, the accept hook before the
    /// turn starts, and the real terminator helpers). `turns` scripts the
    /// outcome of successive prompts (default: `EndTurn`); `emit_chunk` makes
    /// the driver emit an agent `message_chunk` immediately after accepting.
    #[cfg(test)]
    pub(crate) fn install_test_agent_with_turns(
        &self,
        agent_id: AgentId,
        sessions: std::collections::HashSet<String>,
        turns: Vec<FakeTurn>,
        emit_chunk: bool,
    ) {
        let driver = FakeDriver::new(self.sinks.clone(), agent_id.clone(), turns, emit_chunk);
        self.install_fake_driver_agent(agent_id, sessions, driver, None);
    }

    /// [`Self::install_test_agent_with_turns`] with the first prompt's accept
    /// ack withheld until `accept_gate` fires: the driver has accepted and runs
    /// the turn, but `start_prompt` stays pending.
    #[cfg(test)]
    pub(crate) fn install_test_agent_with_gated_accept(
        &self,
        agent_id: AgentId,
        sessions: std::collections::HashSet<String>,
        turns: Vec<FakeTurn>,
        accept_gate: oneshot::Receiver<()>,
    ) {
        let driver = FakeDriver::new(self.sinks.clone(), agent_id.clone(), turns, false)
            .with_accept_gate(accept_gate);
        self.install_fake_driver_agent(agent_id, sessions, driver, None);
    }

    /// [`Self::install_test_agent_with_turns`] plus scripted `authenticate`
    /// outcomes (slow / failing / crashing handler) — the relay-fault harness
    /// fixture. Successive `authenticate` requests consume `auths` in order;
    /// once exhausted they answer `Ok` immediately.
    #[cfg(test)]
    pub(crate) fn install_test_agent_with_scripts(
        &self,
        agent_id: AgentId,
        sessions: std::collections::HashSet<String>,
        turns: Vec<FakeTurn>,
        emit_chunk: bool,
        auths: Vec<FakeAuth>,
    ) {
        let driver = FakeDriver::new(self.sinks.clone(), agent_id.clone(), turns, emit_chunk)
            .with_auths(auths);
        self.install_fake_driver_agent(agent_id, sessions, driver, None);
    }

    /// [`Self::install_test_agent_with_turns`] that also keeps the content
    /// of every prompt the agent receives, in order.
    #[cfg(test)]
    pub(crate) fn install_test_agent_capturing_prompts(
        &self,
        agent_id: AgentId,
        sessions: std::collections::HashSet<String>,
    ) -> Arc<Mutex<Vec<Vec<ContentBlock>>>> {
        let capture = Arc::new(Mutex::new(Vec::new()));
        let driver = FakeDriver::new(self.sinks.clone(), agent_id.clone(), Vec::new(), false);
        self.install_fake_driver_agent(agent_id, sessions, driver, Some(Arc::clone(&capture)));
        capture
    }

    /// Let the test agent `agent_id` be the registry agent `config_id`.
    #[cfg(test)]
    pub(crate) fn set_test_agent_kind(&self, agent_id: &AgentId, config_id: &str) {
        let mut agents = self.agents.lock();
        let entry = agents.get_mut(agent_id).expect("an installed test agent");
        entry.config_id = Some(config_id.to_string());
    }

    #[cfg(test)]
    fn install_fake_driver_agent(
        &self,
        agent_id: AgentId,
        sessions: std::collections::HashSet<String>,
        driver: FakeDriver,
        capture: Option<Arc<Mutex<Vec<Vec<ContentBlock>>>>>,
    ) {
        let (command_tx, mut command_rx) = mpsc::unbounded_channel();
        let (sinks, own_id) = (self.sinks.clone(), agent_id.clone());
        tokio::spawn(async move {
            while let Some(command) = command_rx.recv().await {
                match command {
                    AcpCommand::OwnsSession { session_id, reply } => {
                        let _ = reply.send(Ok(sessions.contains(&session_id.0)));
                    }
                    AcpCommand::SessionIds { reply } => {
                        let _ = reply.send(Ok(sessions.iter().cloned().collect::<Vec<_>>()));
                    }
                    AcpCommand::IsTurnActive { session_id, reply } => {
                        let _ = reply.send(Ok(driver.is_turn_active(&session_id.0)));
                    }
                    AcpCommand::ReportedControls { reply, .. } => {
                        let _ = reply.send(Ok(None));
                    }
                    // Every switch works, and is told as the real loop does.
                    AcpCommand::SetMode {
                        session_id,
                        mode_id,
                        reply,
                    } => {
                        let event = events::ModeUpdateEvent {
                            agent_id: own_id.clone(),
                            session_id,
                            current_mode_id: agent_client_protocol::v1::schema::SessionModeId::new(mode_id),
                            available_modes: Vec::new(),
                        };
                        let chat = Some(event.session_id.0.as_str());
                        events::fan_out(&sinks, chat, events::EVENT_MODE_UPDATE, &event);
                        let _ = reply.send(Ok(Vec::new()));
                    }
                    // Story 10 (cross-client continuity): `IsEphemeralSession`
                    // → false (so the accepted `user_prompt` is the durable
                    // transcript the cross-client restore test reads back via
                    // `handle_get_session_payload`).
                    AcpCommand::IsEphemeralSession { reply, .. } => {
                        let _ = reply.send(Ok(false));
                    }
                    // Story 8: the fake driver's promote is a no-op Ok — nothing
                    // is ephemeral in this harness, and idempotent Ok is the
                    // contract for an already-durable session.
                    AcpCommand::PromoteSession { reply, .. } => {
                        let _ = reply.send(Ok(false));
                    }
                    AcpCommand::SendPrompt {
                        session_id,
                        content,
                        turn_id,
                        on_accept,
                        accepted,
                        reply,
                    } => {
                        if let Some(capture) = &capture {
                            capture.lock().push(content);
                        }
                        driver.send_prompt(session_id, turn_id, on_accept, accepted, reply);
                    }
                    AcpCommand::CancelPrompt {
                        session_id,
                        turn_id,
                        in_circles,
                        reply,
                    } => {
                        let turn_id = turn_id.as_deref();
                        let cancelled = driver.cancel(&session_id.0, turn_id, in_circles);
                        let _ = reply.send(Ok(cancelled));
                    }
                    AcpCommand::Steer {
                        session_id,
                        turn_id,
                        content,
                        reply,
                    } => {
                        let steered = driver.steer(&session_id.0, turn_id.as_deref());
                        let is_in = matches!(steered, SteerResult::Injected { .. });
                        if let Some(capture) = capture.as_ref().filter(|_| is_in) {
                            capture.lock().push(content);
                        }
                        let _ = reply.send(Ok(steered));
                    }
                    AcpCommand::Authenticate { reply, .. } => driver.authenticate(reply),
                    AcpCommand::RespondElicitation { reply, .. } => {
                        let _ = reply.send(Ok(()));
                    }
                    // Unhandled commands are silently dropped (same behavior
                    // as the prior `if let`). A reply-bearing variant dropped
                    // here will cause the caller to hang — future tests that
                    // add new commands should add a dedicated match arm.
                    _ => {}
                }
            }
        });
        self.agents.lock().insert(
            agent_id,
            AgentEntry {
                command_tx,
                capabilities: AgentCapabilities::default(),
                stable_namespace: None,
                name: "test-agent".to_string(),
                config_id: None,
                join_handle: None,
                exit: Default::default(),
                stamp: SpawnStamp::default(),
            },
        );
    }

    /// Issue #837 reaper fixture: a fake driver owning exactly `sessions`,
    /// reporting `active_turn` for every owned session and `ephemeral` for
    /// session membership. Records `DisposeEphemeralSession` + `Shutdown`
    /// deliveries in the returned [`ReapRecord`] so the reaper tests can
    /// observe what the loop did to the agent.
    #[cfg(test)]
    #[allow(clippy::type_complexity)]
    pub(crate) fn install_test_agent_with_reap_state(
        &self,
        agent_id: AgentId,
        sessions: std::collections::HashSet<String>,
        active_turn: bool,
        ephemeral: bool,
    ) -> Arc<ReapRecord> {
        let record = Arc::new(ReapRecord {
            disposed: Mutex::new(Vec::new()),
            shut_down: Mutex::new(false),
            activity: Mutex::new(crate::acp::AgentActivity {
                active_turns: usize::from(active_turn),
                pending_permissions: 0,
                pending_questions: 0,
                pending_elicitations: 0,
                running_terminals: 0,
                running_subagents: 0,
                reopens_in_flight: 0,
                unprompted_sessions: 0,
                running_background_commands: 0,
                running_orchestrated_runs: 0,
                last_active_at: std::time::Instant::now(),
            }),
            probes: Mutex::new(0),
            turn_begins_at_probe: Mutex::new(None),
            refuses_disposal: Mutex::new(false),
        });
        let record_for_task = record.clone();
        let (command_tx, mut command_rx) = mpsc::unbounded_channel();
        tokio::spawn(async move {
            while let Some(command) = command_rx.recv().await {
                match command {
                    AcpCommand::OwnsSession { session_id, reply } => {
                        let _ = reply.send(Ok(sessions.contains(&session_id.0)));
                    }
                    AcpCommand::SessionIds { reply } => {
                        let _ = reply.send(Ok(sessions.iter().cloned().collect::<Vec<_>>()));
                    }
                    AcpCommand::IsTurnActive { reply, .. } => {
                        let _ = reply.send(Ok(record_for_task.activity.lock().active_turns > 0));
                    }
                    AcpCommand::ActivityProbe { reply } => {
                        let probe = {
                            let mut probes = record_for_task.probes.lock();
                            *probes += 1;
                            *probes
                        };
                        if *record_for_task.turn_begins_at_probe.lock() == Some(probe) {
                            record_for_task.activity.lock().active_turns = 1;
                        }
                        let _ = reply.send(Ok(*record_for_task.activity.lock()));
                    }
                    AcpCommand::IsEphemeralSession { session_id, reply } => {
                        let _ = reply.send(Ok(ephemeral && sessions.contains(&session_id.0)));
                    }
                    AcpCommand::DisposeEphemeralSession { session_id, reply } => {
                        // Mirrors the real command loop: only an ephemeral
                        // session owned by this driver can be disposed.
                        if *record_for_task.refuses_disposal.lock()
                            || !(ephemeral && sessions.contains(&session_id.0))
                        {
                            let _ = reply.send(Err("session is not ephemeral".to_string()));
                            continue;
                        }
                        record_for_task.disposed.lock().push(session_id.0);
                        let _ = reply.send(Ok(()));
                    }
                    AcpCommand::Shutdown => {
                        *record_for_task.shut_down.lock() = true;
                    }
                    _ => {}
                }
            }
        });
        self.agents.lock().insert(
            agent_id,
            AgentEntry {
                command_tx,
                capabilities: AgentCapabilities::default(),
                stable_namespace: None,
                name: "test-agent".to_string(),
                config_id: None,
                join_handle: None,
                exit: Default::default(),
                stamp: SpawnStamp::default(),
            },
        );
        record
    }

    /// Fixture: `agent_id` says that it can resume a session.
    #[cfg(test)]
    pub(crate) fn let_test_agent_resume(&self, agent_id: &AgentId) {
        let mut agents = self.agents.lock();
        if let Some(entry) = agents.get_mut(agent_id) {
            entry.capabilities.session_capabilities.resume = Some(Default::default());
        }
    }

    /// CAP-11 (VG2): install a test agent whose capabilities pass
    /// `gate_resume_session` (`sessionCapabilities.resume` advertised) and
    /// whose command loop answers `AcpCommand::ResumeSession` with an empty ok
    /// outcome, so `handle_resume_session`'s success path is reachable from
    /// the WS layer. `OwnsSession` behaves like
    /// `install_test_agent_with_sessions`. `session/new` answers with the id
    /// `sess-created`. The returned receiver gets the MCP list of every
    /// `session/new` and `session/resume`, in arrival order.
    #[cfg(test)]
    pub(crate) fn install_test_agent_with_resume(
        &self,
        agent_id: AgentId,
        sessions: std::collections::HashSet<String>,
    ) -> mpsc::UnboundedReceiver<Option<Vec<McpServer>>> {
        let (sent_tx, sent_rx) = mpsc::unbounded_channel();
        let (command_tx, mut command_rx) = mpsc::unbounded_channel();
        tokio::spawn(async move {
            while let Some(command) = command_rx.recv().await {
                match command {
                    AcpCommand::NewSession {
                        mcp_servers, reply, ..
                    } => {
                        let _ = sent_tx.send(Some(mcp_servers));
                        let _ = reply.send(Ok(NewSessionOutcome {
                            session_id: SessionId("sess-created".to_string()),
                            modes: None,
                            models: None,
                            config_options: None,
                            cwd: None,
                            antigravity_tier: None,
                        }));
                    }
                    AcpCommand::OwnsSession { session_id, reply } => {
                        let _ = reply.send(Ok(sessions.contains(&session_id.0)));
                    }
                    AcpCommand::SessionIds { reply } => {
                        let _ = reply.send(Ok(sessions.iter().cloned().collect::<Vec<_>>()));
                    }
                    AcpCommand::IsTurnActive { reply, .. } => {
                        let _ = reply.send(Ok(false));
                    }
                    AcpCommand::IsEphemeralSession { reply, .. } => {
                        let _ = reply.send(Ok(false));
                    }
                    AcpCommand::ResumeSession {
                        mcp_servers, reply, ..
                    } => {
                        let _ = sent_tx.send(mcp_servers);
                        let _ = reply.send(Ok(SessionReopenOutcome {
                            modes: None,
                            models: None,
                            config_options: None,
                            answered_by_host: false,
                            recovered_cwd: None,
                        }));
                    }
                    _ => {}
                }
            }
        });
        let mut capabilities = AgentCapabilities::default();
        capabilities.session_capabilities.resume =
            Some(agent_client_protocol::v1::schema::SessionResumeCapabilities::default());
        self.agents.lock().insert(
            agent_id,
            AgentEntry {
                command_tx,
                capabilities,
                stable_namespace: None,
                name: "test-agent".to_string(),
                config_id: None,
                join_handle: None,
                exit: Default::default(),
                stamp: SpawnStamp::default(),
            },
        );
        sent_rx
    }

    /// Fixture for the "agent already resolved it" race: the fake driver
    /// answers every permission response / question / elicitation answer with
    /// the driver's `unknown … request` error (no outstanding `Responder`).
    #[cfg(test)]
    pub(crate) fn install_test_agent_without_responders(&self, agent_id: AgentId) {
        let (command_tx, mut command_rx) = mpsc::unbounded_channel();
        tokio::spawn(async move {
            while let Some(command) = command_rx.recv().await {
                match command {
                    AcpCommand::RespondPermission {
                        request_id, reply, ..
                    } => {
                        let _ =
                            reply.send(Err(format!("unknown permission request: {request_id}")));
                    }
                    AcpCommand::AnswerQuestion {
                        question_id, reply, ..
                    } => {
                        let _ = reply.send(Err(format!("unknown question request: {question_id}")));
                    }
                    AcpCommand::RespondElicitation {
                        request_id, reply, ..
                    } => {
                        let _ =
                            reply.send(Err(format!("unknown elicitation request: {request_id}")));
                    }
                    _ => {}
                }
            }
        });
        self.agents.lock().insert(
            agent_id,
            AgentEntry {
                command_tx,
                capabilities: AgentCapabilities::default(),
                stable_namespace: None,
                name: "test-agent".to_string(),
                config_id: None,
                join_handle: None,
                exit: Default::default(),
                stamp: SpawnStamp::default(),
            },
        );
    }

    /// Destructive-op guard fixture: the fake driver owns `sessions`, each
    /// with its own workspace root and turn state (`(session id, root,
    /// active turn)`). Answers `SessionIds`/`SessionRoots`/`IsTurnActive`.
    #[cfg(test)]
    pub(crate) fn install_test_agent_with_session_roots(
        &self,
        agent_id: AgentId,
        sessions: Vec<(String, PathBuf, bool)>,
    ) {
        let (command_tx, mut command_rx) = mpsc::unbounded_channel();
        tokio::spawn(async move {
            while let Some(command) = command_rx.recv().await {
                match command {
                    AcpCommand::SessionIds { reply } => {
                        let _ =
                            reply.send(Ok(sessions.iter().map(|(id, ..)| id.clone()).collect()));
                    }
                    AcpCommand::SessionRoots { reply } => {
                        let _ = reply.send(Ok(sessions
                            .iter()
                            .map(|(id, root, _)| (id.clone(), root.clone()))
                            .collect()));
                    }
                    AcpCommand::IsTurnActive { session_id, reply } => {
                        let _ = reply.send(Ok(sessions
                            .iter()
                            .any(|(id, _, active)| *id == session_id.0 && *active)));
                    }
                    // The orchestrator engine's card writes answer Ok here;
                    // the cards themselves are asserted through the engine
                    // tests' real spawn paths.
                    AcpCommand::UpsertSubagent { reply, .. } => {
                        let _ = reply.send(Ok(()));
                    }
                    _ => {}
                }
            }
        });
        self.agents.lock().insert(
            agent_id,
            AgentEntry {
                command_tx,
                capabilities: AgentCapabilities::default(),
                stable_namespace: None,
                name: "test-agent".to_string(),
                config_id: None,
                join_handle: None,
                exit: Default::default(),
                stamp: SpawnStamp::default(),
            },
        );
    }

    /// Issue #837 split-brain-guard fixture: the fake driver owns exactly
    /// `sessions` and reports `active_turn` for every owned session. Answers
    /// `SessionIds`/`OwnsSession`/`IsTurnActive`/`IsEphemeralSession` (the
    /// guard's queries) — `ResumeSession` is NOT answered so a guard that
    /// wrongly passes blocks the test instead of silently succeeding.
    #[cfg(test)]
    pub(crate) fn install_test_agent_with_mid_turn_session(
        &self,
        agent_id: AgentId,
        sessions: std::collections::HashSet<String>,
        active_turn: bool,
    ) {
        let (command_tx, mut command_rx) = mpsc::unbounded_channel();
        tokio::spawn(async move {
            while let Some(command) = command_rx.recv().await {
                match command {
                    AcpCommand::OwnsSession { session_id, reply } => {
                        let _ = reply.send(Ok(sessions.contains(&session_id.0)));
                    }
                    AcpCommand::SessionIds { reply } => {
                        let _ = reply.send(Ok(sessions.iter().cloned().collect::<Vec<_>>()));
                    }
                    AcpCommand::IsTurnActive { reply, .. } => {
                        let _ = reply.send(Ok(active_turn));
                    }
                    AcpCommand::IsEphemeralSession { reply, .. } => {
                        let _ = reply.send(Ok(false));
                    }
                    AcpCommand::ResumeSession { reply, .. } => {
                        let _ = reply.send(Err(
                            "guard must reject before reaching session/resume".to_string()
                        ));
                    }
                    _ => {}
                }
            }
        });
        let mut capabilities = AgentCapabilities::default();
        capabilities.session_capabilities.resume =
            Some(agent_client_protocol::v1::schema::SessionResumeCapabilities::default());
        self.agents.lock().insert(
            agent_id,
            AgentEntry {
                command_tx,
                capabilities,
                stable_namespace: None,
                name: "test-agent".to_string(),
                config_id: None,
                join_handle: None,
                exit: Default::default(),
                stamp: SpawnStamp::default(),
            },
        );
    }

    #[cfg(test)]
    pub(crate) fn install_test_agent_with_prompt_gate(
        &self,
        agent_id: AgentId,
        sessions: std::collections::HashSet<String>,
    ) -> (oneshot::Sender<()>, oneshot::Receiver<()>) {
        let (release_tx, release_rx) = oneshot::channel();
        let (entered_tx, entered_rx) = oneshot::channel();
        let (command_tx, mut command_rx) = mpsc::unbounded_channel();
        let driver = FakeDriver::new(
            self.sinks.clone(),
            agent_id.clone(),
            vec![FakeTurn::Hold {
                release: release_rx,
                entered: entered_tx,
            }],
            false,
        );
        tokio::spawn(async move {
            while let Some(command) = command_rx.recv().await {
                match command {
                    AcpCommand::OwnsSession { session_id, reply } => {
                        let _ = reply.send(Ok(sessions.contains(&session_id.0)));
                    }
                    AcpCommand::IsEphemeralSession { reply, .. } => {
                        let _ = reply.send(Ok(false));
                    }
                    AcpCommand::SendPrompt {
                        session_id,
                        turn_id,
                        on_accept,
                        accepted,
                        reply,
                        ..
                    } => driver.send_prompt(session_id, turn_id, on_accept, accepted, reply),
                    AcpCommand::CancelPrompt {
                        session_id,
                        turn_id,
                        in_circles,
                        reply,
                    } => {
                        let turn_id = turn_id.as_deref();
                        let cancelled = driver.cancel(&session_id.0, turn_id, in_circles);
                        let _ = reply.send(Ok(cancelled));
                    }
                    _ => {}
                }
            }
        });
        self.agents.lock().insert(
            agent_id,
            AgentEntry {
                command_tx,
                capabilities: AgentCapabilities::default(),
                stable_namespace: None,
                name: "test-agent".to_string(),
                config_id: None,
                join_handle: None,
                exit: Default::default(),
                stamp: SpawnStamp::default(),
            },
        );
        (release_tx, entered_rx)
    }

    /// Desktop compatibility wrapper: logs failures because app-exit callers
    /// cannot return them. Standalone uses `kill_all_checked` directly.
    pub async fn kill_all(&self) {
        if let Err(error) = self.kill_all_checked().await {
            log::error!("[acp] shutdown durability failure: {error}");
        }
    }

    pub async fn shutdown_persistence(&self) -> Result<(), String> {
        match &self.persistence {
            Some(persistence) => persistence
                .shutdown()
                .await
                .map_err(|error| error.to_string()),
            None => Ok(()),
        }
    }
}

/// Map the engine's stop outcome onto the wire type `stop_subagent` answers
/// with.
fn stop_outcome_to_wire(
    outcome: crate::acp::orchestrator::StopOutcome,
) -> crate::acp::subagents::StopSubagentOutcome {
    match outcome {
        crate::acp::orchestrator::StopOutcome::Sent => {
            crate::acp::subagents::StopSubagentOutcome::Sent
        }
        crate::acp::orchestrator::StopOutcome::AlreadyEnded => {
            crate::acp::subagents::StopSubagentOutcome::AlreadyEnded
        }
    }
}

/// Map the engine's stop error onto the wire type `stop_subagent` answers
/// with.
fn stop_error_from_engine(
    error: crate::acp::orchestrator::StopError,
) -> crate::acp::subagents::StopSubagentError {
    crate::acp::subagents::StopSubagentError::Failed(error.to_string())
}

#[cfg(test)]
mod tests;
#[cfg(test)]
mod time_limits_tests;
#[cfg(test)]
mod turn_usage_tests;
#[cfg(test)]
mod worktree_branch_tests;

#[cfg(test)]
mod approval_test_agent;
