//! Async questions (`asyncDelivery` on an elicitation) outlive the turn they
//! were raised in: the agent goes on without the answer. They stay until they
//! are answered or their session closes.

use super::State;
use super::approvals::PendingElicitation;

impl State {
    /// The session closed: its async questions cannot be answered any more.
    pub(crate) fn end_outliving_prompts(&mut self, session_id: &str) {
        self.pending_elicitations.retain(|_, e| !(e.async_delivery && e.session_id == session_id));
    }

    /// Whether an async question replayed at `event_seq` is settled by the
    /// host's list of pending prompts: no turn end would clear it.
    pub(crate) fn listed_before(&self, session_id: &str, event_seq: Option<f64>) -> bool {
        self.book.child_requests.listed_before(session_id, event_seq.filter(|seq| *seq > 0.0))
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
