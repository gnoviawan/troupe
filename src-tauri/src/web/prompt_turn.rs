//! Shared `send_prompt` turn service for BOTH carriers: the `/ws`
//! `send_prompt` handler and the desktop `acp_send_prompt` command.
//!
//! Flow: ownership check → turn claim (`TurnWatermark`, by client `turnId`) →
//! driver start with a one-shot on-accept hook that sequences + fans out the
//! durable `user_prompt` on the driver thread → durable flush → wait for the
//! stop reason. A resend of the same `turnId` never errors:
//!
//! | claim              | reply                            |
//! |--------------------|----------------------------------|
//! | already in flight  | `{"receipt":"in_progress"}`      |
//! | already completed  | `{"receipt":"accepted"}`         |
//! | other turn running | [`PromptTurnError::Busy`] (rate-limited) |
//!
//! "Completed" includes a turn that ended in error, timeout or crash: the
//! host recorded exactly one terminator for it, so a resend is `accepted`.
//! Turnless callers (desktop/older clients) skip the dedupe and keep the
//! pre-receipt behaviour. Logs carry session context only — never prompt
//! content.
//!
//! Every turn, whoever starts it, passes here, so this is where a paused crew
//! member refuses the host's turns (see [`crate::crew::turns`]), where one that
//! would take the last place from a person's is refused as busy (see
//! [`crate::crew::rooms::who_first`]), and where its chat gets what was changed
//! for the member (see [`crate::crew::picks`]) and is put in the mode its
//! setting stands for (see [`crate::crew::asking`]). That may take a while:
//! until the agent has the prompt, [`super::starting_turns`] lets a Stop end it
//! and tells a resend how it went. Then the session is told what it does not
//! hold yet of the member's role, notes and place (see [`crate::crew::told`]).
//! Last, a turn in a member's own chat gets what the member did in its other
//! chats (see [`crate::crew::rooms`]). From there to its end the notes of the
//! member are watched (see [`crate::crew::remembered`]), and what the user wrote
//! for it is the proof of what the member learns (see [`crate::crew::skills`]).

use std::sync::Arc;

use agent_client_protocol::v1::schema::{ContentBlock, StopReason, TextContent};
use serde::Serialize;
use serde_json::json;
use tokio::sync::oneshot;
use tracing::{debug, warn};
use troupe_protocol::ws::PromptOrigin;

use super::starting_turns::StartingTurn;
use crate::acp::events::{self, AcpErrorDetail};
use crate::acp::limit_runtime::is_notice_turn;
use crate::acp::manager::{PromptAcceptHook, StartedPrompt};
use crate::acp::{AcpManager, AgentId, SessionId};
use crate::crew::from_phone::FromPhone;
use crate::crew::made::Making;
use crate::crew::remembered::Remembering;
use crate::crew::rooms::{goes_on_with, news_for, news_of_cut_off, News};
use crate::crew::skills::{typed, Answering};
use crate::crew::told::{AgentSession, Telling};
use crate::web::permissions::TurnClaim;
use crate::web::WsRelaySink;

/// Receipt for a resend of an already-seen `turnId`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ReceiptKind {
    /// The same turn is still running on the host.
    InProgress,
    /// The same turn already finished (any terminator).
    Accepted,
}

/// `{"receipt": "in_progress" | "accepted"}`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct PromptReceipt {
    pub receipt: ReceiptKind,
}

/// Reply payload of `send_prompt`: the stop reason (turn ran on this call) or
/// a receipt (same `turnId` already seen). Untagged, so the stop-reason shape
/// is unchanged.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(untagged)]
pub enum PromptReply {
    Stop(StopReason),
    Receipt(PromptReceipt),
}

impl PromptReply {
    fn receipt(kind: ReceiptKind) -> Self {
        Self::Receipt(PromptReceipt { receipt: kind })
    }
}

