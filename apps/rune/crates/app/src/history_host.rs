//! A chat tab reopens through the model's history open (`openHistorySession`): the tail
//! read (`get_session_payload_tail`, the whole `get_session_payload` when it misses), the
//! agent, then `load_session` or `resume_session`, and the end of the replay window. A
//! switched chat's reopen follows its markers to the session the conversation continues in,
//! so its tab moves there with the whole transcript.

use model::log_ids::redact_session_id;
use client::CallId;
use client::cursor::Cursor;
use client::ws::Command;
use model::acp::window::{HISTORY_TAIL_MESSAGES, PayloadRead};
use model::acp::{Effect, Event, OpenHistoryOptions, OpenHistoryRequest};
use serde_json::{Value, json};
use troupe_protocol::ws::{WsError, WsRequestType};

use crate::State;
use crate::sync::Pending;

impl State {
    /// Opens a chat tab's session from its history through the model.
    pub(crate) fn reopen_chat(&mut self, session_id: &str) {
        log::info!("[chat] reopen {session_id}", session_id = redact_session_id(&session_id));
        match serde_json::from_value(json!({ "openHistorySession": [session_id] })) {
            Ok(event) => self.acp_step(event),
            Err(e) => log::warn!("[chat] could not ask to reopen {session_id}: {e}", session_id = redact_session_id(&session_id)),
        }
    }

    /// Reopens a chat that moves to another account. The agent it leaves may still have it, so
    /// the host is not asked for an owner.
    pub(crate) fn reopen_chat_on_new_agent(&mut self, session_id: &str) {
        log::info!("[chat] reopen on a new agent");
        let options = OpenHistoryOptions { force_new_agent: true, mcp_servers: None };
        self.acp_step(Event::OpenHistorySession(OpenHistoryRequest(session_id.to_owned(), Some(options), 0)));
    }

    /// Runs a history-open effect; any other effect comes back.
    pub(crate) fn run_history_effect(&mut self, effect: Effect) -> Option<Effect> {
        match &effect {
            Effect::ReadSessionPayload { session_id, read: PayloadRead::OlderAt { before, count } } => {
                let payload = json!({
                    "sessionId": session_id,
                    "beforeSeq": before,
                    "limit": count,
                });
                log::info!("[chat] older page before seq {before}");
                self.call(WsRequestType::GetSessionPayloadBefore, payload, Pending::PagePayload(Box::new(effect)));
            }
            Effect::ReadSessionPayload { session_id, read: PayloadRead::Older { count } } => {
                let before = self.session.chat.acp.older_cursor(session_id).filter(|seq| *seq >= 1.0);
                if let Some(before) = before {
                    let payload = json!({
                        "sessionId": session_id,
                        "beforeSeq": before.floor() as u64,
                        "limit": count,
                    });
                    log::info!("[chat] older page before seq {before}");
                    self.call(WsRequestType::GetSessionPayloadBefore, payload, Pending::PagePayload(Box::new(effect)));
                } else {
                    let payload = json!({ "sessionId": session_id });
                    self.call(WsRequestType::GetSessionPayload, payload, Pending::Payload(Box::new(effect)));
                }
            }
            Effect::ReadSessionPayload { session_id, read: PayloadRead::HistoryTail(_) } => {
                let payload = json!({ "sessionId": session_id, "limit": HISTORY_TAIL_MESSAGES });
                self.call(WsRequestType::GetSessionPayloadTail, payload, Pending::Payload(Box::new(effect)));
            }
            Effect::ReadSessionPayload { session_id, .. } => {
                let payload = json!({ "sessionId": session_id });
                self.call(WsRequestType::GetSessionPayload, payload, Pending::Payload(Box::new(effect)));
            }
            // The web transport keeps no cache of its own: the host's copy is the one read.
            Effect::ReloadSessionPayload { .. } => self.session.chat.deferred.push(Event::SessionPayloadRead(effect, Ok(None))),
            Effect::ListHostAgents { .. } => {
                self.call(WsRequestType::ListAgents, json!({}), Pending::Agent(Box::new(effect)));
            }
            Effect::ReadAgentConfigs { open } => {
                let key = json!({ "key": crate::sync::Shared::AcpAgents.host_key() });
                self.call(WsRequestType::StoreRead, key, Pending::ReadAgents(Some(*open)));
            }
            Effect::EndReplay { .. } => self.session.chat.deferred.push(Event::ReplayEnd(effect)),
            Effect::LoadSession { agent_id, session_id, cwd, additional_directories, mcp_servers, .. }
            | Effect::ResumeSession { agent_id, session_id, cwd, additional_directories, mcp_servers, .. } => {
                let kind = match effect {
                    Effect::LoadSession { .. } => WsRequestType::LoadSession,
                    _ => WsRequestType::ResumeSession,
                };
                let mut payload = json!({ "agentId": agent_id, "sessionId": session_id, "cwd": cwd });
                if !additional_directories.is_empty() {
                    payload["additionalDirectories"] = json!(additional_directories);
                }
                if !mcp_servers.is_empty() {
                    payload["mcpServers"] = json!(mcp_servers);
                }
                self.mark_session_call(&effect, &mut payload);
                log::info!("[chat] {kind:?} {session_id}", session_id = redact_session_id(&session_id));
                self.command(kind, payload, Pending::Agent(Box::new(effect)));
            }
            _ => return Some(effect),
        }
        None
    }

