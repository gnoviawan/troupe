//! A `/ws` snapshot is the session log after a stale cursor, a new epoch, or a
//! sequence hole. The client advances its cursor to the snapshot watermark
//! (`client::ws`). This installs the events into the chat, so a watermark
//! from the log being replaced cannot drop them.
//!
//! Prompt replies that the socket lost stay open and go out again on the
//! resend ladder, and again when the link is live. Port of
//! `installTransportRecovery` and `setReconnecting` in the React store.

use model::log_ids::{redact_in, redact_session_id};
use std::collections::BTreeMap;

use client::link::Status;
use model::acp::turn::TurnEnd;
use model::acp::types::Replaying;
use model::acp::{Event, HistoryPayload, PayloadMetadata};
use serde_json::Value;
use troupe_protocol::ws::{SessionSnapshotEvent, WsError, WsEvent, WsEventType};

use crate::State;

/// The React copy for a live-only recovery (`installTransportRecovery`).
pub(crate) const DEGRADED_RECOVERY: &str =
    "This session could not be fully re-synced; events emitted while disconnected may be missing.";

/// Records spliced in from the session a chat switched away from. A snapshot
/// of this session does not replace them.
const SPLICE: &str = "switch-splice:";

impl State {
    /// Install `snapshot` into the chat: transcript, turn, and watermark.
    pub(crate) fn install_snapshot(&mut self, snapshot: SessionSnapshotEvent) {
        let session_id = snapshot.session_id.clone();
        let pending_permissions = snapshot.pending_permissions.clone();
        let pending_questions = snapshot.pending_questions.clone();
        let pending_elicitations = snapshot.pending_elicitations.clone();
        self.comu_recovered(&session_id, snapshot.comu_state.as_ref());
        self.replay_mcp_installs(&session_id, snapshot.pending_mcp_installs.clone());
        // Before the fold, so a snapshot with no chat still holds the prompts.
        // The fold puts the pre-snapshot prompts back, so the host lists are applied again after.
        self.replay_pending_permissions(&session_id, pending_permissions.clone());
        self.replay_pending_consents(&session_id, snapshot.pending_consents.clone());
        self.replay_pending_questions(&session_id, pending_questions.clone());
        self.replay_pending_elicitations(&session_id, pending_elicitations.clone());
        if !self.session.chat.acp.sessions.contains_key(&session_id) {
            log::warn!(
                "[chat] snapshot for {session_id} has no chat; {} events were not installed",
                snapshot.events.len(),
                session_id = redact_session_id(&session_id)
            );
            return;
        }
        // The client subscribed this session. Events apply only for a chat the
        // app follows.
        self.session.chat.loaded.insert(session_id.clone());
        log::info!(
            "[chat] installed snapshot for {session_id}: {} events, watermark {}",
            snapshot.events.len(),
            snapshot.watermark,
            session_id = redact_session_id(&session_id)
        );
        if !snapshot.events.is_empty() {
            self.snapshot_overtakes_reopen(&session_id);
            self.install_snapshot_events(&session_id, snapshot.events);
        }
        // The fold puts this chat's old prompts back. The host lists are the authority.
        self.replay_pending_permissions(&session_id, pending_permissions);
        self.replay_pending_questions(&session_id, pending_questions);
        self.replay_pending_elicitations(&session_id, pending_elicitations);
        if snapshot.pending_elicitations.is_some() {
            self.session.chat.acp.note_listed_requests(&session_id, snapshot.watermark);
        }
        self.note_snapshot_watermark(&session_id, snapshot.watermark);
        if self.session.chat.acp.prompt_command_states.contains_key(&session_id) {
            self.acp_step(Event::ResendPendingPrompts(Some(session_id.clone())));
        }
        self.clear_degraded_note(&session_id);
    }

    /// A live-only host cannot replay what the client missed.
    pub(crate) fn session_degraded(&mut self, session_id: &str) {
        log::warn!("[chat] session {session_id} recovered live-only; events while disconnected may be missing", session_id = redact_session_id(&session_id));
        let Some(session) = self.session.chat.acp.sessions.get_mut(session_id) else {
            return;
        };
        session.last_error = Some(Some(DEGRADED_RECOVERY.to_owned()));
        session.last_error_code = Some(None);
        session.last_error_data = None;
    }

    /// The host refused the session. The transcript stays; the chat says why.
    pub(crate) fn session_lost(&mut self, session_id: &str, error: &WsError) {
        log::warn!("[chat] session {session_id} was refused: {}: {}", error.code, redact_in(&error.message, &session_id), session_id = redact_session_id(&session_id));
        let Some(session) = self.session.chat.acp.sessions.get_mut(session_id) else {
            return;
        };
        let note = if error.message.is_empty() {
            format!("The host refused this chat ({})", error.code)
        } else {
            error.message.clone()
        };
        session.last_error = Some(Some(note));
        session.last_error_code = Some(None);
        session.last_error_data = None;
    }

