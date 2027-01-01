//! What the host streams for a stopped chat while it is reopened here.
//!
//! The turn can still run on the host. The model drops the text and tool calls of a stopped chat,
//! and the transcript the open reads replaces what is on screen. A chat already followed gets no
//! new subscribe that would send those events again, so they wait here until the open is through.
//! They do not wait without end: past a limit the chat goes on as it is, and the whole log is read
//! once the open is through.

use std::collections::{BTreeMap, BTreeSet};

use client::cursor::Cursor;
use client::ws::Command;
use model::acp::Event;
use model::acp::types::SessionStatus;
use troupe_protocol::ws::{WsEvent, WsEventType};

use crate::State;

/// Events of one chat held at most.
pub(crate) const HELD_LIMIT: usize = 2_048;
/// How long a chat's events wait at most. The host may never answer the read of the open.
pub(crate) const HELD_S: f64 = 30.0;

#[derive(Debug)]
struct Waiting {
    /// When the first one came, on the frame clock.
    since: f64,
    /// In the order they came.
    events: Vec<WsEvent>,
}

#[derive(Debug, Default)]
pub(crate) struct HeldEvents {
    waiting: BTreeMap<String, Waiting>,
    /// The chats whose log is read again once their open is through: the transcript of the open
    /// can be older than words that did not wait.
    read_again: BTreeSet<String>,
}

impl HeldEvents {
    /// The log sends the chat's events again, so nothing has to wait.
    pub(crate) fn forget(&mut self, session_id: &str) {
        self.waiting.remove(session_id);
        self.read_again.remove(session_id);
    }

    /// Whether the chat on screen can lack words that came.
    pub(crate) fn lacks_words(&self, session_id: &str) -> bool {
        self.waiting.contains_key(session_id) || self.read_again.contains(session_id)
    }

    #[cfg(test)]
    pub(crate) fn waiting(&self, session_id: &str) -> usize {
        self.waiting.get(session_id).map_or(0, |held| held.events.len())
    }
}

/// The events a transcript is made of, and the end of the turn after them. The others say how
/// things stand now and do not wait.
fn writes_transcript(kind: WsEventType) -> bool {
    matches!(
        kind,
        WsEventType::UserPrompt
            | WsEventType::UserSteer
            | WsEventType::MessageChunk
            | WsEventType::ToolCall
            | WsEventType::ToolCallUpdate
            | WsEventType::PromptComplete
    )
}

impl State {
    /// The chat is stopped, and its open neither attached to a turn nor started a replay yet.
    fn waits_for_reopen(&self, session_id: &str) -> bool {
        let acp = &self.session.chat.acp;
        acp.history_opening(session_id)
            && acp.sessions.get(session_id).is_some_and(|session| {
                matches!(session.status, SessionStatus::Closed | SessionStatus::Error) && session.replaying().is_none()
            })
    }

    /// The model drops the words of a closed chat, and the host does not say when it opens one
    /// again: for a routine, an idea or another device. The prompt is the first sign of it.
    pub(crate) fn follow_host_turn(&mut self, event: &WsEvent) {
        let Some(id) = event.sid.as_deref().filter(|_| event.kind == WsEventType::UserPrompt) else { return };
        let chat = &self.session.chat;
        let closed = chat.acp.sessions.get(id).is_some_and(|s| s.status == SessionStatus::Closed && s.replaying().is_none());
        let shown = chat.acp.book.history_watermarks.get(id).copied().unwrap_or(0.0);
        if closed && chat.loaded.contains(id) && !self.chat_reopening(id) && event.seq as f64 > shown {
            self.open_for_host_turn(id);
        }
    }

    /// Keeps an event that has to wait for the reopen of its chat; any other comes back.
    pub(crate) fn hold_for_reopen(&mut self, event: WsEvent) -> Option<WsEvent> {
        let held = &self.session.chat.held_events;
        let waits = event.sid.as_deref().is_some_and(|id| {
            writes_transcript(event.kind)
                && !held.read_again.contains(id)
                && (held.waiting.contains_key(id) || self.waits_for_reopen(id))
        });
        if !waits {
            return Some(event);
        }
        let id = event.sid.clone()?;
        let since = self.now;
        let held = self.session.chat.held_events.waiting.entry(id.clone()).or_insert_with(|| Waiting { since, events: Vec::new() });
        held.events.push(event);
        if held.events.len() >= HELD_LIMIT {
            self.stop_holding(&id);
        }
        None
    }