    /// The payload a history read asked for. A reopened chat is followed live from the end of
    /// the history it installed. `page` is true for a `get_session_payload_before` reply.
    /// A missing page route reads the full transcript once. A full-payload reply never
    /// sends that read again.
    pub(crate) fn history_payload_read(
        &mut self,
        effect: Effect,
        page: bool,
        result: Result<Option<Value>, WsError>,
    ) {
        if page {
            if let Effect::ReadSessionPayload {
                session_id,
                read: PayloadRead::Older { .. } | PayloadRead::OlderAt { .. },
            } = &effect
            {
                if let Err(error) = &result {
                    if missing_page_route(error) {
                        let payload = json!({ "sessionId": session_id });
                        log::info!("[chat] older page route is missing; reading the full transcript");
                        self.call(WsRequestType::GetSessionPayload, payload, Pending::Payload(Box::new(effect)));
                        return;
                    }
                }
            }
        }
        let opened = match &effect {
            Effect::ReadSessionPayload { session_id, read: PayloadRead::History(open) | PayloadRead::HistoryTail(open) } => {
                Some((session_id.clone(), *open))
            }
            _ => None,
        };
        let outcome = match result {
            Ok(payload) => Ok(payload.filter(|p| !p.is_null())),
            Err(e) => {
                log::warn!("[chat] reading a session's history failed: {}: {}", e.code, e.message);
                Err(e.message)
            }
        };
        let found = matches!(outcome, Ok(Some(_)));
        let epoch = outcome.as_ref().ok().and_then(Option::as_ref).and_then(log_epoch);
        // Pages and full tails carry only a slice of the session (never a full snapshot);
        // cache only whole transcripts so a slice never shrinks or overwrites a cached one.
        // A tail shorter than its limit is the whole conversation. A slice still says whether
        // the chat is a crew member's, whose copies go.
        let tail = matches!(&effect, Effect::ReadSessionPayload { read: PayloadRead::HistoryTail(_), .. });
        let cut = |payload: &Value| {
            payload
                .get("messages")
                .and_then(Value::as_array)
                .is_some_and(|messages| messages.len() >= HISTORY_TAIL_MESSAGES)
        };
        if let (Effect::ReadSessionPayload { session_id, .. }, Ok(Some(payload))) =
            (&effect, &outcome)
        {
            let slice = page || (tail && cut(payload));
            self.cache_session_payload(session_id, payload, slice);
        }
        self.acp_step(Event::SessionPayloadRead(effect, outcome));
        // A tail the model set aside for a whole read installs nothing yet: follow once
        // that read lands, from the watermark it installs.
        if let Some((session_id, _)) = opened.filter(|(_, open)| found && !self.reading_whole_history(*open)) {
            self.follow_history(&session_id, epoch);
        }
    }

