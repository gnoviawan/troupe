//! Queue an edited draft through shared user-prompt admission once the old
//! turn finishes. The edit waits in the request ledger, for at most a day,
//! while its chat is busy, refuses the turn or has no agent: a rejected tool
//! does not finish its turn yet, and an agent that stopped comes back with
//! its chat. A person opens their chat with the member, but hardly ever the
//! one it has for a group, so that one is reopened for the edit. One task per
//! chat sends its edits in the order they were answered and records each
//! outcome (`followUp`), so one that never went out is visible instead of
//! silently dropped. After a restart [`resume_queued`] goes on with what is
//! still queued. The turn id is the same each time, so a chat that already
//! took an edit does not run it again. A turn the crew starts in that chat,
//! for a group, a routine or an idea, waits for the edit. A member that cannot
//! ask first and a Stop end the edit at once; a member whose agent did not
//! take the asking mode just now is told once and tried again.
//!
//! A member that is asked to look again (`super::requests::ToLookAgain`) gets
//! that turn the same way.
use std::sync::Arc;
use std::time::Duration;

use agent_client_protocol::schema::v1::{ContentBlock, TextContent};
use tokio::runtime::Handle;
use tokio::time::Instant;

use super::open_agents::NoRoom;
use super::requests::{ApprovalRequest, FollowUp, MAX_EDIT_AGE_MS};
use super::seats::Stand;
use super::store::now_ms;
use super::CrewStore;
use crate::acp::chat_turn::{owner_for_send, RecoverError};
use crate::acp::{AcpManager, SessionId};
use crate::web::prompt_turn::{accept_prompt_turn, complete_prompt_turn, tell, tell_refused, PromptAdmission, PromptTurnError, PromptTurnRequest, TurnOrigin};
use crate::web::WsRelaySink;

/// Starts the id of the turn that hands the user's version over, or asks the
/// member to look again: "crew-edit-<request>" and "crew-edit-<request>~<when>".
pub(super) const EDIT_TURN: &str = "crew-edit-";
const CHECK_MARK: char = '~';
const RETRY: Duration = Duration::from_millis(250);
/// Longest wait between two tries.
const MAX_RETRY: Duration = Duration::from_secs(5);
/// The same while the agent does not take the mode the turn needs.
const MAX_MODE_RETRY: Duration = Duration::from_secs(60);
/// When a chat that did not open, or refused the edit, is opened again. An
/// agent starts each time.
const OPEN_RETRY: Duration = Duration::from_secs(5 * 60);
/// The same when there was no free place for its agent.
const PLACE_RETRY: Duration = Duration::from_secs(30);

/// How the turn begins that hands the user's version over.
pub(super) const EDIT_OPENS: &str = "Use this version instead of what you drafted:";

pub fn edit_text(text: &str) -> String {
    format!("{EDIT_OPENS}\n\n{text}")
}

/// What the member is told, and what the chat shows of it.
pub(super) struct FollowUpPrompt {
    pub(super) told: String,
    pub(super) shown: String,
}

impl FollowUpPrompt {
    pub(super) fn of_edit(text: &str) -> Self {
        let told = edit_text(text);
        Self { shown: told.clone(), told }
    }
}

fn turn_of(entry: &ApprovalRequest) -> String {
    let id = &entry.request_id;
    match entry.answer.as_ref().and_then(|answer| answer.check_at) {
        Some(at) => format!("{EDIT_TURN}{id}{CHECK_MARK}{at}"),
        None => format!("{EDIT_TURN}{id}"),
    }
}

/// The request that the turn `turn` is about, for one of [`EDIT_TURN`].
pub(super) fn request_of(turn: &str) -> Option<&str> {
    let request = turn.strip_prefix(EDIT_TURN)?;
    Some(request.split_once(CHECK_MARK).map_or(request, |(request, _)| request))
}

/// Whether `turn` asks the member to look again. Its words are the host's.
pub(super) fn is_check(turn: &str) -> bool {
    turn.strip_prefix(EDIT_TURN).is_some_and(|request| request.contains(CHECK_MARK))
}