    /// The wait is over before the open is through. A crashed chat shows its live words again, and
    /// the model drops those of a closed one. The open brings a transcript that can lack them, so
    /// the log is read after it.
    fn stop_holding(&mut self, session_id: &str) {
        let Some(held) = self.session.chat.held_events.waiting.remove(session_id) else { return };
        log::warn!("[chat] a reopen takes too long; {} live event(s) stop waiting for it", held.events.len());
        self.session.chat.held_events.read_again.insert(session_id.to_owned());
        for event in held.events {
            self.apply_chat_event(event);
        }
    }

    /// Ends the waits that are too long. Returns whether one ended and when the next one is due.
    pub(crate) fn held_events_tick(&mut self, now: f64) -> (bool, Option<f64>) {
        let waiting = &self.session.chat.held_events.waiting;
        let due: Vec<String> = waiting.iter().filter(|(_, held)| now - held.since >= HELD_S).map(|(id, _)| id.clone()).collect();
        for id in &due {
            self.stop_holding(id);
        }
        if !due.is_empty() {
            self.flush_chat();
        }
        let next = self.session.chat.held_events.waiting.values().map(|held| held.since + HELD_S).reduce(f64::min);
        (!due.is_empty(), next)
    }

    /// A snapshot goes on screen at once, and it holds what waited. The transcript of an open still
    /// on its way can be older than the snapshot.
    pub(crate) fn snapshot_overtakes_reopen(&mut self, session_id: &str) {
        let on_its_way = self.waits_for_reopen(session_id);
        let held = &mut self.session.chat.held_events;
        held.waiting.remove(session_id);
        if on_its_way {
            held.read_again.insert(session_id.to_owned());
        }
    }

    /// Applies what waited for the opens that are through, and reads the logs that have to be read
    /// after one. Says whether there was any.
    pub(crate) fn release_held_events(&mut self) -> bool {
        let held = &self.session.chat.held_events;
        let through: Vec<String> = held.waiting.keys().filter(|id| !self.waits_for_reopen(id)).cloned().collect();
        let read: Vec<String> = held.read_again.iter().filter(|id| !self.session.chat.acp.history_opening(id)).cloned().collect();
        for id in &through {
            let Some(held) = self.session.chat.held_events.waiting.remove(id) else { continue };
            // The model skips the rest of what the transcript already holds. The text of a
            // sub-agent it takes again after an attach, for the log that replays the turn.
            let covered = self.session.chat.acp.book.history_watermarks.get(id).copied().unwrap_or(0.0);
            for event in held.events {
                if event.kind != WsEventType::MessageChunk || event.seq == 0 || event.seq as f64 > covered {
                    self.apply_chat_event(event);
                }
            }
        }
        for id in &read {
            self.session.chat.held_events.read_again.remove(id);
            if self.session.chat.follows.contains(id) {
                self.read_log_again(id);
            }
        }
        !through.is_empty() || !read.is_empty()
    }

    /// Follows the chat from a place in no known log. The client answers that with a snapshot of
    /// the whole log, so no replay can mix with the stream that still runs.
    fn read_log_again(&mut self, session_id: &str) {
        log::info!("[chat] reading the log of a chat again after its reopen");
        let cursor = Cursor { log_epoch: None, last_seq: 1, head_seq: 1 };
        self.send(Command::Subscribe { session_id: session_id.to_owned(), cursor });
    }

    /// The window leaves for another computer, which answers nothing this one was asked. Every open
    /// ends as failed, so the chats can be opened again after the return.
    pub(crate) fn end_opens_for_host_switch(&mut self) {
        // The tabs that asked go with the old window: no toast and no failed restore for them.
        self.session.chat.restore.forget_opens();
        // A chat that stays on screen without its transcript asks for it again on the next link.
        let ended: Vec<String> = self.session.chat.acp.history_opening_ids().map(str::to_owned).collect();
        for id in &ended {
            self.session.chat.requested.remove(id);
        }
        self.acp_step(Event::EndHistoryOpens("The computer was changed".into()));
    }
}
