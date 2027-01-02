//! Requests of native subagents that outlive their chat's turn. The host marks
//! each with `subagentId` and announces its end itself (`permission_resolved`,
//! `question_cancelled`, `elicitation_cancelled`), so a `prompt_complete`
//! leaves it. A request without the mark ends with its turn.

use std::collections::{BTreeMap, VecDeque};

use serde::Deserialize;

use super::{Effect, State};

/// Marks kept. One outlives its request while an answer is on its way, so a
/// refused answer brings the request back still marked.
const MARKS: usize = 256;

#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ElicitationCancelledEvent {
    pub request_id: String,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct ChildRequests {
    /// Marked request ids, oldest first.
    marked: VecDeque<String>,
    /// Per session, the log head whose pending requests the host listed.
    listed: BTreeMap<String, f64>,
}

impl ChildRequests {
    pub(crate) fn keeps(&self, id: &str) -> bool {
        self.marked.iter().any(|marked| marked == id)
    }

    fn mark(&mut self, id: &str) {
        if self.keeps(id) {
            return;
        }
        self.marked.push_back(id.to_owned());
        if self.marked.len() > MARKS {
            self.marked.pop_front();
        }
    }

    /// Whether the host's list of `session_id` covers log seq `seq`.
    pub(crate) fn listed_before(&self, session_id: &str, seq: Option<f64>) -> bool {
        matches!((seq, self.listed.get(session_id)), (Some(seq), Some(head)) if seq <= *head)
    }

    fn forget(&mut self, id: &str) {
        self.marked.retain(|marked| marked != id);
    }
}

impl State {
    /// The host listed the requests of `session_id` that waited at log seq
    /// `head`. A child request replayed from at or before it adds nothing:
    /// the list holds it, or it is over.
    pub fn note_listed_requests(&mut self, session_id: &str, head: u64) {
        self.book
            .child_requests
            .listed
            .insert(session_id.to_owned(), head as f64);
    }

    /// Read the mark of an arriving request. False when the request is a
    /// replay the host's list already settled.
    pub(crate) fn admit_child_request(
        &mut self,
        session_id: &str,
        id: &str,
        child: Option<&str>,
        seq: Option<f64>,
    ) -> bool {
        if child.is_none_or(str::is_empty) {
            return true;
        }
        let book = &mut self.book.child_requests;
        if let (Some(seq), Some(head)) = (seq, book.listed.get(session_id))
            && seq <= *head
        {
            return false;
        }
        book.mark(id);
        true
    }

    /// Drop the requests `agent_id` raised in `session_id` for the turn that
    /// ended.
    pub(crate) fn drop_turn_requests(
        &mut self,
        session_id: &str,
        agent_id: &str,
        fx: &mut Vec<Effect>,
    ) {
        let marks = &self.book.child_requests;
        let mut kept = 0;
        let mut stays = |id: &String, session: &str, agent: &str| {
            if session != session_id || agent != agent_id {
                return true;
            }
            let keep = marks.keeps(id);
            kept += usize::from(keep);
            keep
        };
        self.pending_permissions
            .retain(|id, p| stays(id, &p.session_id, &p.agent_id));
        self.pending_questions
            .retain(|id, q| stays(id, &q.session_id, &q.agent_id));
        self.pending_elicitations
            .retain(|id, e| e.async_delivery || stays(id, &e.session_id, &e.agent_id));
        if kept > 0 {
            fx.push(Effect::info(
                "acp.childRequests",
                format!("Kept {kept} subagent request(s) after the turn ended"),
            ));
        }
    }

    pub(crate) fn forget_child_request(&mut self, id: &str) {
        self.book.child_requests.forget(id);
    }

    pub(crate) fn on_elicitation_cancelled(&mut self, event: ElicitationCancelledEvent) {
        self.note_request_closed(&event.request_id);
        self.forget_child_request(&event.request_id);
        self.pending_elicitations.remove(&event.request_id);
    }

    /// A closed chat's child requests go with it, also when its agent died
    /// without announcing their ends.
    pub(crate) fn drop_child_requests(&mut self, session_id: &str) {
        let marks = &self.book.child_requests;
        let stays = |id: &String, session: &str| session != session_id || !marks.keeps(id);
        self.pending_permissions
            .retain(|id, p| stays(id, &p.session_id));
        self.pending_questions
            .retain(|id, q| stays(id, &q.session_id));
        self.pending_elicitations
            .retain(|id, e| stays(id, &e.session_id));
    }
}
