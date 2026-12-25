//! A member's one home chat (`crew_member_open_chat`): opened in the
//! member's home folder on the agent, model, mode and config options of its
//! `brain`, with no project, and recorded on the member. Opening again
//! answers the recorded chat while an agent owns it or its history holds a
//! message or tool call. A chat with neither was opened and never used, so
//! no agent can resume it: a new chat is opened and recorded instead. The
//! unused chat is left as it is, bound to no member and in no chat list.
//!
//! The chat is stored as a quick chat with no quick-chat folder, so deleting
//! it never deletes the home folder. Chat lists show it apart from the quick
//! chats (see [`super::listing`]).
//!
//! An open is bound to the hire it started for (the member's `createdAt`):
//! when that member is let go while the agent starts, even if the same id
//! is hired again (only when the member left no chat and no folder), the
//! chat is not recorded on anyone and is deleted. The
//! home is checked on disk (a real folder in the crew root) before the
//! launch, and the chat registers only if its folder still resolves to it.

use agent_client_protocol::schema::v1::SessionConfigOption;

use super::asking::opening_ask_rules;
use super::model::{CrewError, CrewMember, MemberId};
use super::store::CrewStore;
use crate::acp::chat_turn::{live_owner, open_host_chat_resolving, OpenChatError, OpenedChat};
use crate::acp::claude_agent::LaunchChat;
use crate::acp::config::{AgentConfig, AgentId, SessionId};
use crate::acp::manager::SessionCreationContext;
use crate::acp::orchestrator::SubagentProfile;
use crate::acp::session_persistence::{SessionMetadata, UNASSIGNED_PROJECT_ID};
use crate::acp::{AcpManager, SessionPersistenceError, SpawnScope};
use crate::logging::redact_session_id;

/// Resolves a `brain.agentId` to its launch config.
pub type AgentResolver<'a> = &'a (dyn Fn(&str) -> Option<AgentConfig> + Send + Sync);

/// One open at a time, so two requests for the same member never start two
/// chats.
static OPENING: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

/// Why a member's chat could not be opened.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OpenMemberChatError {
    /// An unknown or let-go member, a read-only crew, or a record that
    /// could not be saved.
    Crew(CrewError),
    /// No launchable agent has the member's `brain.agentId`.
    UnknownAgent(String),
    /// The agent did not start.
    AgentDidNotStart(String),
    /// The agent started but did not open the chat.
    ChatDidNotOpen(String),
}

impl OpenMemberChatError {
    /// The `/ws` error code.
    #[must_use]
    pub fn code(&self) -> &'static str {
        match self {
            Self::Crew(error) => error.code(),
            Self::UnknownAgent(_) => "not_found",
            Self::AgentDidNotStart(_) | Self::ChatDidNotOpen(_) => "CREW_CHAT_FAILED",
        }
    }
}

impl std::fmt::Display for OpenMemberChatError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Crew(error) => write!(f, "{error}"),
            Self::UnknownAgent(agent) => write!(f, "no installed agent is named {agent}"),
            Self::AgentDidNotStart(error) => write!(f, "the member's agent did not start: {error}"),
            Self::ChatDidNotOpen(error) => write!(f, "the member's chat did not open: {error}"),
        }
    }
}

impl From<CrewError> for OpenMemberChatError {
    fn from(error: CrewError) -> Self {
        Self::Crew(error)
    }
}

/// The member's home chat id: the recorded one while it is live or used,
/// else a new chat recorded on the member.
pub async fn open_member_chat(
    acp: &AcpManager,
    store: &CrewStore,
    member_id: &str,
    resolve: AgentResolver<'_>,
) -> Result<String, OpenMemberChatError> {
    let _opening = OPENING.lock().await;
    let unknown = || CrewError::UnknownMember(member_id.to_string());
    let id = MemberId::parse(member_id).map_err(|_| unknown())?;
    let view = store.view();
    if let Some(reason) = view.read_only_reason {
        return Err(CrewError::ReadOnly { reason }.into());
    }
    let member = view.state.member(member_id).cloned().ok_or_else(unknown)?;
    let hire = member.created_at;
    if let Some(chat) = member.chat_id.as_deref() {
        if resumable(acp, chat).await {
            save_member_apps(acp, &member, chat).await;
            return Ok(chat.to_string());
        }
        log::info!("[crew] the home chat of {id} is gone; opening a new one");
    }
    let config = resolve(&member.brain.agent_id)
        .ok_or_else(|| OpenMemberChatError::UnknownAgent(member.brain.agent_id.clone()))?;
    let home = store
        .homes()
        .ensure(&id, None)
        .map_err(|error| error.source)
        .and_then(|_| store.homes().checked_home(&id))
        .map_err(|error| {
            log::warn!("[crew] the home of {id} could not be made ready: {error}");
            CrewError::Io(format!("the home of {id} could not be made ready: {error}"))
        })?;
    let cwd = crate::path_validation::strip_verbatim_prefix(&home.to_string_lossy()).into_owned();
    let OpenedChat { agent_id, created } = open_host_chat_resolving(
        acp,
        config,
        SpawnScope {
            project_id: None,
            chat: LaunchChat::None,
        },
        cwd,
        |agent| acp.mcp_servers_for_ids(&member.mcp_servers, Some(agent)),
        SessionCreationContext {
            project_id: Some(UNASSIGNED_PROJECT_ID.to_string()),
            home_chat: Some(home),
            ask_rules: opening_ask_rules(&member),
            ..SessionCreationContext::default()
        },
        "crew",
    )
    .await
    .map_err(|error| match error {
        OpenChatError::Spawn(error) => OpenMemberChatError::AgentDidNotStart(error),
        OpenChatError::Session(error) => OpenMemberChatError::ChatDidNotOpen(error),
    })?;
    let chat = created.session_id;
    save_member_apps(acp, &member, &chat.0).await;
    apply_brain(
        acp,
        &agent_id,
        &chat,
        &member,
        created.config_options.as_deref(),
    )
    .await;
    store
        .opened_chat(
            acp,
            &member,
            &agent_id,
            &chat,
            created.modes,
            created.config_options,
        )
        .await;
    name_chat(acp, &agent_id, &chat, &member).await;
    if let Err(error) = store.set_member_chat(&id, hire, Some(&chat.0)) {
        log::warn!(
            "[crew] the home chat of {id} was not recorded ({error}); deleting chat {}",
            redact_session_id(&chat.0)
        );
        discard(acp, &agent_id, &chat).await;
        store.remove_unowned_empty_home(&id);
        return Err(error.into());
    }
    let current = store.state().member(member_id).cloned();
    if let Some(current) = current {
        save_member_apps(acp, &current, &chat.0).await;
    }
    log::info!(
        "[crew] opened home chat {} of {id} on agent {agent_id}",
        redact_session_id(&chat.0)
    );
    Ok(chat.0)
}

