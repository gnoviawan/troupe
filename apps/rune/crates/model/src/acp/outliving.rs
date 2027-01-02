//! Requests that outlive the turn they were raised in. The host marks them
//! with fields of their own, so a request without those ends with its turn
//! as before.
//!
//! - An async question (`asyncDelivery` on an elicitation): the agent goes on
//!   without the answer. It stays until it is answered or its session closes.
//! - A native subagent's approval (`subagentId` on a permission request): it
//!   stays when the turn's end names it in `keptPermissions`, and goes when
//!   the subagent stops working.

use super::approvals::PendingElicitation;
use super::subagent::{Subagent, SubagentState};
use super::turn::PromptCompleteEvent;
use super::{Effect, State};

impl State {
    /// Drop the prompts a turn's end closed.
    pub(crate) fn end_turn_prompts(&mut self, event: &PromptCompleteEvent, fx: &mut Vec<Effect>) {
        let raised_here = |session: &str, agent: &str| session == event.session_id && agent == event.agent_id;
        self.pending_permissions
            .retain(|id, p| !raised_here(&p.session_id, &p.agent_id) || event.kept_permissions.contains(id));
        self.pending_questions.retain(|_, q| !raised_here(&q.session_id, &q.agent_id));
        self.pending_elicitations
            .retain(|_, e| !raised_here(&e.session_id, &e.agent_id) || e.async_delivery);
        if !event.kept_permissions.is_empty() {
            fx.push(Effect::info(
                "acp.outliving",
                format!("{} subagent approval(s) stay open after the turn", event.kept_permissions.len()),
            ));
        }
    }

    /// The approvals of a native subagent that stopped working are over.
    pub(crate) fn end_child_prompts(&mut self, session_id: &str, record: &Subagent, fx: &mut Vec<Effect>) {
        if !matches!(record.state, SubagentState::Idle { .. } | SubagentState::Unknown) {
            return;
        }
        let ended: Vec<String> = self
            .pending_permissions
            .values()
            .filter(|p| p.session_id == session_id && p.subagent_id.as_deref() == Some(record.id.as_str()))
            .map(|p| p.request_id.clone())
            .collect();
        if ended.is_empty() {
            return;
        }
        fx.push(Effect::info(
            "acp.outliving",
            format!("Dismissed {} approval(s) of a subagent that stopped working", ended.len()),
        ));
        for id in ended {
            self.pending_permissions.remove(&id);
            self.note_request_closed(&id);
        }
    }

    /// The session closed: its async questions and its subagents' approvals
    /// cannot be answered any more.
    pub(crate) fn end_outliving_prompts(&mut self, session_id: &str) {
        self.pending_elicitations.retain(|_, e| !(e.async_delivery && e.session_id == session_id));
        self.pending_permissions.retain(|_, p| !(p.subagent_id.is_some() && p.session_id == session_id));
    }

    /// The host listed what is pending in `session_id` up to `head_seq`. An
    /// async question from before that which it did not list is over: no
    /// turn end would clear it.
    pub fn note_listed_prompts(&mut self, session_id: &str, head_seq: u64) {
        self.book.listed_prompts.insert(session_id.to_owned(), head_seq as f64);
    }

    pub(crate) fn listed_before(&self, session_id: &str, event_seq: Option<f64>) -> bool {
        event_seq
            .filter(|seq| *seq > 0.0)
            .zip(self.book.listed_prompts.get(session_id))
            .is_some_and(|(seq, head)| seq <= *head)
    }

    /// The elicitation of `session_id` the agent waits for.
    pub fn blocking_elicitation(&self, session_id: &str) -> Option<&PendingElicitation> {
        self.pending_elicitations.values().find(|e| e.session_id == session_id && !e.async_delivery)
    }

    /// The async question `session_id` shows, and how many more wait.
    pub fn async_question(&self, session_id: &str) -> Option<(&PendingElicitation, usize)> {
        let mut open = self.pending_elicitations.values().filter(|e| e.session_id == session_id && e.async_delivery);
        let first = open.next()?;
        Some((first, open.count()))
    }
}
