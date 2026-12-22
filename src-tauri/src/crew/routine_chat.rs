//! Turns the host starts in a member's home chat for a routine, and the turn
//! a person's routine sentence starts. Both open or reopen the chat when it
//! has no agent and retry a busy one; neither logs what the turn says.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use agent_client_protocol::schema::v1::{ContentBlock, StopReason, TextContent};
use futures::future::{BoxFuture, FutureExt};
use tokio_util::sync::CancellationToken;

use super::chat::{open_member_chat, AgentResolver, OpenMemberChatError};
use super::model::{CrewError, MemberId};
use super::store::{now_ms, CrewStore};
use super::turns::escape_troupe_tags;
use crate::acp::chat_turn::{is_busy, owner_for_send};
use crate::acp::config::{AgentConfig, AgentId, SessionId};
use crate::acp::AcpManager;
use crate::automation::engine::{
    MemberChats, RoutinePost, RoutinePostError, RoutineTurn, TurnStarted,
};
use crate::web::prompt_turn::{
    accept_prompt_turn, complete_prompt_turn, PromptAdmission, PromptTurnError, PromptTurnRequest,
    RunningPrompt, TurnOrigin,
};
use crate::web::WsRelaySink;

/// How often a busy chat is tried again.
const RETRY: Duration = Duration::from_secs(1);
/// How long a routine waits for a busy chat.
const ROUTINE_BUSY_WAIT: Duration = Duration::from_secs(10 * 60);
/// How long a person's sentence waits for a busy chat.
pub const ASK_BUSY_WAIT: Duration = Duration::from_secs(120);
const MAX_SUMMARY_CHARS: usize = 160;

/// The launch config of a member's `brain.agentId` on this host.
#[must_use]
pub fn host_agent(agent: &str) -> Option<AgentConfig> {
    crate::acp::orchestrator::installed()?.launch_config(agent)
}

/// What the transcript shows, and the agent reads, for one routine turn. The
/// first line is the marker clients draw.
#[must_use]
pub fn routine_text(name: &str, message: &str) -> String {
    format!(
        "Routine · {}\n\n{}",
        escape_troupe_tags(name),
        escape_troupe_tags(message)
    )
}

/// What the agent reads for a person's routine sentence: a hidden block that
/// says what to do with it, then the sentence.
#[must_use]
pub fn ask_text(sentence: &str) -> String {
    format!(
        "<troupe-routine-request>\nThe user wants this to happen on a schedule, or when something \
         new shows up in one of your apps. Turn it into one routine with the \
         crew_routine_propose tool: a short name, when it runs, and the message you will get \
         each time. If when or what is unclear, ask one short question first. Do not \
         do the task now. The user turns the routine on after you propose it, and does not see \
         this block.\n</troupe-routine-request>\n{}",
        escape_troupe_tags(sentence)
    )
}

/// Why a turn did not start.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StartError {
    Paused,
    /// The chat was still busy when the wait ran out.
    Busy,
    MemberGone,
    /// Safe to show.
    Unavailable(&'static str),
    /// Cancelled before the turn started.
    Cancelled,
}

/// A turn to start in a member's home chat.
struct Turn {
    content: String,
    record: String,
    turn_id: String,
    origin: TurnOrigin,
    max_wait: Duration,
}

/// A turn the member's agent accepted.
struct Started {
    chat: SessionId,
    agent: AgentId,
    /// `None` when the chat already holds a turn with this id.
    running: Option<RunningPrompt>,
}

fn text_blocks(text: String) -> Vec<ContentBlock> {
    vec![ContentBlock::Text(TextContent::new(text))]
}

/// Whether the host may start no turn for `member` now. Admission checks it
/// again; asking first keeps a paused member's agent from being started.
fn paused(store: &CrewStore, member: &MemberId) -> bool {
    let state = store.state();
    state.paused_until.is_some_and(|until| until > now_ms())
        || state.member(member.as_str()).is_some_and(|m| m.paused)
}