/// Send the edit or check that was just recorded for chat `session`.
pub fn queue_edit(acp: &Arc<AcpManager>, relay: &Arc<WsRelaySink>, store: &Arc<CrewStore>, session: &str) {
    log::info!("[crew-approvals] follow-up queued");
    send_edits(acp, relay, store, session, &Handle::current());
}

/// Boot: send each edit the last host still had queued, once its chat has a
/// live agent again. Ledger copies that this start set aside are looked at
/// again when their edits are too old to send.
pub fn resume_queued(acp: &Arc<AcpManager>, relay: &Arc<WsRelaySink>, store: &Arc<CrewStore>, handle: &Handle) {
    let history = acp.persistence();
    for session in store.requests.chats_with_queued_edits() {
        if history.as_ref().is_some_and(|history| history.is_gone(&session)) {
            store.requests.chat_deleted(&session);
        } else {
            log::info!("[crew-approvals] follow-up(s) wait for their chat after the restart");
            send_edits(acp, relay, store, &session, handle);
        }
    }
    let store = Arc::clone(store);
    handle.spawn(async move {
        tokio::time::sleep(Duration::from_millis(MAX_EDIT_AGE_MS + 60_000)).await;
        store.requests.drop_old_copies();
    });
}

/// Send the queued edits of chat `session`, unless a task already does.
fn send_edits(acp: &Arc<AcpManager>, relay: &Arc<WsRelaySink>, store: &Arc<CrewStore>, session: &str, handle: &Handle) {
    if !store.requests.claim_edits(session) { return; }
    let (acp, relay, store, session) = (Arc::clone(acp), Arc::clone(relay), Arc::clone(store), session.to_string());
    handle.spawn(async move {
        while let Some((entry, prompt)) = store.requests.next_edit(&session) {
            let Some(outcome) = deliver(&acp, &relay, &store, &entry, &prompt).await else { continue };
            if outcome == FollowUp::NotDelivered {
                log::warn!("[crew-approvals] follow-up gave up; its chat did not take it");
            }
            store.requests.set_follow_up(&entry, outcome);
        }
        chat_freed(&acp, &session);
    });
}

/// No edit holds up the crew's turns in chat `session` any more: its queue
/// looks again now, not at its next round.
fn chat_freed(acp: &AcpManager, session: &str) {
    for sink in acp.sinks() { sink.note_turn_claim_released(session); }
}

/// The chat refuses the edit for now: the crew's turns there go first.
fn let_others_go(acp: &AcpManager, store: &CrewStore, session: &str, why: &str) {
    store.requests.edit_refused(session);
    chat_freed(acp, session);
    log::warn!("[crew-approvals] follow-up refused ({why}); it is tried again");
}

/// Whether `session` is a chat that takes turns and that nobody opens by hand.
fn is_opened_for_edits(store: &CrewStore, session: &str) -> bool {
    store.seat(session).is_some_and(|seat| seat.stand == Stand::Open && !seat.place.is_personal())
}

/// Gives `chat` an agent again, when there is a free place for it.
async fn open_for_an_edit(acp: &AcpManager, store: &CrewStore, chat: &SessionId) -> Result<(), RecoverError> {
    let _room = store.room_of_chat(acp, &chat.0).await.map_err(|NoRoom| RecoverError::NoRoom)?;
    owner_for_send(acp, chat).await?;
    store.failed_opens.forget(&chat.0);
    Ok(())
}