    /// The link left or returned. A prompt waiting to be confirmed waits out
    /// the drop, then goes out again when the link is live. A halt does not
    /// resend: the host is not taking commands.
    pub(crate) fn note_link_status(&mut self, previous: &Status) {
        let next = self.session.status.clone();
        // Host-offline holds prompts the same way a reconnect does. The retry
        // then goes HostOffline -> Connecting -> Live, so the resend has to
        // see Connecting as well as HostOffline.
        let holding = |status: &Status| matches!(status, Status::Reconnecting { .. } | Status::HostOffline);
        let returned = holding(previous) || matches!(previous, Status::Connecting);
        if holding(&next) && !holding(previous) {
            log::info!("[chat] the link is down; prompts wait to be confirmed");
            self.acp_step(Event::TransportReconnecting(true));
        } else if next == Status::Live && returned {
            log::info!("[chat] the link is live; resending prompts that lost their reply");
            self.acp_step(Event::TransportReconnecting(false));
            self.acp_step(Event::ResendPendingPrompts(None));
        } else if matches!(next, Status::Halted { .. } | Status::Stopped)
            && !matches!(previous, Status::Halted { .. } | Status::Stopped)
        {
            self.acp_step(Event::TransportReconnecting(false));
        }
    }

    fn install_snapshot_events(&mut self, session_id: &str, mut events: Vec<WsEvent>) {
        let turn_id = self.session.chat.acp.book.active_wire_turns.get(session_id).cloned();
        let turn = self.session.chat.acp.sessions.get(session_id).map(|session| (session.active_turn, session.open_turn_id.clone()));
        let (was_active, open_turn_id) = turn.unwrap_or_default();
        let agent_id = self.session.chat.acp.sessions.get(session_id).map(|session| session.agent_id.clone());
        let agent_status = agent_id.as_ref().and_then(|id| self.session.chat.acp.agent_status.get(id).cloned());
        let permissions = self.session.chat.acp.pending_permissions.clone();
        let questions = self.session.chat.acp.pending_questions.clone();
        let elicitations = self.session.chat.acp.pending_elicitations.clone();

        // A prompt the host hasn't got or refused is not in its log. Its message stays, and one that
        // waits keeps its turn open until the host answers.
        let mut unheard = self.session.chat.acp.unheard_prompts(session_id, |turn_id| {
            events.iter().any(|event| {
                matches!(event.kind, WsEventType::UserPrompt | WsEventType::PromptComplete)
                    && event.payload.get("turnId").and_then(Value::as_str) == Some(turn_id)
            })
        });

        // The watermark belongs to the log this snapshot replaces. Leaving it
        // in place drops every event at or under it.
        self.session.chat.acp.book.history_watermarks.remove(session_id);
        if let Some(messages) = self.session.chat.acp.messages.get_mut(session_id) {
            messages.retain(|message| message.id.starts_with(SPLICE));
        }
        if let Some(tools) = self.session.chat.acp.tool_calls.get_mut(session_id) {
            tools.retain(|call| {
                call.get("toolCallId")
                    .and_then(Value::as_str)
                    .is_some_and(|id| id.starts_with(SPLICE))
            });
        }

        events.sort_by_key(|event| event.seq);
        // A reopened chat is closed until its agent is back. The live chunk and
        // tool handlers drop that session unless a replay is in flight, so the
        // fold would keep the user prompts and lose the agent's reply.
        let prior_replaying = self
            .session.chat
            .acp
            .sessions
            .get(session_id)
            .and_then(|session| session.replaying.clone());
        if let Some(session) = self.session.chat.acp.sessions.get_mut(session_id) {
            session.replaying = Some(Some(Replaying::Streaming));
        }
        let open = snapshot_turn_open(&events);
        let ended_on_timeout = events.iter().rev().find(|event| event.kind == WsEventType::PromptComplete).and_then(|event| {
            event.payload.get("stopReason").and_then(Value::as_str)
        }) == Some("timeout");
        let end_of = |id: &str| {
            events.iter().rev().find(|event| {
                event.kind == WsEventType::PromptComplete && event.payload.get("turnId").and_then(Value::as_str) == Some(id)
            })
        };
        let own_end = turn_id.as_deref().and_then(end_of);
        let completed = own_end.is_some();
        // A turn of another device is open under its message's id.
        let stop_reason = own_end
            .or_else(|| open_turn_id.as_deref()?.strip_prefix("turn:").and_then(end_of))
            .and_then(|event| event.payload.get("stopReason").and_then(Value::as_str).map(str::to_owned));

        let deferred = self.session.chat.deferred.len();
        // An old turn's end must not send a queued prompt into the middle of the fold.
        let held = self.session.chat.acp.suppress_queue_flush.insert(session_id.to_owned(), Value::Bool(true));
        self.session.chat.acp.begin_log_fold(session_id);
        for event in &mut events {
            if event.sid.is_none() {
                event.sid = Some(session_id.to_owned());
            }
            self.chat_event(event.clone());
        }
        self.session.chat.acp.drop_hidden_turns(session_id, |id| id.starts_with(SPLICE));
        // Historical terminators schedule a turn end per record. Running each
        // one would flush the prompt queue once per old turn.
        self.session.chat.deferred.truncate(deferred);
        match held {
            Some(held) => self.session.chat.acp.suppress_queue_flush.insert(session_id.to_owned(), held),
            None => self.session.chat.acp.suppress_queue_flush.remove(session_id),
        };
        if let Some(session) = self.session.chat.acp.sessions.get_mut(session_id) {
            session.replaying = prior_replaying;
        }

        // One that the fold brought again keeps its place, so the card on screen stays.
        for (id, prompt) in &mut self.session.chat.acp.pending_permissions {
            prompt.arrived = permissions.get(id).map_or(prompt.arrived, |was| was.arrived);
        }
        put_back(permissions, &mut self.session.chat.acp.pending_permissions, session_id, |prompt| &prompt.session_id);
        put_back(questions, &mut self.session.chat.acp.pending_questions, session_id, |prompt| &prompt.session_id);
        put_back(elicitations, &mut self.session.chat.acp.pending_elicitations, session_id, |prompt| &prompt.session_id);
        if !ended_on_timeout
            && let Some(id) = agent_id
        {
            match agent_status {
                Some(status) => {
                    self.session.chat.acp.agent_status.insert(id, status);
                }
                None => {
                    self.session.chat.acp.agent_status.remove(&id);
                }
            }
        }

        let running = events.iter().rev().find(|event| event.kind == WsEventType::UserPrompt).filter(|_| open);
        self.session.chat.acp.set_other_turn(session_id, running.and_then(|event| event.payload.get("turnId")).and_then(Value::as_str));
        self.session.chat.acp.keep_unheard_messages(session_id, &mut unheard);
        // The turn this chat showed is over in the log: it ends as it does live, and what waited
        // for it moves on.
        if let Some(session) = self.session.chat.acp.sessions.get_mut(session_id) {
            session.active_turn = was_active;
            session.open_turn_id.clone_from(&open_turn_id);
        }
        if was_active && !unheard.waiting() && !open {
            self.acp_step(Event::TurnEnd(TurnEnd {
                session_id: session_id.to_owned(),
                stop_reason,
                turn_id: open_turn_id.clone(),
            }));
        }
        // The queue started a newer turn meanwhile. Leave it.
        if let Some(session) = self.session.chat.acp.sessions.get_mut(session_id)
            && (!session.active_turn || session.open_turn_id == open_turn_id)
        {
            session.active_turn = open;
            if !open {
                session.open_turn_id = None;
            }
        }
        // This client's turn is over and another device started one since: the chat stays busy.
        if completed && open {
            self.session.chat.acp.follow_other_turn(session_id);
        }
        if let Some(messages) = self.session.chat.acp.messages.get_mut(session_id) {
            for message in messages.iter_mut().filter(|message| !message.id.starts_with(SPLICE)) {
                message.streaming = false;
            }
        }
        self.session.chat.acp.keep_unheard_turn(session_id, unheard);
    }

