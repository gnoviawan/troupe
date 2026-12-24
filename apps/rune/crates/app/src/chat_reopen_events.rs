//! What the host streams for a stopped chat while it is reopened here.
//!
//! The turn can still run on the host. The model drops the text and tool calls of a stopped chat,
//! and the transcript the open reads replaces what is on screen. A chat already followed gets no
//! new subscribe that would send those events again, so they wait here until the open is through.

use std::collections::BTreeMap;

use model::acp::types::SessionStatus;
use troupe_protocol::ws::{WsEvent, WsEventType};

use crate::State;

/// Per chat, in the order they came.
pub(crate) type HeldEvents = BTreeMap<String, Vec<WsEvent>>;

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

    /// Keeps an event that has to wait for the reopen of its chat; any other comes back.
    pub(crate) fn hold_for_reopen(&mut self, event: WsEvent) -> Option<WsEvent> {
        let waits = event.sid.as_deref().is_some_and(|id| {
            writes_transcript(event.kind) && (self.session.chat.held_events.contains_key(id) || self.waits_for_reopen(id))
        });
        if !waits {
            return Some(event);
        }
        let id = event.sid.clone()?;
        self.session.chat.held_events.entry(id).or_default().push(event);
        None
    }

    /// Applies what waited for the opens that are through. The model skips what the installed
    /// transcript already covers. Says whether anything was applied.
    pub(crate) fn release_held_events(&mut self) -> bool {
        let through: Vec<String> =
            self.session.chat.held_events.keys().filter(|id| !self.waits_for_reopen(id)).cloned().collect();
        for id in &through {
            for event in self.session.chat.held_events.remove(id).unwrap_or_default() {
                self.apply_chat_event(event);
            }
        }
        !through.is_empty()
    }
}