/// Save ids only, including missing/disabled entries for a later reopen.
/// History may be unavailable or gone; keep the successful open/upsert and
/// retry from the member record on the next host reopen.
pub async fn save_member_apps(
    acp: &AcpManager,
    member: &CrewMember,
    chat: &str,
) {
    if acp.set_chat_mcp_server_ids(chat, Some(member.mcp_servers.clone())).await.is_err() {
        log::warn!("[crew] could not save the member chat apps; retrying on host reopen");
    }
}

/// Stop the agent of a chat no member took and delete the chat.
async fn discard(acp: &AcpManager, agent_id: &AgentId, chat: &SessionId) {
    if let Some(persistence) = acp.persistence() {
        if let Err(error) = acp.delete_persisted_session(&persistence, &chat.0).await {
            log::warn!(
                "[crew] chat {} could not be deleted: {error}",
                redact_session_id(&chat.0)
            );
        }
    }
    let _ = acp.kill(agent_id).await;
}

/// Whether the recorded home chat can still be answered: an agent owns it,
/// or its saved history holds a message or tool call an agent can resume.
/// Reads only the in-memory catalog. A failed read keeps the chat, so a used
/// chat is never replaced on a guess.
async fn resumable(acp: &AcpManager, chat: &str) -> bool {
    if live_owner(acp, &SessionId(chat.to_string()))
        .await
        .is_some()
    {
        return true;
    }
    let Some(persistence) = acp.persistence() else {
        return false;
    };
    match persistence.metadata(chat) {
        Ok(metadata) => {
            let used = used(&metadata);
            if !used {
                log::info!(
                    "[crew] home chat {} has no live agent and no message; leaving it unbound",
                    redact_session_id(chat)
                );
            }
            used
        }
        Err(SessionPersistenceError::SessionNotFound) => false,
        Err(error) => {
            log::warn!(
                "[crew] home chat {} could not be read ({error}); keeping it",
                redact_session_id(chat)
            );
            true
        }
    }
}

/// Whether a saved chat holds a message or tool call. A log recovered past
/// its saved counts is not counted yet and counts as used.
pub(super) fn used(metadata: &SessionMetadata) -> bool {
    metadata.message_count > 0
        || metadata.tool_count > 0
        || (!metadata.fold_counted && metadata.last_seq > 0)
}

/// The member's model, mode and config options, each best-effort, the way a
/// sub-agent profile applies them.
async fn apply_brain(
    acp: &AcpManager,
    agent_id: &AgentId,
    chat: &SessionId,
    member: &CrewMember,
    advertised: Option<&[SessionConfigOption]>,
) {
    let brain = &member.brain;
    let profile = SubagentProfile {
        id: member.id.clone(),
        agent_id: brain.agent_id.clone(),
        enabled: true,
        model: brain.model.clone(),
        mode: brain.mode.clone(),
        config_options: brain.config_options.clone(),
        approvals: member.approvals,
        description: None,
    };
    let label = format!("crew member {} chat", member.id);
    crate::acp::orchestrator::apply_to_session(
        acp,
        agent_id,
        chat,
        brain.model.clone(),
        &profile,
        advertised,
        &label,
    )
    .await;
}

/// Title the chat with the member's name, so a chat list reads as the member.
async fn name_chat(acp: &AcpManager, agent_id: &AgentId, chat: &SessionId, member: &CrewMember) {
    let Some(persistence) = acp.persistence() else {
        return;
    };
    if let Err(error) = crate::acp::manager::record_local_title(
        &persistence,
        acp.sinks(),
        agent_id.clone(),
        chat.0.clone(),
        member.name.clone(),
    )
    .await
    {
        log::warn!(
            "[crew] the title of home chat {} was not saved: {error}",
            redact_session_id(&chat.0)
        );
    }
}

#[cfg(test)]
#[path = "chat_tests.rs"]
mod chat_tests;