    fn note_snapshot_watermark(&mut self, session_id: &str, watermark: u64) {
        if watermark == 0 {
            self.session.chat.acp.book.history_watermarks.remove(session_id);
            return;
        }
        self.acp_step(Event::NoteHistoryWatermark(
            session_id.to_owned(),
            HistoryPayload {
                metadata: PayloadMetadata { last_seq: Some(watermark as f64) },
                messages: Vec::new(),
                tool_calls: None,
                switches: None,
            },
        ));
    }

    fn clear_degraded_note(&mut self, session_id: &str) {
        let Some(session) = self.session.chat.acp.sessions.get_mut(session_id) else {
            return;
        };
        if session.last_error.as_ref().and_then(|error| error.as_deref()) == Some(DEGRADED_RECOVERY) {
            session.last_error = Some(None);
            session.last_error_code = Some(None);
            session.last_error_data = None;
        }
    }
}

/// The snapshot's turn is open when a user prompt has no later terminator.
fn snapshot_turn_open(events: &[WsEvent]) -> bool {
    let mut open = false;
    for event in events {
        match event.kind {
            WsEventType::UserPrompt => open = true,
            WsEventType::PromptComplete => open = false,
            _ => {}
        }
    }
    open
}

fn put_back<T>(
    kept: BTreeMap<String, T>,
    live: &mut BTreeMap<String, T>,
    session_id: &str,
    session_of: impl Fn(&T) -> &str,
) {
    for (id, prompt) in kept {
        if session_of(&prompt) == session_id {
            live.entry(id).or_insert(prompt);
        }
    }
}