/// Who started a turn.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TurnOrigin {
    /// A person, through a client's `send_prompt`.
    User,
    /// The host: a tool such as `send_to_chat`, a sub-agent wake, a
    /// continuation after an account move, a routine.
    Host,
}

/// Why a prompt was not accepted.
#[derive(Debug, Clone)]
pub enum PromptTurnError {
    /// The session does not belong to the supplied live agent.
    NotOwned,
    /// A different turn is running for this session, or it is a crew member's
    /// and the host has no place for a turn of its own now.
    Busy {
        session_id: String,
        /// Its member has other apps now, and something still runs in the chat
        /// with one that was taken away. That may take as long as it likes.
        keeps_app: bool,
    },
    /// A host turn to a crew member's chat while the member or the crew is
    /// paused.
    Paused(crate::crew::PausedTurn),
    /// Any turn to a crew member's chat that is only there to be read.
    Ended(crate::crew::EndedChat),
    /// The turn must ask first, and the agent of the crew member could not be
    /// put in a mode that does.
    CannotAsk(crate::crew::asking::CannotAsk),
    /// Someone stopped the turn before the agent got the prompt, or the host
    /// did not want its own any more ([`StillWanted`]).
    Stopped,
    /// The driver/manager rejected or failed the prompt (carries the manager
    /// error string, e.g. `ACP_TURN_IN_PROGRESS: …` or an RPC failure).
    Failed(String),
}

impl From<crate::crew::NotAdmitted> for PromptTurnError {
    fn from(refused: crate::crew::NotAdmitted) -> Self {
        match refused {
            crate::crew::NotAdmitted::Paused(paused) => Self::Paused(paused),
            crate::crew::NotAdmitted::Ended(ended) => Self::Ended(ended),
        }
    }
}

impl PromptTurnError {
    /// The error code of [`Self::Stopped`].
    pub const STOPPED_CODE: &'static str = "TURN_STOPPED_BEFORE_SENT";
    pub const STOPPED_MESSAGE: &'static str = "This was stopped before it was sent.";

    /// Stable variant tag safe to log: unlike [`Self::into_message`] it never
    /// embeds a session id or manager error text.
    #[must_use]
    pub fn kind(&self) -> &'static str {
        match self {
            Self::NotOwned => "not_owned",
            Self::Busy { .. } => "busy",
            Self::Paused(_) => "paused",
            Self::Ended(_) => "ended",
            Self::CannotAsk(_) => "cannot_ask",
            Self::Stopped => "stopped",
            Self::Failed(_) => "failed",
        }
    }

    /// Plain-string form for the Tauri command boundary. `Busy` uses the
    /// stable `ACP_TURN_IN_PROGRESS` code the renderer queues on.
    #[must_use]
    pub fn into_message(self) -> String {
        match self {
            Self::NotOwned => "session does not belong to the supplied live agent".to_string(),
            Self::Busy { session_id, .. } => format!("ACP_TURN_IN_PROGRESS: session {session_id}"),
            Self::Paused(paused) => format!("{}: {paused}", crate::crew::PausedTurn::CODE),
            Self::Ended(ended) => format!("{}: {ended}", crate::crew::EndedChat::CODE),
            Self::CannotAsk(refusal) => {
                format!("{}: {refusal}", crate::crew::asking::CannotAsk::CODE)
            }
            Self::Stopped => format!("{}: {}", Self::STOPPED_CODE, Self::STOPPED_MESSAGE),
            Self::Failed(message) => message,
        }
    }
}

/// Say in the chat why a turn did not start, when nobody waits for the answer:
/// the host started it, or the client that did is gone. Both clients show it
/// above the composer and take the chat out of "working". Only for a refusal
/// that says something to a person.
pub(crate) fn tell_refused(
    acp: &AcpManager,
    agent: &AgentId,
    chat: &SessionId,
    error: &PromptTurnError,
) {
    let why = match error {
        PromptTurnError::CannotAsk(refusal) => refusal.to_string(),
        PromptTurnError::Stopped => PromptTurnError::STOPPED_MESSAGE.to_string(),
        PromptTurnError::Ended(ended) => ended.to_string(),
        _ => return,
    };
    tell(acp, agent, chat, why);
}

