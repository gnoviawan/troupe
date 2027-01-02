//! What a step asks the world to do: the [`Effect`] the app runs.

use std::collections::BTreeMap;

use serde::Serialize;
use serde_json::Value;

use super::picks_on_the_way::PickSeq;
use super::answer::Answer;
use super::auth_retry::{AuthRetryId, OnDemand};
use super::create::CreateId;
use super::discovery::SessionList;
use super::ensure::EnsureId;
use super::history::OpenId;
use super::host_error::HostError;
use super::import::{ImportId, RequestId};
use super::mcp::TokenCheck;
use super::oneshot::{Disposer, OneShotId};
use super::restore::RunId;
use super::turn::TurnEnd;
use super::types::Object;
use super::window::{PayloadRead, Reload};
use super::{FlightId, Killer};
use crate::Level;

/// What a step asks the world to do. The caller runs these in order.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum Effect {
    /// A boundary log line for the host log.
    Log {
        level: Level,
        source: String,
        message: String,
    },
    /// Write the session's index entry and payload (`persistSession`).
    PersistSession { session_id: String },
    /// Bring the session's chat tab forward if another tab in its pane
    /// hides it, so a consent card is on screen.
    RevealChatTab { session_id: String },
    /// Send `Event::TurnEnd` with this close once the events already queued
    /// have been applied, so chunks racing the terminator join the turn.
    EndTurn(TurnEnd),
    /// Send the prompt command with this turn id through the client's
    /// ledger, then send `Event::PromptSettled` with its outcome.
    DispatchPrompt {
        agent_id: String,
        session_id: String,
        turn_id: String,
        blocks: Vec<Value>,
        #[serde(skip_serializing_if = "Option::is_none")]
        display_blocks: Option<Vec<Value>>,
    },
    /// Send `steer_prompt`, then `Event::SteerSettled` with its outcome.
    SteerPrompt {
        agent_id: String,
        session_id: String,
        blocks: Vec<Value>,
        steer_id: String,
    },
    /// Send `session/cancel` for the session's turn or the agent's own work. `turn_id` names
    /// the turn on screen: a Stop that comes late must not end another one. Without it, the
    /// host stops whatever runs when it arrives.
    CancelPrompt {
        agent_id: String,
        session_id: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        turn_id: Option<String>,
    },
    /// The action the user took failed; show this. `request` names the action when it
    /// carried an id (an open from history), so its caller can tell its own refusal.
    ActionRejected {
        message: String,
        #[serde(skip_serializing)]
        request: Option<RequestId>,
    },
    /// Send `Event::QueueRetryDue` with this generation after `delay_ms`.
    RetryQueueAfter {
        session_id: String,
        delay_ms: f64,
        #[serde(skip_serializing)]
        generation: u64,
    },
    /// Send `Event::PromptResendDue` with this generation after `delay_ms`:
    /// the next resend of a prompt waiting to be confirmed.
    PromptResendAfter {
        session_id: String,
        delay_ms: f64,
        #[serde(skip_serializing)]
        generation: u64,
    },
    /// Save the config's model list, so the pickers show it after a restart.
    PersistModelCatalog { config_id: String, catalog: Value },
    /// Send `session/set_mode`, then `Event::ControlSet` with this effect.
    SetMode {
        agent_id: String,
        session_id: String,
        mode_id: String,
        /// The user picked it: it is saved for the agent and is the chat's own.
        #[serde(skip_serializing)]
        pick: Option<PickSeq>,
        /// The run that sent it, which its outcome moves on.
        #[serde(skip_serializing)]
        run: Option<RunId>,
        /// Sent again after an authenticate on demand (`withAuthRetry`).
        #[serde(skip_serializing)]
        retried: bool,
    },
    /// Send `session/set_model`, then `Event::ControlSet` with this effect.
    SetModel {
        agent_id: String,
        session_id: String,
        model_id: String,
        /// The user picked it: it is saved for the agent and is the chat's own.
        #[serde(skip_serializing)]
        pick: Option<PickSeq>,
        /// The id of the session's model-category option when it was sent.
        #[serde(skip_serializing)]
        model_option: Option<Value>,
        /// The restore that sent it, which its outcome moves on.
        #[serde(skip_serializing)]
        run: Option<RunId>,
        /// Sent again after an authenticate on demand (`withAuthRetry`).
        #[serde(skip_serializing)]
        retried: bool,
    },
    /// Send `session/set_config_option`, then `Event::ControlSet` with this
    /// effect and the agent's option snapshot.
    SetConfigOption {
        agent_id: String,
        session_id: String,
        config_id: String,
        value: Value,
        /// The user picked it: it is saved for the agent and is the chat's own.
        #[serde(skip_serializing)]
        pick: Option<PickSeq>,
        /// The models the session may run when the agent takes the value (`models_to_be`).
        #[serde(skip_serializing)]
        models_at_request: Vec<String>,
        #[serde(skip_serializing)]
        is_model: bool,
        #[serde(skip_serializing)]
        run: Option<RunId>,
        /// Sent again after an authenticate on demand (`withAuthRetry`).
        #[serde(skip_serializing)]
        retried: bool,
    },
    /// Free the session's transcript once the `PersistSession` before this
    /// effect has read it: send `Event::DropSessionTranscript` before the
    /// next event.
    DropSessionTranscript { session_id: String },
    /// Close the chat tab of this session in every project's tree: the chat
    /// is neither live nor in the index, so the tab could show nothing.
    CloseChatTab { session_id: String },
    /// Write the durable switch marker on the old session's log, then send
    /// `Event::AgentCommandDone` or `AgentCommandFailed` with this effect.
    RecordAgentSwitch {
        session_id: String,
        marker: Value,
        #[serde(skip)]
        switch: super::switch_run::SwitchId,
    },
    /// Answer a browser consent ticket (`answerBrowserConsent`), then send
    /// `Event::AgentCommandDone` with the result (`ok`, `stale`,
    /// `too_early` or `refused`), or `AgentCommandFailed`.
    AnswerBrowserConsent {
        request_id: String,
        option_id: String,
        agent_id: String,
        /// The ticket, put back when the answer is refused.
        #[serde(skip)]
        ticket: Value,
    },
    /// Show the session's agent browser as stopped, or running again.
    SetBrowserStopped { session_id: String, stopped: bool },
    /// Delete this key from the app's persisted records.
    DeletePersisted { key: String },
    /// Point the chat tab of `from` at `to`, in the pane that shows it.
    RemapChatTab { from: String, to: String },
    /// Merge this patch into the config's saved composer picks.
    PersistComposerOptions { config_id: String, patch: Value },
    /// Reload the chat index from the desktop's history store, then send
    /// what it read as `applySessionIndexSnapshot`. An import's reload
    /// (`import` set) is answered instead with `Event::SessionIndexReloaded`
    /// and this effect, or `Event::SessionIndexReloadFailed`.
    RefreshSessionIndex {
        #[serde(skip_serializing)]
        import: Option<ImportId>,
    },
    /// Read the user's saved picks for the config, then send
    /// `Event::ComposerOptionsRead` with this effect and the record.
    ReadComposerOptions {
        config_id: String,
        #[serde(skip_serializing)]
        run: RunId,
    },
    /// Start an agent process for the config; then `Event::AgentCommandDone`
    /// with the spawn reply, or `AgentCommandFailed`.
    SpawnAgent {
        config: Value,
        #[serde(skip_serializing_if = "Option::is_none")]
        project_id: Option<Value>,
        #[serde(skip_serializing_if = "Option::is_none")]
        session_id: Option<String>,
        /// The `ensureLiveAgent` waiting on this spawn.
        #[serde(skip_serializing)]
        ensure: Option<EnsureId>,
    },
    /// Stop the agent process; then `AgentCommandDone` or `AgentCommandFailed`.
    KillAgent {
        agent_id: String,
        #[serde(skip_serializing)]
        by: Killer,
    },
    /// Send `authenticate`; then `AgentCommandDone` or `AgentCommandFailed`.
    Authenticate {
        agent_id: String,
        method_id: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        input: Option<Value>,
        #[serde(skip_serializing)]
        flight: FlightId,
        /// Sent by `authenticateBeforeSession`, not by a click.
        #[serde(skip_serializing)]
        on_demand: Option<OnDemand>,
    },
    /// Sign the agent out; then `AgentCommandDone` or `AgentCommandFailed`.
    Logout { agent_id: String },
    /// Answer the agent's own sign-in prompt; then `AgentCommandDone` or
    /// `AgentCommandFailed`.
    RespondElicitation {
        agent_id: String,
        request_id: String,
        action: String,
    },
    /// Save the remembered auth method per config.
    PersistAuthMethods { methods: BTreeMap<String, String> },
    /// Show a toast; `level` is `error`, `warning` or `success`.
    Toast {
        level: String,
        message: String,
        /// The line under the message (`toast`'s `description`), when the toast has one.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        detail: Option<String>,
    },
    /// Ask the browser policy views to re-read: a hint may have been lost.
    RequestBrowserPolicyResync,
    /// Hand a `browser_policy_changed` hint to the policy views.
    PublishBrowserPolicyChange { payload: Value },
    /// Ask the Computer Use policy views to re-read: a hint may have been lost.
    RequestComuPolicyResync,
    /// Hand a `comu_policy_changed` hint to the policy views.
    PublishComuPolicyChange { payload: Value },
    /// Ask the automation views to re-read: a change may have been lost.
    RequestAutomationResync,
    /// Hand an `automation_changed` hint to the automation views.
    PublishAutomationChange { payload: Value },
    /// The session's agent drives this browser tab: its Stop stops the tab.
    TrackAgentTab { tab_id: String, session_id: String },
    /// No session drives this browser tab any more.
    UntrackAgentTab { tab_id: String },
    /// Open the agent's browser tab in the workspace (desktop only).
    /// `project_id` is the event's project. `None` means the app uses the project on screen.
    OpenAgentBrowserTab {
        tab_id: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        url: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        project_id: Option<String>,
    },
    /// Close the agent's browser tab and its browser session (desktop only).
    CloseAgentBrowserTab { tab_id: String },
    /// End the agent's session; then `Event::SessionCommandDone` or
    /// `SessionCommandFailed`.
    CloseAgentSession {
        agent_id: String,
        session_id: String,
    },
    /// Delete the files the app staged for the session (pasted images), except
    /// the ones a prompt that still waits links (`queued`, as `file://` URIs).
    /// `deleted` when the chat itself is gone, not only closed.
    DeleteSessionTempFiles {
        session_id: String,
        #[serde(default, skip_serializing)]
        deleted: bool,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        queued: Vec<String>,
    },
    /// Send the user's answer to a prompt; hand a refusal back as
    /// `Event::AnswerFailed`.
    Answer(Answer),
    /// Ask the agent to delete its own session (`session/delete`); then
    /// `SessionCommandDone` or `SessionCommandFailed`.
    DeleteAgentSession {
        agent_id: String,
        session_id: String,
    },
    /// Delete the session's durable history and index row; then
    /// `SessionCommandDone` or `SessionCommandFailed`.
    DeleteSessionPayload { session_id: String },
    /// Read the MCP registry, then send `Event::McpCommandDone` with the
    /// list as the app normalized it, or `McpCommandFailed`.
    LoadMcpServers {
        #[serde(skip_serializing)]
        reload: bool,
    },
    /// Write the MCP registry; then `McpCommandDone` or `McpCommandFailed`.
    SaveMcpServers { servers: Vec<Object> },
    /// Watch the shared MCP registry key; send each change as
    /// `Event::McpSharedChanged`.
    WatchSharedMcpServers,
    /// Probe the server's config; then `McpCommandDone` with the probe
    /// result, or `McpCommandFailed`.
    ProbeMcpServer {
        config: Object,
        #[serde(skip_serializing)]
        server: Object,
        #[serde(skip_serializing)]
        deletions: u64,
    },
    /// Run an OAuth sign-in; send `Event::McpOAuthAuthUrl` once a web flow
    /// knows its link, then `McpCommandDone` once the token is stored, or
    /// `McpCommandFailed`.
    StartMcpOAuth {
        project_id: String,
        url: String,
        #[serde(skip_serializing)]
        server_id: String,
        #[serde(skip_serializing)]
        server_name: String,
        #[serde(skip_serializing)]
        flow: u64,
        #[serde(skip_serializing)]
        deletions: u64,
    },
    /// Stop the running OAuth sign-in for this URL; the model already ended
    /// it, so no answer is needed.
    AbortMcpOAuth { url: String },
    /// Hand the pasted OAuth callback to the host; then `McpCommandDone`
    /// or `McpCommandFailed` with the `McpOAuthError` code.
    CompleteMcpOAuth {
        project_id: String,
        callback_url: String,
        #[serde(skip_serializing)]
        server_id: String,
        #[serde(skip_serializing)]
        server_name: String,
        #[serde(skip_serializing)]
        server_url: String,
    },
    /// Whether a token is stored for the URL; then `McpCommandDone` with
    /// the answer, or `McpCommandFailed`.
    HasMcpOAuthToken {
        project_id: String,
        url: String,
        #[serde(skip_serializing)]
        check: TokenCheck,
    },
    /// Delete the stored token; then `McpCommandDone` or `McpCommandFailed`.
    DisconnectMcpOAuth {
        project_id: String,
        url: String,
        #[serde(skip_serializing)]
        server_id: String,
        #[serde(skip_serializing)]
        server_name: String,
        #[serde(skip_serializing)]
        deletions: u64,
    },
    /// Answer the agent's MCP install request; then `McpCommandDone` or
    /// `McpCommandFailed`.
    AnswerMcpInstall {
        request: Value,
        #[serde(skip_serializing)]
        decision: String,
    },
    /// Read the session's durable payload (the cache, else the history
    /// store), then send `Event::SessionPayloadRead` with this effect and
    /// the payload, `None` when the session has none, or the error.
    ReadSessionPayload {
        session_id: String,
        #[serde(skip_serializing)]
        read: PayloadRead,
    },
    /// Read which agents run on the host and which chats each one has, then send
    /// `Event::AgentCommandDone` with the list, or `AgentCommandFailed`.
    ListHostAgents {
        #[serde(skip_serializing)]
        open: super::history::OpenId,
    },
    /// Read the agent configs again, send them with `Event::AgentConfigsChanged`, then
    /// `Event::AgentConfigsRead` with `open`, also when the read failed.
    ReadAgentConfigs {
        open: super::history::OpenId,
    },
    /// Read the session's payload again from the host
    /// (`reloadSessionPayloadFromHost`), then send `Event::SessionPayloadRead`
    /// with this effect and the payload, `None` when the host has none, or
    /// the error.
    ReloadSessionPayload {
        session_id: String,
        #[serde(skip_serializing)]
        read: Reload,
    },
    /// Send `session/new`; then `AgentCommandDone` with the new session
    /// (`lookup` set when a resend was answered from the host's records),
    /// or `AgentCommandFailed`.
    NewSession {
        agent_id: String,
        cwd: String,
        mcp_servers: Vec<Value>,
        ephemeral: bool,
        promotable: bool,
        #[serde(skip_serializing_if = "Option::is_none")]
        project_id: Option<String>,
        #[serde(skip_serializing_if = "Option::is_none")]
        worktree_path: Option<String>,
        #[serde(skip_serializing_if = "Option::is_none")]
        worktree_branch: Option<String>,
        /// `quick` for a quick chat.
        #[serde(skip_serializing_if = "Option::is_none")]
        session_kind: Option<String>,
        additional_directories: Vec<Value>,
        #[serde(skip_serializing)]
        create: CreateId,
        #[serde(skip_serializing)]
        retried: bool,
    },
    /// Send `session/load` to bring the chat's session back on the agent,
    /// which replays it; then `AgentCommandDone` with the agent's controls,
    /// or `AgentCommandFailed`.
    LoadSession {
        agent_id: String,
        session_id: String,
        cwd: String,
        additional_directories: Vec<Value>,
        mcp_servers: Vec<Value>,
        #[serde(skip_serializing)]
        open: OpenId,
        #[serde(skip_serializing)]
        retried: bool,
    },
    /// Send `session/resume`, which brings the session back without a
    /// replay; answered as `LoadSession` is.
    ResumeSession {
        agent_id: String,
        session_id: String,
        cwd: String,
        additional_directories: Vec<Value>,
        mcp_servers: Vec<Value>,
        #[serde(skip_serializing)]
        open: OpenId,
        #[serde(skip_serializing)]
        retried: bool,
    },
    /// Send `Event::OneShotTimerDue` with this effect after `delay_ms`: the
    /// run's overall time, or its session's dispose time (`cleanup`).
    StartOneShotTimer {
        delay_ms: f64,
        #[serde(skip_serializing)]
        oneshot: OneShotId,
        #[serde(skip_serializing)]
        cleanup: bool,
    },
    /// Dispose a one-shot's temporary session; then `AgentCommandDone` or
    /// `AgentCommandFailed`.
    DisposeEphemeralSession {
        agent_id: String,
        session_id: String,
        #[serde(skip_serializing)]
        by: Disposer,
    },
    /// Make a claimed warm session durable (`promote_session`); then
    /// `AgentCommandDone` or `AgentCommandFailed`.
    PromoteSession {
        agent_id: String,
        session_id: String,
    },
    /// Send `Event::ReplayEnd` with this effect once the events already
    /// queued have been applied, so replayed chunks racing the reply still
    /// land in the replay window.
    EndReplay {
        session_id: String,
        #[serde(skip_serializing)]
        generation: u64,
    },
    /// Send `session/list` for one page of the agent's sessions in `cwd`;
    /// then `AgentCommandDone` with the page, or `AgentCommandFailed`.
    ListSessions {
        agent_id: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        cwd: Option<String>,
        #[serde(skip_serializing_if = "Option::is_none")]
        cursor: Option<String>,
        #[serde(skip_serializing_if = "Option::is_none")]
        project_id: Option<String>,
        /// The listing the page belongs to.
        #[serde(skip_serializing)]
        list: SessionList,
        #[serde(skip_serializing)]
        retried: bool,
    },
    /// Load one of the agent's own sessions into the chat history; then
    /// `AgentCommandDone`, or `AgentCommandFailed` (code `duplicate` when
    /// the history has it).
    ImportAgentSession {
        agent_id: String,
        session_id: String,
        cwd: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        title: Option<Value>,
        /// Unix ms.
        #[serde(skip_serializing_if = "Option::is_none")]
        updated_at: Option<i64>,
        #[serde(skip_serializing_if = "Option::is_none")]
        project_id: Option<String>,
        #[serde(skip_serializing)]
        import: ImportId,
        #[serde(skip_serializing)]
        retried: bool,
    },
    /// Send `fork_session`; then `AgentCommandDone` or `AgentCommandFailed`.
    ForkSession {
        agent_id: String,
        session_id: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        after_turn: Option<String>,
        #[serde(skip_serializing)]
        fork: u64,
    },
    /// The chat `from` was forked into `session_id`, which opens now.
    ChatForked {
        from: String,
        session_id: String,
        session: Value,
        own_account: bool,
    },
    /// The import `request` finished its `done`-th session with `outcome`.
    ImportProgress {
        #[serde(skip_serializing)]
        request: RequestId,
        done: usize,
        outcome: Value,
    },
    /// The user's action `request` answered `value`.
    ActionResolved {
        #[serde(skip_serializing)]
        request: RequestId,
        value: Value,
    },
    /// Whether the host stores a Factory API key; then
    /// `Event::FactoryKeyStatus` with this effect and the answer, or false
    /// with `failed` when it could not be read.
    ReadFactoryKeyStatus {
        #[serde(skip_serializing)]
        retry: AuthRetryId,
    },
    /// Send `Event::ReadvertiseWaitOver` with `run` after `delay_ms`, unless
    /// the agent re-advertised the session's options first.
    WaitForReadvertisedOptions {
        session_id: String,
        delay_ms: f64,
        #[serde(skip_serializing)]
        run: RunId,
    },
}

