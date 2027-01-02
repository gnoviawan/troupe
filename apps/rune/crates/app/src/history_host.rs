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
use crate::chat::DeferredHistoryFollow;
use crate::sync::Pending;

fn transcript_read(pending: &Pending) -> Option<&PayloadRead> {
    let (Pending::Payload(effect) | Pending::PagePayload(effect) | Pending::Agent(effect)) = pending else {
        return None;
    };
    match &**effect {
        Effect::ReadSessionPayload { read, .. } => Some(read),
        _ => None,
    }
}

/// The read of an older page, which its reader waits on.
pub(crate) fn reads_an_older_page(pending: &Pending) -> bool {
    matches!(transcript_read(pending), Some(PayloadRead::Older { .. } | PayloadRead::OlderAt { .. } | PayloadRead::OlderBand(_)))
}

/// A read the open of a chat waits on.
fn reads_for_an_open(pending: &Pending) -> bool {
    matches!(transcript_read(pending), Some(PayloadRead::HistoryTail(_) | PayloadRead::History(_) | PayloadRead::Walk(_)))
}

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
        let options = OpenHistoryOptions { force_new_agent: true, ..Default::default() };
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
        let walk = matches!(&effect, Effect::ReadSessionPayload { read: PayloadRead::Walk(_), .. });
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
        if walk {
            self.settle_deferred_history_follows();
        }
        // A tail the model set aside for a whole read installs nothing yet: follow once
        // that read lands, from the watermark it installs.
        if let Some((session_id, open)) = opened.filter(|(_, open)| found && !self.reading_whole_history(*open)) {
            let turn_live = self.session.chat.acp.sessions.get(&session_id).is_some_and(|session| session.active_turn);
            if turn_live && self.history_cursor_undecided(open) {
                let generation = self.session.chat.acp.history_reopen_generation(&session_id);
                let indexed = self.history_indexed(&session_id);
                let chat = &mut self.session.chat;
                chat.requested.insert(session_id.clone());
                // The transcript shows now; only the subscribe needs the cursor.
                let first_shown = chat.loaded.insert(session_id.clone());
                let old_follow = first_shown && chat.follows.contains(&session_id);
                chat.deferred_history_follows.insert(
                    open,
                    DeferredHistoryFollow { session_id: session_id.clone(), log_epoch: epoch, generation, indexed },
                );
                if old_follow {
                    // It stands at another place than this transcript, and would skip the start
                    // of the running turn. The open follows the chat anew.
                    self.send(Command::Unsubscribe { session_id });
                }
                self.settle_deferred_history_follows();
            } else {
                self.follow_history(&session_id, epoch);
            }
        }
    }

    fn owner_lookup_pending(&self, open: u64) -> bool {
        self.session.sync.pending.values().any(|pending| match pending {
            Pending::Agent(effect) => matches!(&**effect, Effect::ListHostAgents { open: id } if *id == open),
            // How the chat opens is chosen once they are here.
            Pending::ReadAgents(id) => *id == Some(open),
            _ => false,
        })
    }

    /// The open still walks its sources or waits for the owner lookup. Once neither is left,
    /// the model has chosen the reopen path and the cursor is final.
    fn history_cursor_undecided(&self, open: u64) -> bool {
        self.owner_lookup_pending(open) || self.session.chat.acp.history_resplicing_switch(open)
    }

    /// Follows every deferred chat whose cursor is decided, and forgets the opens that are over.
    pub(crate) fn settle_deferred_history_follows(&mut self) {
        let settled: Vec<u64> = self
            .session.chat
            .deferred_history_follows
            .iter()
            .filter(|(open, follow)| !self.history_cursor_undecided(**open) || !self.deferred_history_follow_current(follow))
            .map(|(open, _)| *open)
            .collect();
        for open in settled {
            if let Some(follow) = self.session.chat.deferred_history_follows.remove(&open)
                && self.deferred_history_follow_current(&follow)
            {
                self.follow_history(&follow.session_id, follow.log_epoch);
            }
        }
    }

    /// The window leaves for another computer, and the lookups the deferred chats wait on go with
    /// the link. They are followed here, from the end of their transcript, so that none of them is
    /// asked of the next computer.
    pub(crate) fn follow_waiting_chats(&mut self) {
        for follow in std::mem::take(&mut self.session.chat.deferred_history_follows).into_values() {
            if self.deferred_history_follow_current(&follow) {
                self.follow_history(&follow.session_id, follow.log_epoch);
            }
        }
    }

    /// The reads a chat in the window waits on: the ones of its open, and the older page the
    /// reader scrolled up for. The client of a replaced link never answers them.
    pub(crate) fn history_open_reads(&self) -> Vec<CallId> {
        let mut reads: Vec<CallId> = self
            .session.sync
            .pending
            .iter()
            .filter(|(_, pending)| {
                reads_for_an_open(pending)
                    || reads_an_older_page(pending)
                    || matches!(pending, Pending::Payload(e) | Pending::PagePayload(e) | Pending::Agent(e)
                        if matches!(&**e, Effect::ListHostAgents { .. }))
                    || matches!(pending, Pending::ReadAgents(Some(_)))
            })
            .map(|(call, _)| *call)
            .collect();
        reads.sort_unstable();
        reads
    }

    /// Asks for `reads` again on the link that took over. They change nothing on the host, so
    /// the open goes on as if the first link had answered. Settling them as failed would end an
    /// open whose whole transcript was on its way, cut a walk short, and make a live turn look
    /// like it lost its agent.
    pub(crate) fn ask_history_reads_again(&mut self, reads: Vec<CallId>) {
        if !reads.is_empty() {
            log::warn!("[chat] the link was replaced; asking again for {} read(s) a chat waits on", reads.len());
        }
        for call in reads {
            if let Some(pending) = self.session.sync.pending.remove(&call) {
                self.ask_history_read_again(pending);
            }
        }
        self.settle_deferred_history_follows();
    }

    pub(crate) fn ask_history_read_again(&mut self, read: Pending) {
        let effect = match read {
            Pending::Payload(effect) | Pending::PagePayload(effect) | Pending::Agent(effect) => *effect,
            Pending::ReadAgents(Some(open)) => Effect::ReadAgentConfigs { open },
            _ => return,
        };
        self.run_history_effect(effect);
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
        // A chat shown from the offline copy, one whose open still looked for the cursor, or one
        // the host refused before, is not followed yet.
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