/// Say `why` in the chat, as [`tell_refused`] does.
pub(crate) fn tell(acp: &AcpManager, agent: &AgentId, chat: &SessionId, why: String) {
    let event = AcpErrorDetail::from(why).into_agent_error(agent.clone(), Some(chat.clone()));
    events::fan_out(
        acp.sinks(),
        Some(&chat.0),
        events::EVENT_AGENT_ERROR,
        &event,
    );
}

/// One `send_prompt` request, already parsed by the carrier.
pub struct PromptTurnRequest {
    pub agent_id: AgentId,
    pub session_id: SessionId,
    /// Blocks sent to the agent.
    pub content: Vec<ContentBlock>,
    /// Blocks persisted in the durable `user_prompt` (the display-side
    /// override, or `content` when there is none).
    pub record_content: Vec<ContentBlock>,
    /// Client turn id (`None` for callers that omit it: no dedupe). An empty
    /// string is normalized to `None` by [`accept_prompt_turn`].
    pub turn_id: Option<String>,
    pub origin: TurnOrigin,
}

/// Whether the host still wants a turn it starts, asked right before the agent
/// gets it: getting the chat ready can take many seconds.
pub(crate) type StillWanted = Arc<dyn Fn() -> bool + Send + Sync>;

/// What the host adds to a turn it starts.
#[derive(Default)]
pub(crate) struct HostPart {
    /// What the record of the turn says it was sent for.
    pub sent_for: Option<PromptOrigin>,
    pub still_wanted: Option<StillWanted>,
    /// Runs once the agent took the turn, right before its prompt is recorded:
    /// what it says stands before the first word of the turn. Dropped when the
    /// turn does not start.
    pub on_taken: Option<PromptAcceptHook>,
    /// The user's own words, when the user wrote this turn. The origin alone
    /// says less: the host also writes some that count as a person's.
    pub said: Option<String>,
    /// The user wrote it in a messenger on their phone.
    pub from_phone: Option<FromPhone>,
}

/// Holds the session turn claim while the prompt runs.
pub struct PromptClaim {
    relay: Arc<WsRelaySink>,
    session_id: String,
    turn_id: Option<String>,
    armed: bool,
}

impl PromptClaim {
    /// Terminal outcome after acceptance (ok, error, timeout, crash): record
    /// the turn as completed so a resend gets `accepted`, and release.
    fn complete(mut self) {
        if let Some(turn_id) = self.turn_id.as_deref() {
            self.relay
                .turn_watermark()
                .record_completed(&self.session_id, turn_id);
        } else {
            self.relay
                .turn_watermark()
                .release_claim(&self.session_id, None);
        }
        self.armed = false;
    }
}

impl Drop for PromptClaim {
    /// A prompt that never reached acceptance only releases the claim.
    fn drop(&mut self) {
        if self.armed {
            self.relay
                .turn_watermark()
                .release_claim(&self.session_id, self.turn_id.as_deref());
        }
    }
}

/// A prompt the driver accepted and is running. Most are no crew member's, so
/// what such a turn tells is boxed.
pub struct RunningPrompt {
    started: StartedPrompt,
    claim: PromptClaim,
    /// What the turn tells a crew member of its role, notes and place.
    telling: Option<Box<Telling>>,
    /// What the turn tells a crew member of its other chats.
    news: Option<Box<News>>,
    /// Finds what a crew member wrote into its notes.
    remembering: Option<Box<Remembering>>,
    /// What the user wrote for it, while a crew member answers.
    answering: Option<Box<Answering>>,
    /// Looks at the files that a crew member made.
    making: Option<Making>,
}

pub enum PromptAdmission {
    Running(RunningPrompt),
    Receipt(PromptReply),
}

