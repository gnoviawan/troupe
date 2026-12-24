//! A chat tab reopens through the model's history open (`openHistorySession`): the tail
//! read (`get_session_payload_tail`, the whole `get_session_payload` when it misses), the
//! agent, then `load_session` or `resume_session`, and the end of the replay window. A
//! switched chat's reopen follows its markers to the session the conversation continues in,
//! so its tab moves there with the whole transcript.

use client::cursor::Cursor;
use client::ws::Command;
use model::acp::window::{HISTORY_TAIL_MESSAGES, PayloadRead};
use model::acp::{Effect, Event};
use serde_json::{Value, json};
use troupe_protocol::ws::{WsError, WsRequestType};

use crate::State;
use crate::chat::DeferredHistoryFollow;
use crate::sync::Pending;

impl State {
    /// Opens a chat tab's session from its history through the model.
    pub(crate) fn reopen_chat(&mut self, session_id: &str) {
        log::info!("[chat] reopen {session_id}");
        match serde_json::from_value(json!({ "openHistorySession": [session_id] })) {
            Ok(event) => self.acp_step(event),
            Err(e) => log::warn!("[chat] could not ask to reopen {session_id}: {e}"),
        }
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
                let head = self.session.chat.acp.messages.get(session_id).and_then(|list| list.first());
                let spliced = head.is_some_and(|head| head.id.starts_with("switch-splice:"));
                // A live `turn:` or `msg-` row has no host seq yet. Its `seq` is a renderer counter.
                let unstamped = head.is_some_and(|head| {
                    head.host_seq.is_none() && (head.id.starts_with("turn:") || head.id.starts_with("msg-"))
                });
                let before = head
                    .filter(|_| !unstamped)
                    .and_then(|head| head.host_seq.or(head.seq))
                    .filter(|seq| seq.is_finite() && *seq >= 1.0);
                if let (false, Some(before)) = (spliced, before) {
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
                log::info!("[chat] {kind:?} {session_id}");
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
        let walk = match &effect {
            Effect::ReadSessionPayload { read: PayloadRead::Walk(open), .. } => Some(*open),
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
        // A tail shorter than its limit is the whole conversation.
        let tail = matches!(&effect, Effect::ReadSessionPayload { read: PayloadRead::HistoryTail(_), .. });
        let cut = |payload: &Value| {
            payload
                .get("messages")
                .and_then(Value::as_array)
                .is_some_and(|messages| messages.len() >= HISTORY_TAIL_MESSAGES)
        };
        if !page
            && let (Effect::ReadSessionPayload { session_id, .. }, Ok(Some(payload))) =
                (&effect, &outcome)
            && !(tail && cut(payload))
        {
            self.cache_session_payload(session_id, payload);
        }
        self.acp_step(Event::SessionPayloadRead(effect, outcome));
        if let Some(open) = walk {
            self.settle_deferred_history_follow(open);
        }
        // A tail the model set aside for a whole read installs nothing yet: follow once
        // that read lands, from the watermark it installs.
        if let Some((session_id, open)) = opened.filter(|(_, open)| found && !self.reading_whole_history(*open)) {
            let turn_live = self.session.chat.acp.sessions.get(&session_id).is_some_and(|session| session.active_turn);
            let waiting_for_owner = self.owner_lookup_pending(open);
            let walking_sources = self.session.chat.acp.history_resplicing_switch(open);
            if turn_live && (waiting_for_owner || walking_sources) {
                let generation = self.session.chat.acp.history_reopen_generation(&session_id);
                let indexed = self.history_indexed(&session_id);
                self.session.chat.requested.insert(session_id.clone());
                self.session.chat.deferred_history_follows.insert(
                    open,
                    DeferredHistoryFollow { session_id, log_epoch: epoch, generation, indexed },
                );
            } else {
                self.follow_history(&session_id, epoch);
            }
        }
    }

    fn owner_lookup_pending(&self, open: u64) -> bool {
        self.session.sync.pending.values().any(|pending| {
            matches!(pending, Pending::Agent(effect) if matches!(
                &**effect,
                Effect::ListHostAgents { open: id } if *id == open
            ))
        })
    }

    /// A source walk is over once its last payload lands. When it did not hand the open to
    /// an owner lookup, the model has already chosen the reopen path, so the cursor is final.
    fn settle_deferred_history_follow(&mut self, open: u64) {
        if self.owner_lookup_pending(open) || self.session.chat.acp.history_resplicing_switch(open) {
            return;
        }
        let Some(follow) = self.session.chat.deferred_history_follows.remove(&open) else {
            return;
        };
        if self.deferred_history_follow_current(&follow) {
            let DeferredHistoryFollow { session_id, log_epoch, .. } = follow;
            self.follow_history(&session_id, log_epoch);
        }
    }

    /// A deferred follow is moot once a newer reopen, close or delete supersedes it, or once
    /// the indexed chat it opened leaves the index.
    pub(crate) fn deferred_history_follow_current(&self, follow: &DeferredHistoryFollow) -> bool {
        self.session.chat.acp.history_reopen_generation(&follow.session_id) == follow.generation
            && (!follow.indexed || self.history_indexed(&follow.session_id))
    }

    fn history_indexed(&self, session_id: &str) -> bool {
        self.session.chat.acp.session_index.iter().any(|entry| {
            entry.get("id").and_then(Value::as_str) == Some(session_id)
        })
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
    pub(crate) fn follow_history(&mut self, session_id: &str, log_epoch: Option<String>) {
        self.session.chat.requested.insert(session_id.to_owned());
        let shown = !self.session.chat.loaded.insert(session_id.to_owned());
        // A chat shown from the offline copy, or one the host refused before, is not followed yet.
        if shown && self.session.chat.follows.contains(session_id) {
            return;
        }
        let book = &self.session.chat.acp.book;
        let watermark = book.history_watermarks.get(session_id).copied().unwrap_or(0.0);
        let seq = book.live_turn_replay_floors.get(session_id).map_or(watermark, |floor| floor.min(watermark)) as u64;
        log::info!("[chat] following {session_id} from seq {seq}");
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
