//! Opening a member's chats: the personal one (`crew_member_open_chat`),
//! recorded on the member, and one for each other [`Place`] it works in
//! ([`open_place_chat`]). Each is opened in the member's home folder on the
//! agent, model, mode and config options of its `brain`, with no project.
//! Opening again answers the recorded chat while an agent owns it or its history holds a
//! message or tool call. A chat with neither was opened and never used, so
//! no agent can resume it: a new chat is opened and recorded instead. The
//! unused personal chat is left as it is, bound to no member and in no chat
//! list; one for another place is deleted. Another place also gets a new chat
//! when the member's agent changed since, and the old one stays to be read. Any
//! chat begins with the account, apps, model, thinking and mode the member has
//! then, and gets what is changed later before its next turn
//! ([`super::picks`]). The personal chat goes on with another AI only when a
//! person says so ([`super::another_ai`]).
//!
//! From the moment the agent has the chat until the record does, the chat has
//! a seat in the index ([`super::seats`]), so nothing it asks for meanwhile is
//! taken for the request of a chat that is no member's.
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

use super::another_ai::goes_on_from;
use super::asking::opening_ask_rules;
use super::model::{CrewError, CrewMember, CrewState, MemberId};
use super::place::{Place, Replaced};
use super::seats::OpeningSeat;
use super::store::CrewStore;
use super::view::CrewView;
use crate::acp::chat_turn::{live_owner, open_host_chat_resolving, OpenChatError, OpenedChat};
use crate::acp::claude_agent::LaunchChat;
use crate::acp::config::{AgentConfig, AgentId, SessionId};
use crate::acp::manager::{is_claude_agent_acp, SessionCreationContext};
use crate::acp::orchestrator::SubagentProfile;
use crate::acp::session_persistence::{SessionMetadata, UNASSIGNED_PROJECT_ID};
use crate::acp::{AcpManager, SessionPersistenceError, SpawnScope};
use crate::logging::redact_session_id;

/// Resolves a `brain.agentId` to its launch config.
pub type AgentResolver<'a> = &'a (dyn Fn(&str) -> Option<AgentConfig> + Send + Sync);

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
    /// The member still works in the chat that another one is to replace, or
    /// waits there for an answer.
    AtWork,
}

impl OpenMemberChatError {
    /// The `/ws` error code.
    #[must_use]
    pub fn code(&self) -> &'static str {
        match self {
            Self::Crew(error) => error.code(),
            Self::UnknownAgent(_) => "not_found",
            Self::AgentDidNotStart(_) | Self::ChatDidNotOpen(_) => "CREW_CHAT_FAILED",
            Self::AtWork => "CREW_MEMBER_BUSY",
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
            Self::AtWork => f.write_str("the member is still at work in that chat"),
        }
    }
}

impl From<CrewError> for OpenMemberChatError {
    fn from(error: CrewError) -> Self {
        Self::Crew(error)
    }
}

/// The id of the member's personal chat: the recorded one while it is live or
/// used, else a new chat recorded on the member.
pub async fn open_member_chat(
    acp: &AcpManager,
    store: &CrewStore,
    member_id: &str,
    resolve: AgentResolver<'_>,
) -> Result<String, OpenMemberChatError> {
    open_place_chat(acp, store, member_id, &Place::Personal, resolve).await
}

/// The id of the chat the member works in for `place`: the recorded one while
/// it is live or used, and on the member's agent unless it is the personal
/// one, else a new chat that the record has for the place. Refused for a group
/// the member is not in.
pub(crate) async fn open_place_chat(
    acp: &AcpManager,
    store: &CrewStore,
    member_id: &str,
    place: &Place,
    resolve: AgentResolver<'_>,
) -> Result<String, OpenMemberChatError> {
    open_chat(acp, store, member_id, place, resolve, None).await
}

/// Why the chat that a member has for a place takes no more turns.
#[derive(Clone, Copy)]
pub(super) enum Over<'a> {
    /// It opens no more.
    Lost(&'a SessionId),
    /// The user began a new topic after it.
    NewTopic(&'a SessionId),
}

impl<'a> Over<'a> {
    fn chat(self) -> &'a str {
        let (Self::Lost(chat) | Self::NewTopic(chat)) = self;
        &chat.0
    }
}

/// [`open_place_chat`] when the chat the member has there is `over`. That one
/// takes no new turn once the new one is there, and stays to be read; when none
/// opens, it stays as it is.
pub(super) async fn replace_place_chat(
    acp: &AcpManager,
    store: &CrewStore,
    member_id: &str,
    place: &Place,
    resolve: AgentResolver<'_>,
    over: Over<'_>,
) -> Result<String, OpenMemberChatError> {
    open_chat(acp, store, member_id, place, resolve, Some(over)).await
}