/// Claim the turn and start the prompt on the driver. Returns once the driver
/// accepted it AND the accepted `user_prompt` is durable (a flush failure is
/// logged and does not unwind the accepted turn).
pub async fn accept_prompt_turn(
    acp: &Arc<AcpManager>,
    relay: &Arc<WsRelaySink>,
    request: PromptTurnRequest,
) -> Result<PromptAdmission, PromptTurnError> {
    accept_turn_for(acp, relay, request, None).await
}

/// [`accept_prompt_turn`] for what the user typed in the chat.
pub(crate) async fn accept_typed_turn(
    acp: &Arc<AcpManager>,
    relay: &Arc<WsRelaySink>,
    mut request: PromptTurnRequest,
) -> Result<PromptAdmission, PromptTurnError> {
    if let Some(crew) = crate::crew::installed() {
        crew.mark_proposed(&request.session_id.0, &mut request.content);
        crew.mark_proposed(&request.session_id.0, &mut request.record_content);
    }
    let part = HostPart {
        said: Some(typed(&request.record_content)),
        ..HostPart::default()
    };
    accept_host_turn(acp, relay, request, part).await
}

/// [`accept_prompt_turn`] for a turn whose record says what the host sent it
/// for. Only the crew passes `sent_for`: nothing a client sends, its turn id
/// included, can make its own turn look like one of these.
pub(crate) async fn accept_turn_for(
    acp: &Arc<AcpManager>,
    relay: &Arc<WsRelaySink>,
    request: PromptTurnRequest,
    sent_for: Option<PromptOrigin>,
) -> Result<PromptAdmission, PromptTurnError> {
    let part = HostPart {
        sent_for,
        ..HostPart::default()
    };
    accept_host_turn(acp, relay, request, part).await
}