async fn start(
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
        if store.member_of_chat(&chat.0).as_ref() != Some(member) {
            return Err(StartError::MemberGone);
        }
        // Each try asks again: the chat's agent may have stopped meanwhile.
        let agent = owner_for_send(acp, &chat)
            .await
            .map_err(|_| StartError::Unavailable("chat_unavailable"))?;
        if cancel.is_cancelled() {
            return Err(StartError::Cancelled);
        }
        let request = PromptTurnRequest {
            agent_id: agent.clone(),
            session_id: chat.clone(),
            content: text_blocks(turn.content.clone()),
            record_content: text_blocks(turn.record.clone()),
            turn_id: Some(turn.turn_id.clone()),
            origin: turn.origin,
        };
        match accept_prompt_turn(acp, relay, request).await {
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
            // An agent that stopped since it was found is reopened by the
            // next try.
            Err(error) if is_busy(&error) || matches!(error, PromptTurnError::NotOwned) => {
                if tokio::time::Instant::now() + RETRY > deadline {
                    log::info!("[crew-routines] the chat of {member} stayed busy; gave up");
                    return Err(StartError::Busy);
                }
                tokio::select! {
                    () = tokio::time::sleep(RETRY) => {}
                    () = cancel.cancelled() => return Err(StartError::Cancelled),
                }
            }
            Err(error) => {
                log::warn!(
                    "[crew-routines] the chat of {member} refused a turn ({})",
                    error.kind()
                );
                return Err(StartError::Unavailable("chat_refused_the_turn"));
            }
        }
    }
}