async fn open_chat(
    acp: &AcpManager,
    store: &CrewStore,
    member_id: &str,
    place: &Place,
    resolve: AgentResolver<'_>,
    over: Option<Over<'_>>,
) -> Result<String, OpenMemberChatError> {
    let unknown = || CrewError::UnknownMember(member_id.to_string());
    let id = MemberId::parse(member_id).map_err(|_| unknown())?;
    let _opening = store.open_alone(&id, place).await;
    let view = store.view();
    if let Some(reason) = view.read_only_reason {
        return Err(CrewError::ReadOnly { reason }.into());
    }
    let member = view.state.member(member_id).cloned().ok_or_else(unknown)?;
    let hire = member.created_at;
    view.state.may_work_in(member_id, hire, place)?;
    let mut replaced = Replaced::Delete;
    if let Some(chat) = view.state.chat_in(&member, place) {
        let is_used = resumable(acp, chat).await;
        let runs_on_its_agent = async {
            let config = resolve(&member.brain.agent_id);
            let wanted = config
                .as_ref()
                .and_then(|config| config.config_id.as_deref());
            runs_on(acp, chat, wanted).await
        };
        let over = over.filter(|over| over.chat() == chat);
        if is_used && over.is_none() && (place.is_personal() || runs_on_its_agent.await) {
            save_member_apps(acp, &member, chat).await;
            return Ok(chat.to_string());
        }
        replaced = match over {
            _ if !is_used => Replaced::Delete,
            Some(Over::NewTopic(_)) => Replaced::NewTopic,
            Some(Over::Lost(_)) | None => Replaced::Keep,
        };
        log::info!("[crew] a chat of {id} is over, gone or on another agent; opening a new one");
    }
    // A chat for another place runs on the account of the personal one.
    let personal = member.chat_id.as_deref();
    let account_of = personal.filter(|_| !place.is_personal());
    let new = start_chat(acp, store, &view.state, &member, place, account_of, resolve).await?;
    if place.is_personal() {
        // Nobody wrote in `personal`, but it may have gone on from another one.
        let before = personal.and_then(|chat| store.chats_before(chat).into_iter().next());
        if let Some(before) = before {
            goes_on_from(acp, &new.chat, &before).await;
        }
    }
    let recorded = if place.is_personal() {
        store.set_member_chat(&id, hire, Some(&new.chat.0))
    } else {
        store.record_place_chat(&id, hire, place, &new.chat.0, replaced)
    };
    let recorded = recorded.map_err(Into::into);
    keep_chat(acp, store, &member, place, new, recorded).await
}

/// A chat that an agent has and the record does not have yet.
pub(super) struct NewChat<'a> {
    pub(super) chat: SessionId,
    agent: AgentId,
    usual_model: Option<String>,
    _seat: OpeningSeat<'a>,
}

/// Starts the agent of `member` and a chat for `place` on it, with all that
/// the member has, and on the account of the chat `account_of`. Nothing is
/// recorded.
pub(super) async fn start_chat<'a>(
    acp: &AcpManager,
    store: &'a CrewStore,
    crew: &CrewState,
    member: &CrewMember,
    place: &Place,
    account_of: Option<&str>,
    resolve: AgentResolver<'_>,
) -> Result<NewChat<'a>, OpenMemberChatError> {
    let id = MemberId::parse(&member.id)?;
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
    let ask_rules = opening_ask_rules(crew, member, place);
    let holds = is_claude_agent_acp(&config).then_some(ask_rules);
    let additional_directories = store.directories_for(member, holds).await;
    let OpenedChat { agent_id, created } = open_host_chat_resolving(
        acp,
        config,
        SpawnScope {
            // As when the chat is reopened. Without one the limit of an account
            // is not followed, and the chat never goes on by itself.
            project_id: Some(UNASSIGNED_PROJECT_ID.to_string()),
            chat: account_of.map_or(LaunchChat::None, |chat| {
                LaunchChat::Existing(SessionId(chat.to_string()))
            }),
        },
        cwd,
        |agent| acp.mcp_servers_for_ids(&member.mcp_servers, Some(agent)),
        SessionCreationContext {
            project_id: Some(UNASSIGNED_PROJECT_ID.to_string()),
            home_chat: Some(home),
            ask_rules,
            additional_directories,
            ..SessionCreationContext::default()
        },
        "crew",
    )
    .await
    .map_err(|error| match error {
        OpenChatError::Spawn(error) => OpenMemberChatError::AgentDidNotStart(error),
        OpenChatError::Session(error) => OpenMemberChatError::ChatDidNotOpen(error),
    })?;
    let usual_model = created.models.map(|models| models.current_model_id);
    let chat = created.session_id;
    acp.note_opened_apps(&agent_id, &chat, &member.mcp_servers);
    let seat = store.seat_opening(&chat.0, &id, member.created_at, place);
    if let Some(other) = account_of {
        acp.claude_agent().share_chat_account(other, &chat.0);
        acp.codex_agent().share_chat_account(other, &chat.0);
        acp.antigravity_agent().share_chat_account(other, &chat.0);
    }
    save_member_apps(acp, member, &chat.0).await;
    apply_brain(
        acp,
        &agent_id,
        &chat,
        member,
        created.config_options.as_deref(),
    )
    .await;
    store
        .opened_chat(
            acp,
            member,
            &agent_id,
            &chat,
            created.modes,
            created.config_options,
        )
        .await;
    let title = store.place_title(&chat.0);
    let title = title.unwrap_or_else(|| member.name.clone());
    name_chat(acp, &agent_id, &chat, title).await;
    Ok(NewChat {
        chat,
        agent: agent_id,
        usual_model,
        _seat: seat,
    })
}