/// [`accept_turn_for`] with everything the host may add. The turn ends as
/// [`PromptTurnError::Stopped`] when it is not `still_wanted` once the chat is
/// ready for it.
pub(crate) async fn accept_host_turn(
    acp: &Arc<AcpManager>,
    relay: &Arc<WsRelaySink>,
    request: PromptTurnRequest,
    part: HostPart,
) -> Result<PromptAdmission, PromptTurnError> {
    let PromptTurnRequest {
        agent_id,
        session_id,
        content,
        record_content,
        turn_id,
        origin,
    } = request;
    // An empty `turnId` names no turn: treat it exactly like an omitted one
    // (no dedupe, nothing recorded) rather than claiming a turn called "".
    let turn_id = turn_id.filter(|id| !id.is_empty());

    // Before the agent is asked anything: from here on it is not stopped for
    // being idle, or it is gone and the question below fails.
    let turns = acp.starting_turns();
    let named = turn_id.as_deref();
    let first_try = named.and_then(|turn| turns.find(&session_id.0, turn));
    let starting = turns.begin(&agent_id, &session_id.0, named);

    match acp.owns_session(&agent_id, session_id.clone()).await {
        Ok(true) => {}
        Ok(false) => return Err(PromptTurnError::NotOwned),
        Err(error) => return Err(PromptTurnError::Failed(error)),
    }

    // Refused here, the turn never was: nothing is claimed yet.
    if let Some(crew) = crate::crew::installed() {
        crew.admit_turn_at(&session_id.0, origin, super::store::unix_ms())?;
    }
    // Held until the chat has the turn. A chat of a member that works elsewhere
    // is busy for the host, and whoever starts this tries it again. What goes on
    // after an account limit had its place already, and nobody tries it again.
    let after_limit = named.is_some_and(is_notice_turn);
    let _place = match origin {
        TurnOrigin::User => None,
        TurnOrigin::Host if after_limit => None,
        TurnOrigin::Host => {
            let place = crate::crew::rooms::place_for_turn_in(&session_id.0);
            place.map_err(|_| PromptTurnError::Busy {
                session_id: session_id.0.clone(),
                keeps_app: false,
            })?
        }
    };

    // After a host restart the completed turns exist only on disk: restore
    // them before claiming, or a resend of a completed turn would run again.
    if turn_id.is_some() {
        relay
            .ensure_turns_restored(&session_id.0)
            .await
            .map_err(PromptTurnError::Failed)?;
    }

    match relay
        .turn_watermark()
        .claim_turn(session_id.0.as_str(), turn_id.as_deref())
    {
        TurnClaim::Claimed => {}
        // A same-turn resend is only meaningful when the client named the
        // turn; a turnless duplicate is just another prompt while busy.
        TurnClaim::DuplicateInFlight if turn_id.is_some() => {
            // The first try may still be refused; then this one is too.
            if let Some(first) = first_try {
                if let Some(error) = first.refusal().await {
                    return Err(error);
                }
            }
            debug!(
                "[prompt] resend of in-flight turn acknowledged (session {})",
                crate::logging::redact_session_id(&session_id.0)
            );
            return Ok(PromptAdmission::Receipt(PromptReply::receipt(
                ReceiptKind::InProgress,
            )));
        }
        TurnClaim::Completed => {
            debug!(
                "[prompt] resend of completed turn acknowledged (session {})",
                crate::logging::redact_session_id(&session_id.0)
            );
            return Ok(PromptAdmission::Receipt(PromptReply::receipt(
                ReceiptKind::Accepted,
            )));
        }
        TurnClaim::DuplicateInFlight | TurnClaim::Busy => {
            return Err(PromptTurnError::Busy {
                session_id: session_id.0,
                keeps_app: false,
            });
        }
    }
    let claim = PromptClaim {
        relay: Arc::clone(relay),
        session_id: session_id.0.clone(),
        turn_id: turn_id.clone(),
        armed: true,
    };
    // With the claim held: a first try notes the Stop before it lets go. Only
    // for a client's turn: the host may send updates that still wait again
    // under the same id.
    let is_resend = |turn| turns.was_stopped(&claim.session_id, turn);
    if origin == TurnOrigin::User && named.is_some_and(is_resend) {
        return Err(PromptTurnError::Stopped);
    }

    // Everything from here on is non-cancellable. The driver may accept the
    // prompt at any point inside `start_prompt` (and sequence the durable
    // `user_prompt` on its own thread) even if the carrier drops this future
    // (peer gone, read task aborted) before the call returns; releasing the
    // claim then would treat a running turn as rejected and let a same-`turnId`
    // resend start a second one. So the ephemeral probe, `start_prompt`, the
    // durable flush and the claim handoff all run in a detached task that
    // OWNS the claim and reports the outcome through a oneshot. A rejected
    // start drops the claim (released, not completed). When the caller is gone
    // after a successful start, the task drives the turn to its terminal
    // outcome itself, so the claim is recorded completed exactly once and a
    // resend sees `in_progress` until then.
    let (accepted_tx, accepted_rx) = oneshot::channel::<Result<RunningPrompt, PromptTurnError>>();
    let acp = Arc::clone(acp);
    let relay = Arc::clone(relay);
    tokio::spawn(async move {
        let (agent, chat) = (agent_id.clone(), session_id.clone());
        let outcome = start_claimed_prompt(
            &acp,
            &relay,
            claim,
            &starting,
            agent_id,
            session_id,
            content,
            record_content,
            turn_id,
            origin,
            part,
        )
        .await;
        let refused = outcome.as_ref().err().cloned();
        let heard = refused.as_ref().is_some_and(|error| starting.refuse(error));
        let unheard = match accepted_tx.send(outcome) {
            Ok(()) => false,
            Err(Ok(running)) => {
                let _ = complete_prompt_turn(&acp, running).await;
                return;
            }
            Err(Err(_)) => !heard,
        };
        let by_host = origin == TurnOrigin::Host;
        match refused {
            Some(PromptTurnError::Stopped) if by_host => {}
            // Whoever sent it tells the clients itself.
            Some(_) if after_limit => {}
            Some(error) if by_host || unheard => tell_refused(&acp, &agent, &chat, &error),
            _ => {}
        }
    });
    match accepted_rx.await {
        Ok(Ok(running)) => Ok(PromptAdmission::Running(running)),
        Ok(Err(error)) => Err(error),
        Err(_) => Err(PromptTurnError::Failed(
            "prompt acceptance task ended unexpectedly".to_string(),
        )),
    }
}

