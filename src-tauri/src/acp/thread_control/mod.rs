//! Host-side control of chats ("threads") for callers outside any chat: the
//! external Troupe MCP endpoint lets another AI app list projects and agents,
//! start a persisted chat, send it messages, stop a turn, and watch its
//! status and replies. Every chat started here is an ordinary persisted chat:
//! it shows up live on every surface and a person can take it over.
//!
//! Unlike worker chats (`acp::worker_chats`), there is no parent chat to copy
//! a launch from, so the agent comes from the saved agent configs (the
//! orchestrator's launchable agents) and the session gets the host's enabled
//! MCP servers, as a chat started from the composer does.

use std::collections::HashSet;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, OnceLock, Weak};
use std::time::Duration;

use parking_lot::Mutex;
use serde::Serialize;

use crate::acp::chat_turn::{
    is_busy, live_owner, open_host_chat, owner_for_send, start_text_turn, OpenChatError, OpenedChat,
};
use crate::acp::claude_agent::LaunchChat;
use crate::acp::config::{AgentConfig, AgentId, SessionId};
use crate::acp::host_mcp::chat_reader::{self, ReadChatError};
use crate::acp::manager::SessionCreationContext;
use crate::acp::session_persistence::{SessionIndexEntry, SessionKind};
use crate::acp::{AcpManager, SpawnScope};
use crate::logging::redact_session_id;
use crate::web::project_registry::ProjectRegistry;
use crate::web::prompt_turn::PromptTurnError;
use crate::web::WsRelaySink;

