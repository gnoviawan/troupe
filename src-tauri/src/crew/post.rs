//! Starting one turn in a chat of a member for a routine, a routine request,
//! an idea or a group: the chat is opened or reopened when it has no agent, and
//! a busy one is retried. A caller whose text depends on what the chat holds
//! calls [`open`] and then [`send`]. What the turn says is never logged.

use std::sync::Arc;
use std::time::{Duration, Instant};

use agent_client_protocol::v1::schema::{ContentBlock, TextContent};
use tokio_util::sync::CancellationToken;
use troupe_protocol::ws::PromptOrigin;

use super::asking::CannotAsk;
use super::chat::{open_place_chat, replace_place_chat, AgentResolver, OpenMemberChatError, Over};
use super::from_phone::FromPhone;
use super::model::{CrewError, CrewState, MemberId};
use super::open_agents::{NoRoom, Room};
use super::place::Place;
use super::skills::SentWords;
use super::store::{now_ms, CrewStore};
use crate::acp::chat_turn::{is_busy, owner_for_send, RecoverError};
use crate::acp::config::{AgentConfig, AgentId, SessionId};
use crate::acp::manager::PromptAcceptHook;
use crate::acp::AcpManager;
use crate::logging::redact_session_id;
use crate::web::prompt_turn::{
    accept_host_turn, HostPart, PromptAdmission, PromptTurnError, PromptTurnRequest, RunningPrompt,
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
    /// The same: something still runs there with an app the member does not
    /// have any more.
    KeepsApp,
    /// As many agents are open as this host may have, and all are at work.
    NoRoom,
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

/// A member's chat, and whether anything was ever said in it.
#[derive(Debug)]
pub(super) struct Opened {
    pub(super) chat: SessionId,
    /// This opened it, so its agent knows nothing yet.
    pub(super) is_new: bool,
    /// It took the place of one that opens no more.
    pub(super) replaces_lost: bool,
    /// Keeps its agent from being closed before the turn begins.
    _room: Option<Room>,
}

/// A turn to start in a member's chat.
pub(super) struct Turn {
    /// What the agent reads.
    pub(super) content: String,
    /// Goes with it to an agent that takes pictures.
    pub(super) pictures: Vec<ContentBlock>,
    /// What the transcript keeps.
    pub(super) record: String,
    pub(super) turn_id: String,
    pub(super) origin: TurnOrigin,
    /// What the transcript says the host sent it for; `None` when the text is
    /// a person's own.
    pub(super) sent_for: Option<PromptOrigin>,
    /// What the user sent for it, when the user did.
    pub(super) said: Option<SentWords>,
    /// How long a busy chat is retried; zero tries once.
    pub(super) max_wait: Duration,
    /// Asked before the chat gets ready for the turn and again after that.
    /// `None` for a turn nothing takes back.
    pub(super) still_wanted: Option<StillWanted>,
    /// Set when the user wrote it in a messenger on their phone.
    pub(super) from_phone: Option<FromPhone>,
    /// Runs once the agent took the turn, before it is shown anywhere.
    pub(super) on_taken: Option<OnTaken>,
}

/// See [`Turn::on_taken`].
pub(super) type OnTaken = Arc<dyn Fn() + Send + Sync>;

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

/// Opens or reopens `member`'s personal chat and starts `turn` in it.
pub(super) async fn start(
    acp: &Arc<AcpManager>,
    relay: &Arc<WsRelaySink>,
    store: &Arc<CrewStore>,
    member: &MemberId,
    resolve: AgentResolver<'_>,
    turn: Turn,
    cancel: &CancellationToken,
) -> Result<Started, StartError> {
    let own = Place::Personal;
    let opened = open(acp, store, member, &own, resolve, turn.origin, None).await?;
    send(acp, relay, store, member, opened, turn, cancel).await
}

/// Holds a place for the agent of `member` in `place` ([`super::open_agents`])
/// until the answer is dropped. Before [`open`], for a caller that saves that
/// its turn begins: from here on an agent may start for it.
pub(super) async fn hold_place(
    acp: &AcpManager,
    store: &CrewStore,
    member: &MemberId,
    place: &Place,
) -> Result<Option<Room>, StartError> {
    let room = store.room(acp, member, place).await;
    room.map_err(|NoRoom| StartError::NoRoom)
}

/// Opens the chat `member` has for `place`, for a turn of `origin`, or a new one
/// when it has none that can go on. A chat that is not personal is live after
/// this. When its agent does not have the session, cannot open one again, or
/// failed to for too long ([`super::failed_opens`]), a new chat takes its place;
/// after any other error it stays. The chat `before_topic`, if the member still
/// has it there, ends with the new topic that this turn is of.
pub(super) async fn open(
    acp: &Arc<AcpManager>,
    store: &Arc<CrewStore>,
    member: &MemberId,
    place: &Place,
    resolve: AgentResolver<'_>,
    origin: TurnOrigin,
    before_topic: Option<&SessionId>,
) -> Result<Opened, StartError> {
    let state = store.state();
    let known = state
        .member(member.as_str())
        .ok_or(StartError::MemberGone)?;
    if origin == TurnOrigin::Host && is_paused(&state, member.as_str()) {
        return Err(StartError::Paused);
    }
    let room = hold_place(acp, store, member, place).await?;
    let id = member.as_str();
    let opened = match before_topic.map(Over::NewTopic) {
        Some(over) => replace_place_chat(acp, store, id, place, resolve, over).await,
        None => open_place_chat(acp, store, id, place, resolve).await,
    };
    let mut chat = opened
        .map(SessionId)
        .map_err(|error| open_refusal(member, &error))?;
    let mut replaces_lost = false;
    if !place.is_personal() {
        let is_lost = match owner_for_send(acp, &chat).await {
            Ok(_) => false,
            Err(RecoverError::SessionGone) => true,
            Err(RecoverError::NotRestored)
                if store.failed_opens.failed(&chat.0, Instant::now()) =>
            {
                true
            }
            Err(error) => return Err(no_agent(&error)),
        };
        if is_lost {
            log::warn!(
                "[crew] the agent of {member} cannot open chat {} again; opening a new one",
                redact_session_id(&chat.0)
            );
            let new = replace_place_chat(acp, store, id, place, resolve, Over::Lost(&chat))
                .await
                .map_err(|error| open_refusal(member, &error))?;
            store.failed_opens.forget(&chat.0);
            chat = SessionId(new);
            replaces_lost = true;
        }
        store.failed_opens.forget(&chat.0);
    }
    Ok(Opened {
        is_new: state.chat_in(known, place) != Some(chat.0.as_str()),
        replaces_lost,
        chat,
        _room: room,
    })
}

/// Why no agent takes the turn. The chat is kept.
fn no_agent(error: &RecoverError) -> StartError {
    match error {
        RecoverError::NoRoom => StartError::NoRoom,
        RecoverError::SessionGone | RecoverError::NotRestored | RecoverError::Failed(_) => {
            StartError::Unavailable("chat_unavailable")
        }
    }
}

/// Starts `turn` in the chat `opened` of `member`.
pub(super) async fn send(
    acp: &Arc<AcpManager>,
    relay: &Arc<WsRelaySink>,
    store: &Arc<CrewStore>,
    member: &MemberId,
    opened: Opened,
    mut turn: Turn,
    cancel: &CancellationToken,
) -> Result<Started, StartError> {
    let chat = opened.chat.clone();
    let deadline = tokio::time::Instant::now() + turn.max_wait;
    let mut lost_agent = false;
    loop {
        // Let go while this waited: the chat is no longer the member's.
        if !store.takes_turns_of(&chat.0, member) {
            return Err(StartError::MemberGone);
        }
        // Each try asks again: the chat's agent may have stopped meanwhile.
        let agent = owner_for_send(acp, &chat)
            .await
            .map_err(|error| no_agent(&error))?;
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
        let mut content = text_blocks(turn.content.clone());
        if !turn.pictures.is_empty() && acp.takes_pictures(&agent) {
            // They can hold 20 MB. A copy is only for a try that another may follow.
            let is_last = lost_agent && gives_up(deadline);
            content.extend(if is_last {
                std::mem::take(&mut turn.pictures)
            } else {
                turn.pictures.clone()
            });
        }
        let request = PromptTurnRequest {
            agent_id: agent.clone(),
            session_id: chat.clone(),
            content,
            record_content: text_blocks(turn.record.clone()),
            turn_id: Some(turn.turn_id.clone()),
            origin: turn.origin,
        };
        let part = HostPart {
            sent_for: turn.sent_for.clone(),
            still_wanted: turn.still_wanted.clone(),
            on_taken: turn
                .on_taken
                .clone()
                .map(|taken| Box::new(move || taken()) as PromptAcceptHook),
            said: turn.said.clone(),
            from_phone: turn.from_phone.clone(),
        };
        let accepting = accept_host_turn(acp, relay, request, part);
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
            // Its agent stopped since it was found, or was closed because the
            // member has other apps or another sign-in: the next try opens it.
            Err(PromptTurnError::NotOwned) if !lost_agent => lost_agent = true,
            Err(error) if is_busy(&error) || matches!(error, PromptTurnError::NotOwned) => {
                let keeps_app = matches!(
                    error,
                    PromptTurnError::Busy {
                        keeps_app: true,
                        ..
                    }
                );
                let waited = wait_for_chat(member, deadline, cancel).await;
                waited.map_err(|error| match error {
                    StartError::Busy if keeps_app => StartError::KeepsApp,
                    error => error,
                })?;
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

/// Whether a chat that is busy now is not tried again.
fn gives_up(deadline: tokio::time::Instant) -> bool {
    tokio::time::Instant::now() + RETRY > deadline
}

/// Waits until a busy chat is tried again, unless `deadline` comes first.
async fn wait_for_chat(
    member: &MemberId,
    deadline: tokio::time::Instant,
    cancel: &CancellationToken,
) -> Result<(), StartError> {
    if gives_up(deadline) {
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
        OpenMemberChatError::AtWork => StartError::Busy,
    }
}

#[cfg(test)]
#[path = "post_tests.rs"]
mod post_tests;