/// Body of the detached acceptance task: start the prompt on the driver and,
/// for durable sessions, flush the accepted `user_prompt`. Owns `claim`; any
/// early return drops it (releasing the claim of a prompt that was never
/// accepted).
#[allow(clippy::too_many_arguments)]
async fn start_claimed_prompt(
    acp: &Arc<AcpManager>,
    relay: &Arc<WsRelaySink>,
    claim: PromptClaim,
    starting: &StartingTurn,
    agent_id: AgentId,
    session_id: SessionId,
    mut content: Vec<ContentBlock>,
    record_content: Vec<ContentBlock>,
    turn_id: Option<String>,
    origin: TurnOrigin,
    part: HostPart,
) -> Result<RunningPrompt, PromptTurnError> {
    let HostPart {
        sent_for,
        still_wanted,
        on_taken,
        said,
        from_phone,
    } = part;
    let ephemeral = acp
        .is_ephemeral_session(&agent_id, session_id.clone())
        .await
        .map_err(PromptTurnError::Failed)?;

    let ready = async {
        // First: the crew goes by what the chat is set to, and may reopen it.
        acp.options_restored(&agent_id, &session_id)
            .await
            .map_err(PromptTurnError::Failed)?;
        let turn = turn_id.as_deref();
        crate::crew::rooms::turn_begins(&session_id.0, turn, origin);
        crate::crew::picks::before_turn(acp, &agent_id, &session_id, turn, origin).await?;
        crate::crew::asking::before_turn(acp, &agent_id, &session_id, turn, origin)
            .await
            .map_err(PromptTurnError::CannotAsk)
    };
    let ready_there = async {
        let ready = ready.await;
        (ready, acp.owns_session(&agent_id, session_id.clone()).await)
    };
    // Dropping the switch halfway is safe: the crew noted what it was doing.
    let (ready, owns) = tokio::select! {
        biased;
        () = starting.stopped() => return Err(starting.end_stopped()),
        ready = ready_there => ready,
    };
    if starting.is_stopped() {
        return Err(starting.end_stopped());
    }
    // The chat went to another agent meanwhile. What kept this one from getting
    // ready then says nothing about the chat.
    if owns == Ok(false) {
        return Err(PromptTurnError::NotOwned);
    }
    let _asks = ready?;
    let after_limit = turn_id.as_deref().is_some_and(is_notice_turn);
    // Again: the chat may just have been reopened, and a person may have paused
    // the member or lowered its level meanwhile.
    let (telling, remembering, answering, making) = match crate::crew::installed() {
        None => (None, None, None, None),
        Some(crew) => match crew.admit_turn_at(&session_id.0, origin, super::store::unix_ms())? {
            None => (None, None, None, None),
            Some(admitted) => {
                let session = AgentSession::of(acp, &agent_id);
                let earlier = turn_id.as_deref();
                let earlier = earlier.and_then(|turn| goes_on_with(&session_id.0, turn, origin));
                let cut_off = earlier.as_deref().filter(|_| after_limit);
                let turn = turn_id.as_deref();
                let answering = crew.answers(&session_id.0, turn, cut_off, said.as_deref());
                if said.is_some() {
                    crew.user_presses(&session_id.0, &record_content);
                }
                let making = crew.makes(&admitted, turn, earlier.as_deref());
                let remembering = crew.remembers(admitted.clone(), turn_id.clone(), earlier);
                let remembering = remembering.await;
                let telling =
                    crew.tell(admitted, session, is_command(&content), from_phone.as_ref());
                let telling = telling.await;
                (telling, remembering, Some(answering), making)
            }
        },
    };
    // Hidden blocks: `record_content`, what the transcript shows, stays as sent.
    if let Some(text) = telling.as_ref().and_then(|telling| telling.text.clone()) {
        content.push(ContentBlock::Text(TextContent::new(text)));
    }
    if telling.as_ref().is_some_and(Telling::is_whole) {
        let before = crate::crew::another_ai::said_before(acp, &session_id.0).await;
        content.extend(before.map(|text| ContentBlock::Text(TextContent::new(text))));
    }
    if still_wanted.is_some_and(|wanted| !wanted()) {
        if let Some(remembering) = remembering {
            remembering.never_began();
        }
        return Err(PromptTurnError::Stopped);
    }
    // Here, with the claim held: no other turn of the chat can be told the same.
    // One that goes on after an account limit is still the answer that the turn
    // before it began, which was told.
    // A command may reach the agent without the blocks around it: the turn after
    // it is told then.
    let goes_bare = !after_limit && is_command(&content);
    let news = match (ephemeral || goes_bare, after_limit) {
        (true, _) => None,
        (false, true) => news_of_cut_off(&session_id.0),
        (false, false) => news_for(&session_id.0),
    };
    let knows = news.as_ref().and_then(|news| news.knows.as_ref());
    if let Some(knows) = knows {
        content.push(ContentBlock::Text(TextContent::new(knows.text.clone())));
    }
    if origin == TurnOrigin::User && !ephemeral && !goes_bare {
        if let Some(job) = crate::crew::rooms::job_in(&session_id.0, turn_id.as_deref()) {
            content.push(ContentBlock::Text(TextContent::new(job)));
        }
    }
    let begins = crate::crew::rooms::Starting::of(&session_id.0, turn_id.as_deref());
    let begins = match begins {
        Ok(begins) => begins,
        Err(error) => {
            if let Some(remembering) = remembering {
                remembering.never_began();
            }
            return Err(PromptTurnError::Failed(error));
        }
    };
    starting.hand_over();

    // Durable `user_prompt`: sequenced + fanned out on the driver thread the
    // moment the driver accepts (never before, never after a chunk of its
    // turn). Ephemeral sessions have no durable history, so no record.
    let record: Option<PromptAcceptHook> = (!ephemeral).then(|| {
        let mut payload = json!({
            "agentId": agent_id.clone(),
            "sessionId": session_id.clone(),
            "turnId": turn_id.clone(),
            "content": record_content,
        });
        if let Some(sent_for) = sent_for {
            payload["origin"] = json!(sent_for);
        }
        if let Some(from) = from_phone {
            payload["via"] = json!(from.kind.id());
        }
        if let Some(knows) = knows {
            payload["knows"] = json!(knows);
        }
        let relay = Arc::clone(relay);
        let sinks = acp.sinks().to_vec();
        let sid = session_id.0.clone();
        let accepted_turn_id = turn_id.clone();
        Box::new(move || {
            relay.record_user_prompt(&sid, payload);
            for sink in &sinks {
                sink.note_prompt_accepted(&sid, accepted_turn_id.as_deref(), origin);
            }
        }) as PromptAcceptHook
    });
    let on_accept = match (on_taken, record) {
        (Some(taken), Some(record)) => Some(Box::new(move || {
            taken();
            record();
        }) as PromptAcceptHook),
        (taken, record) => taken.or(record),
    };

    let started = acp
        .start_prompt(&agent_id, session_id.clone(), content, turn_id, on_accept)
        .await;
    let started = match started {
        Ok(started) => started,
        Err(error) => {
            if let Some(remembering) = remembering {
                remembering.never_began();
            }
            return Err(PromptTurnError::Failed(error));
        }
    };
    if let Some(begins) = begins {
        begins.began();
    }
    // A Stop that reached the driver just before the prompt ended nothing. The
    // claim is still held, so this is the turn it meant.
    if starting.is_stopped()
        && acp
            .cancel_prompt(&agent_id, session_id.clone())
            .await
            .is_err()
    {
        warn!(
            "[prompt] a stopped turn did not take the cancel (session {})",
            crate::logging::redact_session_id(&session_id.0)
        );
    }
    if origin == TurnOrigin::User {
        crate::telemetry::user_turn();
    }

    // The record was sequenced and enqueued, so a flush failure must not
    // unwind the accepted turn. The error text may embed the raw session
    // id/path, so only the redacted id is logged.
    if !ephemeral {
        if relay.flush_prompt_record(&session_id.0).await.is_err() {
            warn!(
                "[prompt] failed to flush accepted user_prompt for session {}",
                crate::logging::redact_session_id(&session_id.0)
            );
        }
        // Also after a failed flush: the writer may have applied the prompt
        // before the failure (e.g. only the index write failed). Every chat
        // list refetches the index: its activity time moved (and the first
        // prompt titled it).
        relay.notify_prompt_recorded(&session_id.0);
    }
    Ok(RunningPrompt {
        started,
        claim,
        telling: telling.map(Box::new),
        news: news.map(Box::new),
        remembering: remembering.map(Box::new),
        answering: answering.map(Box::new),
        making,
    })
}

