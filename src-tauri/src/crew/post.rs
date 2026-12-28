//! Starting one turn in a member's home chat for a routine, a routine request,
//! an idea or a group: the chat is opened or reopened when it has no agent, and
//! a busy one is retried. What the turn says is never logged.

use std::sync::Arc;
use std::time::Duration;

use agent_client_protocol::schema::v1::{ContentBlock, TextContent};
use tokio_util::sync::CancellationToken;
use troupe_protocol::ws::PromptOrigin;

use super::asking::CannotAsk;
use super::chat::{open_member_chat, AgentResolver, OpenMemberChatError};
use super::model::{CrewError, CrewState, MemberId};
use super::store::{now_ms, CrewStore};
use crate::acp::chat_turn::{is_busy, owner_for_send};
use crate::acp::config::{AgentConfig, AgentId, SessionId};
use crate::acp::AcpManager;
use crate::web::prompt_turn::{
    accept_turn_while, PromptAdmission, PromptTurnError, PromptTurnRequest, RunningPrompt,
    StillWanted, TurnOrigin,
};
use crate::web::WsRelaySink;

/// How often a busy chat is tried again.
const RETRY: Duration = Duration::from_secs(1);

/// An [`AgentResolver`] that is kept.
pub(super) type OwnedResolver = Box<dyn Fn(&str) -> Option<AgentConfig> + Send + Sync>;

/// The launch config of a member's `brain.agentId` on this host.
#[must_use]
pub fn host_agent(agent: &str) -> Option<AgentConfig> {
    crate::acp::orchestrator::installed()?.launch_config(agent)
}

/// Why a turn did not start.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StartError {
    Paused,
    /// The chat was still busy when the wait ran out.
    Busy,
    MemberGone,
    /// The member must ask first and its agent cannot. Says what helps.
    CannotAsk(CannotAsk),
    /// Safe to show.
    Unavailable(&'static str),
    /// Cancelled before the turn started.
    Cancelled,
}

/// Why a turn did not start that nobody wants any more.
const NOT_WANTED: StartError = StartError::Unavailable("not_wanted_any_more");

/// A turn to start in a member's home chat.
pub(super) struct Turn {
    /// What the agent reads.
    pub(super) content: String,
    /// What the transcript keeps.
    pub(super) record: String,
    pub(super) turn_id: String,
    pub(super) origin: TurnOrigin,
    /// What the transcript says the host sent it for; `None` when the text is
    /// a person's own.
    pub(super) sent_for: Option<PromptOrigin>,
    /// How long a busy chat is retried; zero tries once.
    pub(super) max_wait: Duration,
    /// Asked before the chat gets ready for the turn and again after that.
    /// `None` for a turn nothing takes back.
    pub(super) still_wanted: Option<StillWanted>,
}

/// A turn the member's agent accepted.
pub(super) struct Started {
    pub(super) chat: SessionId,
    pub(super) agent: AgentId,
    /// `None` when the chat already holds a turn with this id.
    pub(super) running: Option<RunningPrompt>,
}

fn text_blocks(text: String) -> Vec<ContentBlock> {
    vec![ContentBlock::Text(TextContent::new(text))]
}

/// Whether the host may start no turn for `member` now. Admission checks it
/// again; asking first keeps a paused member's agent from being started.
pub(super) fn paused(store: &CrewStore, member: &MemberId) -> bool {
    is_paused(&store.state(), member.as_str())
}

/// [`paused`] in a record already read.
pub(super) fn is_paused(state: &CrewState, member: &str) -> bool {
    state.paused_until.is_some_and(|until| until > now_ms())
        || state.member(member).is_some_and(|m| m.paused)
}

