//! `syncPendingPrompts` for questions and elicitations (`pending-permission-sync.ts`).
//!
//! A subscribe or snapshot list is the host's authority for that chat. Each request is
//! installed with no event seq, so the history watermark cannot hide a prompt the reopen
//! already covered. A prompt the host no longer lists is dropped. One whose answer is still
//! in flight stays gone (`noteAnswering`). `None` means the reply carried no list, and the
//! cards stay.

use std::collections::BTreeSet;

use model::acp::Event;
use model::acp::approvals::{ElicitationRequestEvent, QuestionRequestEvent};
use serde_json::Value;

use crate::State;

impl State {
    /// Restore `pendingQuestions` from a subscribe or snapshot reply.
    pub(crate) fn replay_pending_questions(&mut self, session_id: &str, pending: Option<Vec<Value>>) {
        let Some(pending) = pending else { return };
        let answering = self.question_answers_in_flight();
        let mut listed = BTreeSet::new();
        let mut events = Vec::new();
        for raw in pending {
            let Some(id) = raw.get("questionId").and_then(Value::as_str).filter(|id| !id.is_empty()) else {
                log::warn!("[chat] a pending question has no id");
                continue;
            };
            if raw.get("sessionId").and_then(Value::as_str) != Some(session_id) {
                continue;
            }
            listed.insert(id.to_owned());
            if answering.contains_key(id) || self.request_settled(id) {
                continue;
            }
            match serde_json::from_value::<QuestionRequestEvent>(raw) {
                Ok(event) => events.push(event),
                Err(e) => log::warn!("[chat] a pending question could not be read: {e}"),
            }
        }
        let before = self.session.chat.acp.pending_questions.len();
        self.session.chat.acp.pending_questions.retain(|id, question| question.session_id != session_id || listed.contains(id));
        let dropped = before.saturating_sub(self.session.chat.acp.pending_questions.len());
        if dropped > 0 {
            log::info!("[chat] dropped {dropped} pending question(s) the host no longer holds");
        }
        self.note_unlisted_closed(session_id, &answering, &listed);
        let restored = events.len();
        for event in events {
            self.acp_step(Event::QuestionRequest(event, None));
        }
        if restored > 0 {
            log::info!("[chat] restored {restored} pending question(s)");
        }
    }

    /// Restore `pendingElicitations` from a subscribe or snapshot reply.
    pub(crate) fn replay_pending_elicitations(&mut self, session_id: &str, pending: Option<Vec<Value>>) {
        let Some(pending) = pending else { return };
        let answering = self.elicitation_answers_in_flight();
        let mut listed = BTreeSet::new();
        let mut events = Vec::new();
        for raw in pending {
            let Some(id) = raw.get("requestId").and_then(Value::as_str).filter(|id| !id.is_empty()) else {
                log::warn!("[chat] a pending elicitation has no id");
                continue;
            };
            if raw.get("sessionId").and_then(Value::as_str) != Some(session_id) {
                continue;
            }
            listed.insert(id.to_owned());
            if answering.contains_key(id) || self.request_settled(id) {
                continue;
            }
            match serde_json::from_value::<ElicitationRequestEvent>(raw) {
                Ok(event) => events.push(event),
                Err(e) => log::warn!("[chat] a pending elicitation could not be read: {e}"),
            }
        }
        let before = self.session.chat.acp.pending_elicitations.len();
        self.session.chat.acp.pending_elicitations.retain(|id, elicitation| elicitation.session_id != session_id || listed.contains(id));
        let dropped = before.saturating_sub(self.session.chat.acp.pending_elicitations.len());
        if dropped > 0 {
            log::info!("[chat] dropped {dropped} pending elicitation(s) the host no longer holds");
        }
        self.note_unlisted_closed(session_id, &answering, &listed);
        let restored = events.len();
        for event in events {
            self.acp_step(Event::ElicitationRequest(event, None));
        }
        if restored > 0 {
            log::info!("[chat] restored {restored} pending elicitation(s)");
        }
    }
}