/// Whether the agent may take this prompt as one of its own commands.
fn is_command(content: &[ContentBlock]) -> bool {
    let Some(ContentBlock::Text(first)) = content.first() else {
        return false;
    };
    crate::acp::slash::is_command(&first.text)
}

/// Wait for the accepted turn and release its claim on ANY terminal outcome
/// (stop reason, RPC error, timeout, crash).
pub async fn complete_prompt_turn(
    acp: &Arc<AcpManager>,
    running: RunningPrompt,
) -> Result<StopReason, String> {
    let RunningPrompt {
        started,
        claim,
        telling,
        news,
        remembering,
        answering,
        making,
    } = running;
    let has_no_id = claim.turn_id.is_none();
    let chat = claim.session_id.clone();
    let result = acp.wait_prompt(started).await;
    // Before the claim goes: the next turn is not told the same. Every other end
    // leaves open what the session kept of the prompt.
    let is_well = matches!(result, Ok(StopReason::EndTurn));
    match news {
        Some(news) if is_well => news.told(),
        Some(news) => news.cut_off(),
        None => {}
    }
    if let Some(telling) = telling.filter(|_| is_well) {
        telling.told();
    }
    match answering {
        Some(answering) if is_well => answering.end(),
        cut_off => drop(cut_off),
    }
    // However it ended: what was written stays written. Before the claim goes,
    // so the next turn of the chat gets none of it.
    if let Some(remembering) = remembering {
        remembering.end().await;
    }
    claim.complete();
    // The end of a turn with an id was told before the claim went, and what
    // waited for a member then found its chat still taken.
    let is_members =
        crate::crew::installed().is_some_and(|crew| crew.member_of_chat(&chat).is_some());
    if has_no_id || is_members {
        for sink in acp.sinks() {
            sink.note_turn_claim_released(&chat);
        }
    }
    Making::over(making);
    crate::crew::picks::close_for_apps(acp, &chat);
    result
}

/// Accept + wait in one call (the desktop command shape).
pub async fn run_prompt_turn(
    acp: &Arc<AcpManager>,
    relay: &Arc<WsRelaySink>,
    request: PromptTurnRequest,
) -> Result<PromptReply, PromptTurnError> {
    match accept_prompt_turn(acp, relay, request).await? {
        PromptAdmission::Receipt(reply) => Ok(reply),
        PromptAdmission::Running(running) => complete_prompt_turn(acp, running)
            .await
            .map(PromptReply::Stop)
            .map_err(PromptTurnError::Failed),
    }
}