/// Hand the edit to its chat as soon as the chat can take a turn. `None` when
/// the edit stopped being queued meanwhile. Nothing is decided before the
/// edit's time is over, so a host that stops leaves it queued.
async fn deliver(acp: &Arc<AcpManager>, relay: &Arc<WsRelaySink>, store: &CrewStore, entry: &ApprovalRequest, prompt: &FollowUpPrompt) -> Option<FollowUp> {
    let block = |text: &str| vec![ContentBlock::Text(TextContent::new(text.to_string()))];
    let session_id = SessionId(entry.session_id.clone());
    let deadline = entry.edit_deadline().unwrap_or(0);
    let mut refused = false;
    let mut told = false;
    let mut delay = RETRY;
    let mut open_at = Instant::now();
    loop {
        let mut max_delay = MAX_RETRY;
        let owner = crate::acp::chat_turn::live_owner(acp, &session_id).await;
        // Right before the edit goes out: meanwhile its chat may be deleted,
        // or its time over, as after the host slept.
        if !store.requests.is_still_queued(entry) { return None; }
        // The chat of one who left goes on as a quick chat, and nobody there has
        // this to look at.
        if is_check(&turn_of(entry)) && store.member_working_in(&entry.session_id).is_none() {
            return Some(FollowUp::NotDelivered);
        }
        let left = deadline.saturating_sub(now_ms());
        if left == 0 { return Some(FollowUp::NotDelivered); }
        if owner.is_none() && open_at <= Instant::now() && is_opened_for_edits(store, &entry.session_id) {
            match open_for_an_edit(acp, store, &session_id).await {
                // The next try finds it.
                Ok(()) => {
                    delay = RETRY;
                    if refused { open_at = Instant::now() + OPEN_RETRY; }
                }
                // The work the edit belongs to cannot go on.
                Err(RecoverError::SessionGone) => return Some(FollowUp::NotDelivered),
                Err(RecoverError::NoRoom) => open_at = Instant::now() + PLACE_RETRY,
                Err(RecoverError::NotRestored | RecoverError::Failed(_)) => {
                    open_at = Instant::now() + OPEN_RETRY;
                    if !refused {
                        refused = true;
                        let_others_go(acp, store, &entry.session_id, "not_opened");
                    }
                }
            }
        }
        // While the host moves the chat to another account, the next turn is
        // the one that goes on with the interrupted work.
        if let Some(agent_id) = owner.filter(|_| !acp.is_host_moving(&entry.session_id)) {
            let request = PromptTurnRequest {
                agent_id: agent_id.clone(), session_id: session_id.clone(),
                content: block(&prompt.told), record_content: block(&prompt.shown),
                turn_id: Some(turn_of(entry)), origin: TurnOrigin::User,
            };
            match accept_prompt_turn(acp, relay, request).await {
                Ok(PromptAdmission::Running(running)) => {
                    // The chat took it: say so now, not when a long turn ends.
                    let acp = Arc::clone(acp);
                    tokio::spawn(async move {
                        if complete_prompt_turn(&acp, running).await.is_err() {
                            log::warn!("[crew-approvals] follow-up turn failed");
                        }
                    });
                    return Some(FollowUp::Delivered);
                }
                Ok(PromptAdmission::Receipt(_)) => return Some(FollowUp::Delivered),
                // Another agent takes the chat over; it is found by the next try.
                Err(PromptTurnError::NotOwned) => {}
                Err(PromptTurnError::CannotAsk(refusal)) if refusal.may_pass() => {
                    max_delay = MAX_MODE_RETRY;
                    open_at = Instant::now() + OPEN_RETRY;
                    if !told {
                        told = true;
                        tell(acp, &agent_id, &session_id, refusal.tried_again());
                    }
                    if !refused {
                        refused = true;
                        let_others_go(acp, store, &entry.session_id, "cannot_ask");
                    }
                }
                // Final: another try would only say the same in the chat again,
                // and nobody expects a stopped message to go out later.
                Err(
                    error @ (PromptTurnError::CannotAsk(_)
                    | PromptTurnError::Stopped
                    | PromptTurnError::Ended(_)),
                ) => {
                    tell_refused(acp, &agent_id, &session_id, &error);
                    log::warn!("[crew-approvals] follow-up is not sent ({})", error.kind());
                    return Some(FollowUp::NotDelivered);
                }
                Err(error) if crate::acp::chat_turn::is_busy(&error) => {}
                Err(error) => {
                    open_at = Instant::now() + OPEN_RETRY;
                    if !refused {
                        refused = true;
                        let_others_go(acp, store, &entry.session_id, error.kind());
                    }
                }
            }
        }
        tokio::time::sleep(delay.min(Duration::from_millis(left))).await;
        delay = (delay * 2).min(max_delay);
    }
}

#[cfg(test)]
#[path = "follow_up_tests.rs"]
pub(super) mod tests;