    /// The reads a chat in the window waits on: the ones of its open, and the older page the
    /// reader scrolled up for. The client of a replaced link never answers them.
    pub(crate) fn history_open_reads(&self) -> Vec<CallId> {
        let mut reads: Vec<CallId> = self
            .session.sync
            .pending
            .iter()
            .filter(|(_, pending)| match pending {
                Pending::Payload(effect) | Pending::PagePayload(effect) => matches!(
                    &**effect,
                    Effect::ReadSessionPayload {
                        read: PayloadRead::HistoryTail(_)
                            | PayloadRead::History(_)
                            | PayloadRead::Walk(_)
                            | PayloadRead::Older { .. }
                            | PayloadRead::OlderAt { .. }
                            | PayloadRead::OlderBand(_),
                        ..
                    }
                ),
                Pending::Agent(effect) => matches!(&**effect, Effect::ListHostAgents { .. }),
                Pending::ReadAgents(open) => open.is_some(),
                _ => false,
            })
            .map(|(call, _)| *call)
            .collect();
        reads.sort_unstable();
        reads
    }

    /// Asks for `reads` again on the link that took over. They change nothing on the host, so
    /// the open goes on as if the first link had answered. Settling them as failed would end an
    /// open whose whole transcript was on its way, and cut a walk short.
    pub(crate) fn ask_history_reads_again(&mut self, reads: Vec<CallId>) {
        if !reads.is_empty() {
            log::warn!("[chat] the link was replaced; asking again for {} read(s) a chat waits on", reads.len());
        }
        for call in reads {
            match self.session.sync.pending.remove(&call) {
                Some(Pending::Payload(effect) | Pending::PagePayload(effect) | Pending::Agent(effect)) => {
                    self.run_history_effect(*effect);
                }
                Some(Pending::ReadAgents(Some(open))) => {
                    self.run_history_effect(Effect::ReadAgentConfigs { open });
                }
                _ => {}
            }
        }
    }

    fn reading_whole_history(&self, open: u64) -> bool {
        self.session.sync.pending.values().any(|pending| {
            matches!(pending, Pending::Payload(effect) if matches!(
                &**effect,
                Effect::ReadSessionPayload { read: PayloadRead::History(id), .. } if *id == open
            ))
        })
    }

    /// Follows the chat's log from the end of the history it installed, or from the
    /// replay floor the model noted when it attached to the turn still running: the payload
    /// only summarizes that turn's tool calls, so the log replays them. Without the payload's log epoch the client
    /// cannot check that cursor, so it recovers a snapshot: the whole durable log,
    /// folded again over the installed history.
    fn follow_history(&mut self, session_id: &str, log_epoch: Option<String>) {
        self.session.chat.requested.insert(session_id.to_owned());
        let shown = !self.session.chat.loaded.insert(session_id.to_owned());
        // A chat shown from the offline copy, or one the host refused before, is not followed yet.
        if shown && self.session.chat.follows.contains(session_id) {
            return;
        }
        let book = &self.session.chat.acp.book;
        let watermark = book.history_watermarks.get(session_id).copied().unwrap_or(0.0);
        let seq = book.live_turn_replay_floors.get(session_id).map_or(watermark, |floor| floor.min(watermark)) as u64;
        log::info!("[chat] following {session_id} from seq {seq}", session_id = redact_session_id(&session_id));
        // The log sends them again from there.
        self.session.chat.held_events.forget(session_id);
        let cursor = Cursor { log_epoch, last_seq: seq, head_seq: seq };
        self.send(Command::Subscribe { session_id: session_id.to_owned(), cursor });
    }
}

/// The log incarnation a history payload's seqs belong to.
fn log_epoch(payload: &Value) -> Option<String> {
    payload.pointer("/metadata/logEpoch").and_then(Value::as_str).map(str::to_owned)
}

/// A page reply that means this host has no page route.
///
/// An old dispatch answers `not_implemented`. Some hosts answer `unsupported`.
/// An old host also treats an unknown type as a write, so a view-only
/// connection is refused with `forbidden` before dispatch. A page that failed
/// to read uses `unsupported` and names the page read; that stays an error.
fn missing_page_route(error: &WsError) -> bool {
    if error.message.contains("failed to read session payload page") {
        return false;
    }
    match error.code.as_str() {
        "not_implemented" | "unsupported" => true,
        "forbidden" => error.message.contains("view-only") || error.message.contains("write capability"),
        _ => false,
    }
}