/// Chats started through this service that may be answering at once.
pub const MAX_RUNNING_THREADS: usize = 8;
/// Threads one listing returns at most.
pub const MAX_LISTED_THREADS: usize = 50;
/// The longest a status read waits for a working thread to settle.
pub const MAX_STATUS_WAIT: Duration = Duration::from_secs(25);
/// Characters of the last reply a status read carries.
pub const REPLY_SUMMARY_CHARS: usize = 600;
const STATUS_POLL: Duration = Duration::from_millis(500);

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectInfo {
    pub project_id: String,
    pub name: String,
    pub path: Option<String>,
    pub is_default: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentInfo {
    /// The key `start` takes.
    pub agent_id: String,
    pub name: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ThreadStatus {
    /// Answering a message.
    Working,
    /// Waiting for a person to answer a permission request or a question.
    NeedsYou,
    /// Waiting for a message.
    Idle,
    /// No live agent holds it; a person can reopen it in Troupe.
    Stopped,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ThreadSummary {
    pub thread_id: String,
    pub project_id: Option<String>,
    pub title: Option<String>,
    pub status: ThreadStatus,
    pub last_activity_at: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ThreadReport {
    pub thread_id: String,
    pub title: Option<String>,
    pub status: ThreadStatus,
    /// The start of the newest reply, at most [`REPLY_SUMMARY_CHARS`].
    #[serde(skip_serializing_if = "Option::is_none")]
    pub last_reply: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ThreadPage {
    pub thread_id: String,
    pub text: String,
    pub returned: usize,
    pub total: usize,
}

/// A permission request waiting for an answer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Approval {
    pub request_id: String,
    /// What the agent wants to do, e.g. `Run bun test`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    pub options: Vec<ApprovalOption>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ApprovalOption {
    pub option_id: String,
    pub name: String,
    /// `allow_once`, `allow_always`, `reject_once` or `reject_always`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub kind: Option<String>,
}

#[derive(Debug, Clone)]
pub struct StartThread {
    pub project_id: String,
    /// A key from [`ThreadControl::list_agents`]; `None` uses the agent of the
    /// project's newest chat that ran a saved agent config (chats on an agent
    /// found on the machine but never saved are skipped).
    pub agent_id: Option<String>,
    pub prompt: String,
    pub title: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StartedThread {
    pub thread_id: String,
    pub agent_id: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ThreadControlError {
    Unavailable,
    UnknownProject(String),
    ProjectBusy(String),
    NoAgent(String),
    UnknownAgent(String),
    EmptyPrompt,
    TooManyRunning,
    UnknownThread(String),
    Busy(String),
    Stopped(String),
    ReopenFailed(String, String),
    UnknownApproval(String),
    ApprovalOption(String),
    AnswerInTroupe(String),
    /// The chat is a crew member's home chat and the member or the crew is
    /// paused, so the host starts no turn on it.
    Paused(crate::crew::PausedTurn),
    Failed(String),
}

impl ThreadControlError {
    /// Stable tag safe to log.
    #[must_use]
    pub fn code(&self) -> &'static str {
        match self {
            Self::Unavailable => "unavailable",
            Self::UnknownProject(_) => "unknown_project",
            Self::ProjectBusy(_) => "project_busy",
            Self::NoAgent(_) => "no_agent",
            Self::UnknownAgent(_) => "unknown_agent",
            Self::EmptyPrompt => "empty_prompt",
            Self::TooManyRunning => "too_many_running",
            Self::UnknownThread(_) => "unknown_thread",
            Self::Busy(_) => "busy",
            Self::Stopped(_) => "stopped",
            Self::ReopenFailed(..) => "reopen_failed",
            Self::UnknownApproval(_) => "unknown_approval",
            Self::ApprovalOption(_) => "invalid_option",
            Self::AnswerInTroupe(_) => "answer_in_troupe",
            Self::Paused(_) => crate::crew::PausedTurn::CODE,
            Self::Failed(_) => "failed",
        }
    }

    /// What the calling AI reads: what did not happen, then the next step.
    #[must_use]
    pub fn message(&self) -> String {
        match self {
            Self::Unavailable => "Chats are not available on this Troupe host.".to_string(),
            Self::UnknownProject(id) => format!(
                "No project with ID {id}. Call list_projects and pass one of its projectId values."
            ),
            Self::ProjectBusy(id) => format!(
                "Project {id} is being removed or archived, so it takes no new chats."
            ),
            Self::NoAgent(id) => format!(
                "Project {id} has no chat to copy an agent from. Call list_agents and pass an agentId."
            ),
            Self::UnknownAgent(id) => format!(
                "No agent with ID {id}. Call list_agents and pass one of its agentId values."
            ),
            Self::EmptyPrompt => "The message is empty. Pass the text to send.".to_string(),
            Self::TooManyRunning => format!(
                "{MAX_RUNNING_THREADS} chats started this way are already working. Wait for one \
                 to finish (check it with get_thread_status), then start the next."
            ),
            Self::UnknownThread(id) => format!(
                "No chat with ID {id}. Call list_threads to find it."
            ),
            Self::Busy(id) => format!(
                "Chat {id} is still answering its last message, so the new one was not sent. \
                 Wait with get_thread_status, then send again."
            ),
            Self::Stopped(id) => format!(
                "Chat {id} is not running: its agent stopped. Ask the user to reopen it in \
                 Troupe, or start a new chat."
            ),
            Self::UnknownApproval(id) => format!(
                "Request {id} is not waiting for an answer: it was answered or it ended. \
                 Call list_pending_approvals for the current ones."
            ),
            Self::ApprovalOption(id) => format!(
                "Option {id} is not one of the request's options. Pass an optionId from \
                 list_pending_approvals."
            ),
            Self::AnswerInTroupe(id) => format!(
                "Request {id} is answered only in Troupe itself. Ask the user to answer it there."
            ),
            Self::ReopenFailed(id, reason) => format!("Chat {id} could not reopen: {reason}"),
            Self::Paused(paused) => format!(
                "The message was not sent: {paused}. Ask the user to resume it in Troupe, \
                 then send again."
            ),
            Self::Failed(reason) => reason.clone(),
        }
    }
}

/// The host's thread control service.
pub struct ThreadControl {
    acp: Weak<AcpManager>,
    relay: Arc<WsRelaySink>,
    runtime: tokio::runtime::Handle,
    /// Chats started here, for the running cap. A chat that stopped leaves.
    started: Mutex<HashSet<SessionId>>,
    /// Every chat started here, kept when it stops: a follow-up to it takes
    /// a place under the running cap even while it is live.
    origin: Mutex<HashSet<SessionId>>,
    /// Starts past the cap check that have not recorded their chat yet, so
    /// concurrent starts cannot all pass the cap.
    starting: Arc<AtomicUsize>,
    /// Test seam; the installed registry otherwise.
    registry: OnceLock<Arc<ProjectRegistry>>,
    /// Test seam; the orchestrator's launchable agents otherwise.
    agent_configs: OnceLock<AgentConfigs>,
}

/// Resolves an agent key to its launch config.
type AgentConfigs = Arc<dyn Fn(&str) -> Option<AgentConfig> + Send + Sync>;

static INSTALLED: OnceLock<Arc<ThreadControl>> = OnceLock::new();

/// Install the service. Both binaries call this where they build the
/// `AcpManager`, next to worker chats.
pub fn install(
    acp: &Arc<AcpManager>,
    relay: &Arc<WsRelaySink>,
    runtime: &tokio::runtime::Handle,
) -> Arc<ThreadControl> {
    let control = Arc::new(ThreadControl::new(acp, relay, runtime));
    if INSTALLED.set(Arc::clone(&control)).is_err() {
        log::warn!("[thread-control] a service was already installed");
    }
    control
}

/// The host's service, when the binary installed one.
pub fn installed() -> Option<Arc<ThreadControl>> {
    INSTALLED.get().cloned()
}

impl ThreadControl {
    fn new(
        acp: &Arc<AcpManager>,
        relay: &Arc<WsRelaySink>,
        runtime: &tokio::runtime::Handle,
    ) -> Self {
        Self {
            acp: Arc::downgrade(acp),
            relay: Arc::clone(relay),
            runtime: runtime.clone(),
            started: Mutex::new(HashSet::new()),
            origin: Mutex::new(HashSet::new()),
            starting: Arc::new(AtomicUsize::new(0)),
            registry: OnceLock::new(),
            agent_configs: OnceLock::new(),
        }
    }

    /// A service that is not the installed one, for tests.
    #[cfg(test)]
    pub(crate) fn for_test(
        acp: &Arc<AcpManager>,
        relay: &Arc<WsRelaySink>,
        runtime: &tokio::runtime::Handle,
    ) -> Arc<Self> {
        Arc::new(Self::new(acp, relay, runtime))
    }

    #[cfg(test)]
    pub(crate) fn set_registry_for_test(&self, registry: Arc<ProjectRegistry>) {
        let _ = self.registry.set(registry);
    }

    #[cfg(test)]
    pub(crate) fn set_agent_configs_for_test(&self, configs: AgentConfigs) {
        let _ = self.agent_configs.set(configs);
    }

    fn agent_config(&self, agent: &str, project_id: &str) -> Option<AgentConfig> {
        match self.agent_configs.get() {
            Some(configs) => configs(agent),
            None => crate::acp::orchestrator::installed()?.launch_config_in(agent, project_id),
        }
    }

    fn registry(&self) -> Option<Arc<ProjectRegistry>> {
        self.registry
            .get()
            .cloned()
            .or_else(crate::web::project_registry::installed)
    }

    fn acp(&self) -> Result<Arc<AcpManager>, ThreadControlError> {
        self.acp.upgrade().ok_or(ThreadControlError::Unavailable)
    }

    /// Run `work` on the host runtime, so callers on another runtime (the MCP
    /// listener) never drive host futures on their own threads.
    async fn on_host<T, F>(&self, what: &str, work: F) -> Result<T, ThreadControlError>
    where
        T: Send + 'static,
        F: std::future::Future<Output = Result<T, ThreadControlError>> + Send + 'static,
    {
        self.runtime
            .spawn(work)
            .await
            .map_err(|_| ThreadControlError::Failed(format!("{what} stopped unexpectedly")))?
    }

    /// The projects, archived ones left out.
    pub fn list_projects(&self) -> Vec<ProjectInfo> {
        let Some(registry) = self.registry() else {
            return Vec::new();
        };
        registry
            .snapshot()
            .projects
            .into_iter()
            .filter(|project| !project.is_archived)
            .map(|project| ProjectInfo {
                project_id: project.id,
                name: project.name,
                path: project.path,
                is_default: project.is_default,
            })
            .collect()
    }

    /// The agents a chat can start with.
    pub fn list_agents(&self) -> Vec<AgentInfo> {
        let Some(engine) = crate::acp::orchestrator::installed() else {
            return Vec::new();
        };
        engine
            .launchable()
            .agents()
            .iter()
            .map(|agent| AgentInfo {
                agent_id: agent.key.clone(),
                name: agent.name.clone(),
            })
            .collect()
    }

    /// The newest chats, of `project_id` when given, newest first.
    pub async fn list_threads(
        self: &Arc<Self>,
        project_id: Option<String>,
        limit: Option<usize>,
    ) -> Result<Vec<ThreadSummary>, ThreadControlError> {
        let this = Arc::clone(self);
        self.on_host("listing the chats", async move {
            let acp = this.acp()?;
            let persistence = acp.persistence().ok_or(ThreadControlError::Unavailable)?;
            let entries = listable(
                persistence.list_sessions(),
                project_id.as_deref(),
                limit.unwrap_or(20).clamp(1, MAX_LISTED_THREADS),
            );
            let mut threads = Vec::with_capacity(entries.len());
            for entry in entries {
                let status = this
                    .status_of(&acp, &SessionId(entry.session_id.clone()))
                    .await;
                threads.push(ThreadSummary {
                    thread_id: entry.session_id,
                    project_id: entry.project_id,
                    title: entry.title,
                    status,
                    last_activity_at: entry.last_activity_at,
                });
            }
            Ok(threads)
        })
        .await
    }

    /// Start a chat in `request.project_id` and send it its first message.
    pub async fn start(
        self: &Arc<Self>,
        request: StartThread,
    ) -> Result<StartedThread, ThreadControlError> {
        let this = Arc::clone(self);
        self.on_host("starting the chat", async move {
            this.start_here(request).await
        })
        .await
    }

    /// Send `text` to the chat `thread_id`.
    pub async fn send(
        self: &Arc<Self>,
        thread_id: String,
        text: String,
    ) -> Result<(), ThreadControlError> {
        let this = Arc::clone(self);
        self.on_host("sending the message", async move {
            if text.trim().is_empty() {
                return Err(ThreadControlError::EmptyPrompt);
            }
            let acp = this.acp()?;
            let chat = this.known_thread(&acp, &thread_id)?;
            if crate::crew::is_place_chat(&chat.0) {
                return Err(ThreadControlError::Failed(
                    crate::crew::ONLY_THE_HOST_WRITES.to_string(),
                ));
            }
            // A chat still answering says so first, rather than the cap.
            let live = live_owner(&acp, &chat).await;
            if let Some(agent) = &live {
                if acp
                    .is_turn_active(agent, chat.clone())
                    .await
                    .unwrap_or(false)
                {
                    return Err(ThreadControlError::Busy(thread_id.clone()));
                }
            }
            // A follow-up starts a turn, so a chat started here takes a place
            // under the same cap as a new chat. Every stopped chat this
            // service reopens takes one too: it starts an agent, and which
            // chats were started here is not known after a host restart.
            let counted = this.origin.lock().contains(&chat) || live.is_none();
            let _slot = if counted {
                Some(this.reserve_running(&acp).await?)
            } else {
                None
            };
            let agent = owner_for_send(&acp, &chat).await.map_err(|reason| {
                ThreadControlError::ReopenFailed(thread_id.clone(), reason.to_string())
            })?;
            if counted {
                // It counts while it runs; a stopped chat left the count.
                this.started.lock().insert(chat.clone());
            }
            this.prompt(&acp, &agent, &chat, text).await?;
            log::info!(
                "[thread-control] sent a message to chat {}",
                redact_session_id(&thread_id)
            );
            Ok(())
        })
        .await
    }

    /// Stop the turn `thread_id` is answering. A chat that is not answering
    /// is left as it is.
    pub async fn cancel(self: &Arc<Self>, thread_id: String) -> Result<(), ThreadControlError> {
        let this = Arc::clone(self);
        self.on_host("stopping the turn", async move {
            let acp = this.acp()?;
            let chat = this.known_thread(&acp, &thread_id)?;
            let agent = live_owner(&acp, &chat)
                .await
                .ok_or_else(|| ThreadControlError::Stopped(thread_id.clone()))?;
            acp.cancel_prompt(&agent, chat).await.map_err(|error| {
                log::warn!(
                    "[thread-control] stopping the turn of chat {} failed",
                    redact_session_id(&thread_id)
                );
                ThreadControlError::Failed(format!("The turn was not stopped: {error}"))
            })?;
            log::info!(
                "[thread-control] stopped the turn of chat {}",
                redact_session_id(&thread_id)
            );
            Ok(())
        })
        .await
    }

    /// The status of `thread_id` and the start of its newest reply. With
    /// `wait`, a working chat is watched until it settles or `wait` (at most
    /// [`MAX_STATUS_WAIT`]) passes.
    pub async fn status(
        self: &Arc<Self>,
        thread_id: String,
        wait: Option<Duration>,
    ) -> Result<ThreadReport, ThreadControlError> {
        let this = Arc::clone(self);
        self.on_host("reading the chat", async move {
            let acp = this.acp()?;
            let chat = this.known_thread(&acp, &thread_id)?;
            let persistence = acp.persistence().ok_or(ThreadControlError::Unavailable)?;
            let deadline =
                tokio::time::Instant::now() + wait.unwrap_or_default().min(MAX_STATUS_WAIT);
            let mut status = this.status_of(&acp, &chat).await;
            while status == ThreadStatus::Working && tokio::time::Instant::now() < deadline {
                tokio::time::sleep(STATUS_POLL).await;
                status = this.status_of(&acp, &chat).await;
            }
            let title = persistence.metadata(&thread_id).ok().and_then(|m| m.title);
            let last_reply = match chat_reader::last_reply(&persistence, &thread_id).await {
                Ok(reply) => reply.map(|reply| summarize(&reply, REPLY_SUMMARY_CHARS)),
                Err(ReadChatError::NotFound) => {
                    return Err(ThreadControlError::UnknownThread(thread_id.clone()))
                }
                Err(ReadChatError::Failed(error)) => {
                    log::warn!(
                        "[thread-control] the last reply of chat {} is unreadable: {error}",
                        redact_session_id(&thread_id)
                    );
                    None
                }
            };
            Ok(ThreadReport {
                thread_id,
                title,
                status,
                last_reply,
            })
        })
        .await
    }

    /// One page of `thread_id`'s transcript.
    pub async fn read(
        self: &Arc<Self>,
        thread_id: String,
        offset: Option<u32>,
        limit: Option<u32>,
    ) -> Result<ThreadPage, ThreadControlError> {
        let this = Arc::clone(self);
        self.on_host("reading the chat", async move {
            let acp = this.acp()?;
            let persistence = acp.persistence().ok_or(ThreadControlError::Unavailable)?;
            match chat_reader::read_page(&persistence, &thread_id, offset, limit).await {
                Ok(read) => Ok(ThreadPage {
                    thread_id,
                    text: read.page.text,
                    returned: read.page.returned,
                    total: read.total,
                }),
                Err(ReadChatError::NotFound) => Err(ThreadControlError::UnknownThread(thread_id)),
                Err(ReadChatError::Failed(error)) => {
                    log::warn!(
                        "[thread-control] chat {} is unreadable: {error}",
                        redact_session_id(&thread_id)
                    );
                    Err(ThreadControlError::Failed(
                        "The chat's history could not be read.".to_string(),
                    ))
                }
            }
        })
        .await
    }

    /// The permission requests `thread_id` waits on, the one shown first.
    pub fn pending_approvals(&self, thread_id: &str) -> Result<Vec<Approval>, ThreadControlError> {
        let acp = self.acp()?;
        self.known_thread(&acp, thread_id)?;
        let Some(rendezvous) = self.relay.rendezvous() else {
            return Ok(Vec::new());
        };
        Ok(rendezvous
            .pending_requests(thread_id)
            .iter()
            .filter_map(approval_from_request)
            .collect())
    }

    /// Answer the permission request `request_id` with `option_id`.
    pub async fn respond_approval(
        self: &Arc<Self>,
        request_id: String,
        option_id: String,
    ) -> Result<(), ThreadControlError> {
        self.respond_approval_by(request_id, option_id, None).await
    }

    /// Answer the permission request `request_id` with `option_id`, recording
    /// who answered it (e.g. the connected MCP client's name) and notifying
    /// subscribed surfaces + chat activity watchers live.
    pub async fn respond_approval_by(
        self: &Arc<Self>,
        request_id: String,
        option_id: String,
        answered_by: Option<String>,
    ) -> Result<(), ThreadControlError> {
        use crate::web::permissions::{PermissionRendezvous, RespondError};
        let this = Arc::clone(self);
        self.on_host("answering the request", async move {
            let rendezvous = this
                .relay
                .rendezvous()
                .ok_or(ThreadControlError::Unavailable)?;
            if PermissionRendezvous::is_host_ticket(&request_id) {
                return Err(ThreadControlError::AnswerInTroupe(request_id));
            }
            match rendezvous
                .try_respond_as(
                    mcp_client_id(),
                    &request_id,
                    Some(&option_id),
                    answered_by.clone(),
                )
                .await
            {
                Ok((agent_id, session_id)) => {
                    this.relay.notify_permission_resolved(
                        &agent_id,
                        &session_id,
                        &request_id,
                        answered_by,
                    );
                    this.relay.refresh_pending_chat_activity();
                    log::info!("[thread-control] answered a permission request");
                    Ok(())
                }
                Err(RespondError::InvalidOption) => {
                    Err(ThreadControlError::ApprovalOption(option_id))
                }
                Err(RespondError::Unseen(_)) => Err(ThreadControlError::AnswerInTroupe(request_id)),
                Err(error) => {
                    log::info!("[thread-control] a permission answer was refused ({error:?})");
                    Err(ThreadControlError::UnknownApproval(request_id))
                }
            }
        })
        .await
    }

    fn known_thread(
        &self,
        acp: &AcpManager,
        thread_id: &str,
    ) -> Result<SessionId, ThreadControlError> {
        let persistence = acp.persistence().ok_or(ThreadControlError::Unavailable)?;
        persistence
            .metadata(thread_id)
            .map(|_| SessionId(thread_id.to_string()))
            .map_err(|_| ThreadControlError::UnknownThread(thread_id.to_string()))
    }

    async fn status_of(&self, acp: &AcpManager, chat: &SessionId) -> ThreadStatus {
        let activity = self.relay.chat_activity().get(&chat.0);
        let owner = live_owner(acp, chat).await;
        let turn_active = match &owner {
            Some(agent) => acp
                .is_turn_active(agent, chat.clone())
                .await
                .unwrap_or(false),
            None => false,
        };
        derive_status(
            owner.is_some(),
            activity.busy || turn_active,
            activity.needs_you,
        )
    }

    async fn start_here(&self, request: StartThread) -> Result<StartedThread, ThreadControlError> {
        if request.prompt.trim().is_empty() {
            return Err(ThreadControlError::EmptyPrompt);
        }
        let acp = self.acp()?;
        let registry = self.registry().ok_or(ThreadControlError::Unavailable)?;
        let project_id = request.project_id.clone();
        let context = registry
            .switch_context(&project_id)
            .ok_or_else(|| ThreadControlError::UnknownProject(project_id.clone()))?;
        if registry.is_removing(&project_id) {
            return Err(ThreadControlError::ProjectBusy(project_id));
        }
        let persistence = acp.persistence().ok_or(ThreadControlError::Unavailable)?;
        let agent_key = match request.agent_id.clone() {
            Some(agent) => agent,
            None => default_agent(&persistence.list_sessions(), &project_id)
                .ok_or_else(|| ThreadControlError::NoAgent(project_id.clone()))?,
        };
        let config = self
            .agent_config(&agent_key, &project_id)
            .ok_or_else(|| ThreadControlError::UnknownAgent(agent_key.clone()))?;
        let agent_key = crate::acp::agent_aliases::resolved_id(agent_key, config.config_id.as_deref());
        let _starting = self.reserve_running(&acp).await?;
        // The project may have been archived or removed while this start
        // waited for its place: check it again before spawning.
        if registry.switch_context(&project_id).is_none() || registry.is_removing(&project_id) {
            return Err(ThreadControlError::ProjectBusy(project_id));
        }
        // switch_context only answers for an active project, so it was active
        // when this start was admitted: an archive from here on is caught
        // after the chat opens.
        let was_active = true;
        let OpenedChat { agent_id, created } = open_host_chat(
            &acp,
            config,
            SpawnScope {
                project_id: Some(project_id.clone()),
                chat: LaunchChat::None,
            },
            context.cwd.clone(),
            merge_servers(context.mcp_servers.clone(), host_mcp_servers(&project_id)),
            SessionCreationContext {
                project_id: Some(project_id.clone()),
                ..SessionCreationContext::default()
            },
            "thread-control",
        )
        .await
        .map_err(|error| {
            ThreadControlError::Failed(match error {
                OpenChatError::Spawn(error) => format!("The chat's agent did not start: {error}"),
                OpenChatError::Session(error) => format!("The new chat did not open: {error}"),
            })
        })?;
        let chat = created.session_id.clone();
        if registry.project_left_while_starting(&project_id, was_active) {
            log::warn!(
                "[thread-control] the project was removed while a chat started; stopping it"
            );
            acp.stop_project_sessions(&agent_id, std::slice::from_ref(&chat.0))
                .await;
            let _ = acp.kill(&agent_id).await;
            return Err(ThreadControlError::ProjectBusy(project_id));
        }
        self.started.lock().insert(chat.clone());
        self.origin.lock().insert(chat.clone());
        if let Some(title) = request.title.filter(|title| !title.trim().is_empty()) {
            if let Err(error) = crate::acp::manager::record_local_title(
                &persistence,
                acp.sinks(),
                agent_id.clone(),
                chat.0.clone(),
                title,
            )
            .await
            {
                log::warn!(
                    "[thread-control] the title of chat {} was not saved: {error}",
                    redact_session_id(&chat.0)
                );
            }
        }
        if let Err(error) = self.prompt(&acp, &agent_id, &chat, request.prompt).await {
            return Err(ThreadControlError::Failed(format!(
                "Chat {} started, but its first message was not sent ({}). Send it again with \
                 send_to_thread.",
                chat.0,
                error.message()
            )));
        }
        log::info!(
            "[thread-control] started chat {} on agent {agent_id}",
            redact_session_id(&chat.0)
        );
        Ok(StartedThread {
            thread_id: chat.0,
            agent_id: agent_key,
        })
    }

    /// Refuse a start while [`MAX_RUNNING_THREADS`] chats started here are
    /// answering or starting. Chats that stopped leave the count. The
    /// returned guard holds the start's place until it is dropped.
    async fn reserve_running(&self, acp: &AcpManager) -> Result<Starting, ThreadControlError> {
        // Hold this start's place before counting, so a start that finishes
        // while the statuses are read is in `started` or still in `starting`.
        let starting = self.starting.fetch_add(1, Ordering::SeqCst);
        let guard = Starting(Arc::clone(&self.starting));
        let started: Vec<SessionId> = self.started.lock().iter().cloned().collect();
        let mut running = 0;
        let mut gone = Vec::new();
        for chat in started {
            match self.status_of(acp, &chat).await {
                ThreadStatus::Stopped => gone.push(chat),
                ThreadStatus::Working | ThreadStatus::NeedsYou => running += 1,
                ThreadStatus::Idle => {}
            }
        }
        {
            let mut started = self.started.lock();
            for chat in gone {
                started.remove(&chat);
            }
        }
        if running + starting >= MAX_RUNNING_THREADS {
            log::info!(
                "[thread-control] refused a start: {running} chats are working and {starting} starting"
            );
            return Err(ThreadControlError::TooManyRunning);
        }
        Ok(guard)
    }

    async fn prompt(
        &self,
        acp: &Arc<AcpManager>,
        agent_id: &AgentId,
        chat: &SessionId,
        text: String,
    ) -> Result<(), ThreadControlError> {
        start_text_turn(
            acp,
            &self.relay,
            agent_id,
            chat,
            text,
            "mcp",
            "thread-control",
        )
        .await
        .map_err(|error| turn_refusal(chat, error))
    }
}

/// What a caller reads when `chat` did not take a turn.
fn turn_refusal(chat: &SessionId, error: PromptTurnError) -> ThreadControlError {
    if is_busy(&error) {
        return ThreadControlError::Busy(chat.0.clone());
    }
    match error {
        PromptTurnError::NotOwned => ThreadControlError::Stopped(chat.0.clone()),
        PromptTurnError::Failed(reason) => ThreadControlError::Failed(reason),
        PromptTurnError::Paused(paused) => ThreadControlError::Paused(paused),
        PromptTurnError::Ended(ended) => ThreadControlError::Failed(ended.to_string()),
        PromptTurnError::CannotAsk(refusal) => ThreadControlError::Failed(refusal.to_string()),
        error @ PromptTurnError::Stopped => ThreadControlError::Failed(error.into_message()),
        PromptTurnError::Busy { .. } => ThreadControlError::Busy(chat.0.clone()),
    }
}

/// The client id answers from Troupe MCP carry, so the rendezvous treats them
/// as one client.
fn mcp_client_id() -> crate::web::sink::ClientId {
    static ID: OnceLock<crate::web::sink::ClientId> = OnceLock::new();
    *ID.get_or_init(crate::web::sink::ClientId::new)
}

/// An approval from an `acp:permission_request` payload.
pub(crate) fn approval_from_request(request: &serde_json::Value) -> Option<Approval> {
    let request_id = request.get("requestId")?.as_str()?.to_string();
    let title = request
        .pointer("/toolCall/title")
        .and_then(serde_json::Value::as_str)
        .map(str::to_string);
    let options = request
        .get("options")
        .and_then(serde_json::Value::as_array)
        .map(|options| {
            options
                .iter()
                .filter_map(|option| {
                    Some(ApprovalOption {
                        option_id: option.get("optionId")?.as_str()?.to_string(),
                        name: option
                            .get("name")
                            .and_then(serde_json::Value::as_str)
                            .unwrap_or_default()
                            .to_string(),
                        kind: option
                            .get("kind")
                            .and_then(serde_json::Value::as_str)
                            .map(str::to_string),
                    })
                })
                .collect()
        })
        .unwrap_or_default();
    Some(Approval {
        request_id,
        title,
        options,
    })
}

/// One start's place in the running cap, released when dropped.
struct Starting(Arc<AtomicUsize>);

impl Drop for Starting {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::SeqCst);
    }
}

/// The MCP servers a chat started here gets: the host's enabled list, as a
/// chat started from the composer gets. The agent's own capabilities gate
/// them again when the session opens.
pub(crate) fn host_mcp_servers(
    project_id: &str,
) -> Vec<agent_client_protocol::v1::schema::McpServer> {
    let Some(service) = crate::automation::service::installed() else {
        log::warn!(
            "[thread-control] no MCP server list on this host; the chat starts without MCP servers"
        );
        return Vec::new();
    };
    service
        .engine()
        .mcp()
        .servers(project_id)
        .iter()
        .filter_map(crate::automation::mcp::McpServerEntry::acp_server)
        .collect()
}

/// The project's own MCP servers (`switch_context`), then the host
/// registry's that the project does not already name.
pub(crate) fn merge_servers(
    mut project: Vec<agent_client_protocol::v1::schema::McpServer>,
    host: Vec<agent_client_protocol::v1::schema::McpServer>,
) -> Vec<agent_client_protocol::v1::schema::McpServer> {
    let name = |server: &agent_client_protocol::v1::schema::McpServer| {
        serde_json::to_value(server).ok().and_then(|value| {
            value
                .get("name")
                .and_then(|n| n.as_str())
                .map(str::to_string)
        })
    };
    let named: std::collections::HashSet<String> = project.iter().filter_map(name).collect();
    project.extend(
        host.into_iter()
            .filter(|server| name(server).is_none_or(|n| !named.contains(&n))),
    );
    project
}

/// What a chat shows: no live agent is `stopped`; a pending permission or
/// question is `needs_you`, even mid-turn; then `working` or `idle`.
pub(crate) fn derive_status(live: bool, busy: bool, needs_you: bool) -> ThreadStatus {
    if !live {
        ThreadStatus::Stopped
    } else if needs_you {
        ThreadStatus::NeedsYou
    } else if busy {
        ThreadStatus::Working
    } else {
        ThreadStatus::Idle
    }
}

/// The agent of `project_id`'s newest chat that names its saved config.
pub(crate) fn default_agent(entries: &[SessionIndexEntry], project_id: &str) -> Option<String> {
    entries
        .iter()
        .filter(|entry| entry.project_id.as_deref() == Some(project_id))
        .filter_map(|entry| {
            let config = entry
                .stable_agent_namespace
                .as_deref()?
                .strip_prefix("config:")?;
            Some((entry.last_activity_at, config))
        })
        .max_by_key(|(at, _)| *at)
        .map(|(_, config)| config.to_string())
}

/// Project chats (no quick chats, no worker chats of another chat) of
/// `project_id` when given, newest first, at most `limit`.
pub(crate) fn listable(
    mut entries: Vec<SessionIndexEntry>,
    project_id: Option<&str>,
    limit: usize,
) -> Vec<SessionIndexEntry> {
    entries.retain(|entry| {
        entry.kind != SessionKind::Quick
            && entry.started_by.is_none()
            && project_id.is_none_or(|id| entry.project_id.as_deref() == Some(id))
    });
    entries.sort_by_key(|entry| std::cmp::Reverse(entry.last_activity_at));
    entries.truncate(limit);
    entries
}

/// `text` trimmed to at most `max` characters, the last one an ellipsis when
/// cut.
pub(crate) fn summarize(text: &str, max: usize) -> String {
    let text = text.trim();
    if text.chars().count() <= max {
        return text.to_string();
    }
    let cut: String = text.chars().take(max.saturating_sub(1)).collect();
    format!("{}…", cut.trim_end())
}

#[cfg(test)]
#[path = "real_loop_tests.rs"]
mod real_loop_tests;

#[cfg(test)]
#[path = "tests.rs"]
mod tests;