/// Opens or reopens `member`'s home chat and starts `turn` in it.
pub(super) async fn start(
    acp: &Arc<AcpManager>,
    relay: &Arc<WsRelaySink>,
    store: &Arc<CrewStore>,
    member: &MemberId,
    resolve: AgentResolver<'_>,
    turn: Turn,
    cancel: &CancellationToken,
) -> Result<Started, StartError> {
    if store.state().member(member.as_str()).is_none() {
        return Err(StartError::MemberGone);
    }
    if turn.origin == TurnOrigin::Host && paused(store, member) {
        return Err(StartError::Paused);
    }
    let chat = open_member_chat(acp, store, member.as_str(), resolve)
        .await
        .map_err(|error| open_refusal(member, &error))?;
    let chat = SessionId(chat);
    let deadline = tokio::time::Instant::now() + turn.max_wait;
    loop {
        // Let go while this waited: the chat is no longer the member's.
        if !store.takes_turns_of(&chat.0, member) {
            return Err(StartError::MemberGone);
        }
        // Each try asks again: the chat's agent may have stopped meanwhile.
        let agent = owner_for_send(acp, &chat)
            .await
            .map_err(|_| StartError::Unavailable("chat_unavailable"))?;
        if cancel.is_cancelled() {
            return Err(StartError::Cancelled);
        }
        // The chat has an agent now, so an edit that waits for it goes out.
        if store.requests.edit_goes_first(&chat.0) {
            wait_for_chat(member, deadline, cancel).await?;
            continue;
        }
        let is_taken_back = || turn.still_wanted.as_ref().is_some_and(|wanted| !wanted());
        if is_taken_back() {
            return Err(NOT_WANTED);
        }
        let request = PromptTurnRequest {
            agent_id: agent.clone(),
            session_id: chat.clone(),
            content: text_blocks(turn.content.clone()),
            record_content: text_blocks(turn.record.clone()),
            turn_id: Some(turn.turn_id.clone()),
            origin: turn.origin,
        };
        let (sent_for, still_wanted) = (turn.sent_for.clone(), turn.still_wanted.clone());
        let accepting = accept_turn_while(acp, relay, request, sent_for, still_wanted);
        tokio::pin!(accepting);
        let accepted = tokio::select! {
            biased;
            accepted = &mut accepting => accepted,
            () = cancel.cancelled() => {
                // Its answer still tells whether the agent got the prompt.
                acp.starting_turns().stop(&chat.0, Some(&turn.turn_id));
                accepting.await
            }
        };
        match accepted {
            Ok(PromptAdmission::Running(running)) => {
                return Ok(Started {
                    chat,
                    agent,
                    running: Some(running),
                })
            }
            Ok(PromptAdmission::Receipt(_)) => {
                return Ok(Started {
                    chat,
                    agent,
                    running: None,
                })
            }
            Err(PromptTurnError::Paused(_)) => return Err(StartError::Paused),
            Err(PromptTurnError::Ended(_)) => {
                return Err(StartError::Unavailable("chat_unavailable"))
            }
            Err(PromptTurnError::CannotAsk(refusal)) => return Err(StartError::CannotAsk(refusal)),
            Err(PromptTurnError::Stopped) if is_taken_back() => return Err(NOT_WANTED),
            Err(PromptTurnError::Stopped) => return Err(StartError::Cancelled),
            // An agent that stopped since it was found is reopened by the
            // next try.
            Err(error) if is_busy(&error) || matches!(error, PromptTurnError::NotOwned) => {
                wait_for_chat(member, deadline, cancel).await?;
            }
            Err(error) => {
                log::warn!(
                    "[crew] the chat of {member} refused a turn ({})",
                    error.kind()
                );
                return Err(StartError::Unavailable("chat_refused_the_turn"));
            }
        }
    }
}

/// Waits until a busy chat is tried again, unless `deadline` comes first.
async fn wait_for_chat(
    member: &MemberId,
    deadline: tokio::time::Instant,
    cancel: &CancellationToken,
) -> Result<(), StartError> {
    if tokio::time::Instant::now() + RETRY > deadline {
        log::info!("[crew] the chat of {member} stayed busy; gave up");
        return Err(StartError::Busy);
    }
    tokio::select! {
        () = tokio::time::sleep(RETRY) => Ok(()),
        () = cancel.cancelled() => Err(StartError::Cancelled),
    }
}

fn open_refusal(member: &MemberId, error: &OpenMemberChatError) -> StartError {
    log::warn!(
        "[crew] the chat of {member} could not be opened ({})",
        error.code()
    );
    match error {
        OpenMemberChatError::Crew(CrewError::UnknownMember(_)) => StartError::MemberGone,
        OpenMemberChatError::Crew(_) => StartError::Unavailable("crew_unavailable"),
        OpenMemberChatError::UnknownAgent(_) => StartError::Unavailable("agent_not_installed"),
        OpenMemberChatError::AgentDidNotStart(_) => StartError::Unavailable("agent_did_not_start"),
        OpenMemberChatError::ChatDidNotOpen(_) => StartError::Unavailable("chat_did_not_open"),
    }
}