/// Answers the id of `new` once it is `recorded`. One that is not is deleted,
/// with its agent.
pub(super) async fn keep_chat(
    acp: &AcpManager,
    store: &CrewStore,
    member: &CrewMember,
    place: &Place,
    new: NewChat<'_>,
    recorded: Result<CrewView, OpenMemberChatError>,
) -> Result<String, OpenMemberChatError> {
    let id = &member.id;
    let chat = redact_session_id(&new.chat.0);
    let view = match recorded {
        Ok(view) => view,
        Err(error) => {
            log::warn!("[crew] a chat of {id} was not recorded ({error}); deleting chat {chat}");
            discard(acp, &new.agent, &new.chat).await;
            store.remove_unowned_empty_home(&MemberId::parse(id)?);
            return Err(error);
        }
    };
    super::picks::opened(store, member, place, &new.chat, new.usual_model);
    if let Some(current) = view.state.member(id) {
        save_member_apps(acp, current, &new.chat.0).await;
    }
    log::info!("[crew] opened chat {chat} of {id} on agent {}", new.agent);
    Ok(new.chat.0)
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

/// Whether `chat` runs, or last ran, on the agent `wanted`. When the host
/// cannot tell, it does: a used chat is not replaced on a guess.
async fn runs_on(acp: &AcpManager, chat: &str, wanted: Option<&str>) -> bool {
    let Some(wanted) = wanted else {
        return true;
    };
    let live = live_owner(acp, &SessionId(chat.to_string())).await;
    if let Some(agent) = live.and_then(|agent| acp.agent_config_id(&agent)) {
        return agent == wanted;
    }
    let saved = acp
        .persistence()
        .and_then(|persistence| persistence.metadata(chat).ok())
        .and_then(|metadata| metadata.stable_agent_namespace);
    let saved = saved
        .as_deref()
        .and_then(|saved| saved.strip_prefix("config:"));
    saved.is_none_or(|agent| agent == wanted)
}

/// Whether the recorded chat can still be answered: an agent owns it,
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
                    "[crew] chat {} has no live agent and no message; it is not used again",
                    redact_session_id(chat)
                );
            }
            used
        }
        Err(SessionPersistenceError::SessionNotFound) => false,
        Err(error) => {
            log::warn!(
                "[crew] chat {} could not be read ({error}); keeping it",
                redact_session_id(chat)
            );
            true
        }
    }
}

/// Whether a saved chat holds a message or tool call. A log recovered past
/// its saved counts is not counted yet and counts as used.
pub(super) fn used(metadata: &SessionMetadata) -> bool {
    metadata.may_have_messages() || metadata.tool_count > 0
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

/// Title the chat with who works in it, so a chat list or a notice reads as the
/// member.
async fn name_chat(acp: &AcpManager, agent_id: &AgentId, chat: &SessionId, title: String) {
    let Some(persistence) = acp.persistence() else {
        return;
    };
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
            "[crew] the title of chat {} was not saved: {error}",
            redact_session_id(&chat.0)
        );
    }
}

#[cfg(test)]
#[path = "chat_tests.rs"]
mod chat_tests;