fn open_refusal(member: &MemberId, error: &OpenMemberChatError) -> StartError {
    log::warn!(
        "[crew-routines] the chat of {member} could not be opened ({})",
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

/// Sends a person's routine sentence to `member`'s home chat and answers the
/// chat once the member's agent accepted it.
pub async fn ask(
    acp: &Arc<AcpManager>,
    relay: &Arc<WsRelaySink>,
    store: &Arc<CrewStore>,
    member: &MemberId,
    resolve: AgentResolver<'_>,
    sentence: &str,
    max_wait: Duration,
) -> Result<String, StartError> {
    let turn = Turn {
        content: ask_text(sentence),
        record: sentence.to_string(),
        turn_id: format!("routine-ask-{}", uuid::Uuid::new_v4()),
        origin: TurnOrigin::User,
        max_wait,
    };
    let never = CancellationToken::new();
    let started = start(acp, relay, store, member, resolve, turn, &never).await?;
    if let Some(running) = started.running {
        let acp = Arc::clone(acp);
        tokio::spawn(async move {
            if complete_prompt_turn(&acp, running).await.is_err() {
                log::warn!("[crew-routines] a routine request turn failed");
            }
        });
    }
    log::info!("[crew-routines] a routine request went to {member}");
    Ok(started.chat.0)
}

/// An [`AgentResolver`] that is kept.
type OwnedResolver = Box<dyn Fn(&str) -> Option<AgentConfig> + Send + Sync>;

/// The host's [`MemberChats`]: the installed crew's home chats.
pub struct HostMemberChats {
    acp: Arc<AcpManager>,
    relay: Arc<WsRelaySink>,
    resolve: OwnedResolver,
}

impl HostMemberChats {
    #[must_use]
    pub fn new(acp: Arc<AcpManager>, relay: Arc<WsRelaySink>) -> Arc<Self> {
        Arc::new(Self {
            acp,
            relay,
            resolve: Box::new(host_agent),
        })
    }

    async fn run(
        &self,
        member: MemberId,
        post: RoutinePost,
        on_start: TurnStarted,
        cancel: CancellationToken,
    ) -> Result<RoutineTurn, RoutinePostError> {
        let store = super::installed().ok_or(RoutinePostError::Unavailable("crew_unavailable"))?;
        let text = routine_text(&post.routine_name, &post.text);
        let turn_id = format!("routine-{}", post.run_id);
        let turn = Turn {
            content: text.clone(),
            record: text,
            turn_id: turn_id.clone(),
            origin: TurnOrigin::Host,
            max_wait: ROUTINE_BUSY_WAIT,
        };
        let started = start(
            &self.acp,
            &self.relay,
            &store,
            &member,
            self.resolve.as_ref(),
            turn,
            &cancel,
        )
        .await
        .map_err(|error| match error {
            StartError::Paused => RoutinePostError::Paused,
            StartError::Busy => RoutinePostError::Busy,
            StartError::MemberGone => RoutinePostError::MemberGone,
            StartError::Unavailable(reason) => RoutinePostError::Unavailable(reason),
            StartError::Cancelled => RoutinePostError::Cancelled,
        })?;
        let chat_id = started.chat.0.clone();
        on_start(&chat_id);
        let Some(running) = started.running else {
            return Err(RoutinePostError::Unavailable("turn_already_sent"));
        };
        // Detached: a turn that outlives the wait still ends and frees the
        // chat.
        let acp = Arc::clone(&self.acp);
        let mut ended = tokio::spawn(async move { complete_prompt_turn(&acp, running).await });
        let stopped = tokio::select! {
            // A turn that ended is not cancelled: the chat may already run
            // the user's next one.
            biased;
            ended = &mut ended => ended,
            () = tokio::time::sleep(post.timeout) => {
                log::info!("[crew-routines] run {} is still working at its time limit", post.run_id);
                return Err(RoutinePostError::TimedOut);
            }
            () = cancel.cancelled() => {
                // The turn has not ended, so it is the one the chat runs.
                if self.acp.cancel_prompt(&started.agent, started.chat).await.is_err() {
                    log::warn!("[crew-routines] the turn of run {} did not take the cancel", post.run_id);
                }
                return Err(RoutinePostError::Cancelled);
            }
        };
        match stopped {
            // Someone stopped the turn in the chat itself.
            Ok(Ok(StopReason::Cancelled)) => Err(RoutinePostError::Cancelled),
            Ok(Ok(_)) => Ok(RoutineTurn {
                summary: self.summary(&chat_id, turn_id).await,
                chat_id,
            }),
            Ok(Err(_)) | Err(_) => Err(RoutinePostError::Unavailable("turn_failed")),
        }
    }

    /// What the turn said, not an earlier reply in the same chat.
    async fn summary(&self, chat_id: &str, turn_id: String) -> Option<String> {
        let persistence = self.acp.persistence()?;
        match crate::acp::host_mcp::chat_reader::turn_reply(&persistence, chat_id, turn_id).await {
            Ok(reply) => summary_line(&reply?),
            Err(_) => {
                log::warn!("[crew-routines] the reply of a routine turn could not be read");
                None
            }
        }
    }
}

/// The first line of `reply` that says something, secrets removed, at most
/// [`MAX_SUMMARY_CHARS`] characters.
fn summary_line(reply: &str) -> Option<String> {
    let line = reply.lines().map(str::trim).find(|line| !line.is_empty())?;
    let safe = super::approvals::redact_title(line, None, None);
    if safe.chars().count() <= MAX_SUMMARY_CHARS {
        return Some(safe);
    }
    let mut cut: String = safe.chars().take(MAX_SUMMARY_CHARS - 1).collect();
    cut.push('…');
    Some(cut)
}

impl MemberChats for HostMemberChats {
    fn home(&self, member: &MemberId) -> Option<PathBuf> {
        let store = super::installed()?;
        // `checked_home` makes a missing folder, so a member who is gone is
        // refused first.
        store.state().member(member.as_str())?;
        store
            .homes()
            .checked_home(member)
            .map_err(|error| {
                log::warn!("[crew-routines] the home of {member} is unusable: {error}")
            })
            .ok()
    }

    fn paused(&self, member: &MemberId) -> bool {
        super::installed().is_some_and(|store| paused(&store, member))
    }

    fn post(
        &self,
        member: &MemberId,
        post: RoutinePost,
        started: TurnStarted,
        cancel: CancellationToken,
    ) -> BoxFuture<'_, Result<RoutineTurn, RoutinePostError>> {
        self.run(member.clone(), post, started, cancel).boxed()
    }
}

#[cfg(test)]
#[path = "routine_chat_tests.rs"]
mod tests;