impl Effect {
    pub(crate) fn warn(source: &str, message: String) -> Self {
        Self::Log {
            level: Level::Warn,
            source: source.to_owned(),
            message,
        }
    }

    /// A set command sent again after an authenticate on demand.
    pub(crate) fn retried(&self) -> bool {
        matches!(
            self,
            Self::SetMode { retried: true, .. }
                | Self::SetModel { retried: true, .. }
                | Self::SetConfigOption { retried: true, .. }
                | Self::ListSessions { retried: true, .. }
                | Self::ImportAgentSession { retried: true, .. }
                | Self::NewSession { retried: true, .. }
                | Self::LoadSession { retried: true, .. }
                | Self::ResumeSession { retried: true, .. }
        )
    }

    /// The restore a set command belongs to.
    pub(crate) fn run(&self) -> Option<RunId> {
        match self {
            Self::SetMode { run, .. }
            | Self::SetModel { run, .. }
            | Self::SetConfigOption { run, .. } => *run,
            _ => None,
        }
    }

    pub(crate) fn error(source: &str, message: String) -> Self {
        Self::Log {
            level: Level::Error,
            source: source.to_owned(),
            message,
        }
    }

    /// The user's action failed with this error message; shown the way
    /// `String(error)` prints an `Error`.
    pub(crate) fn rejected(message: impl std::fmt::Display) -> Self {
        Self::ActionRejected {
            message: format!("Error: {message}"),
            request: None,
        }
    }

    /// The same refusal, named for the action `request` that met it, so its caller
    /// can tell its own failure from another action's.
    pub(crate) fn for_request(self, request: RequestId) -> Self {
        match self {
            Self::ActionRejected { message, .. } => Self::ActionRejected { message, request: Some(request) },
            other => other,
        }
    }

    /// The user's action failed with this host error, shown the way
    /// `String(error)` prints it.
    pub(crate) fn rejected_by(error: &HostError) -> Self {
        Self::ActionRejected {
            message: error_text(error),
            request: None,
        }
    }

    pub(crate) fn info(source: &str, message: String) -> Self {
        Self::Log {
            level: Level::Info,
            source: source.to_owned(),
            message,
        }
    }
}

/// `String(error)` of a host error: an `AcpTransportError` when the host sent
/// a code, a model-made error by its class, else an `Error`.
pub(crate) fn error_text(error: &HostError) -> String {
    let name = match (error.name, &error.code) {
        (Some(name), _) => name,
        (None, Some(_)) => "AcpTransportError",
        (None, None) => "Error",
    };
    format!("{name}: {}", error.message)
}
