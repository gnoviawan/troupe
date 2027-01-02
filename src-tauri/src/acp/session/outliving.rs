//! Async questions (Codex `request_user_input_async`) outlive the prompt turn
//! they were raised in: the agent goes on without the answer, so the end of a
//! turn, also a cancelled one, leaves them open. They end with their answer
//! or their session.

use std::collections::HashSet;

use super::{DriverState, PendingElicitation};

#[derive(Default)]
pub(super) struct Outliving {
    /// Ids of the pending elicitations that are async questions.
    questions: HashSet<String>,
    /// Set only inside [`DriverState::end_turn_elicitations`].
    sparing: bool,
}

impl DriverState {
    fn prune_outliving(&mut self) {
        let questions = &self.pending_elicitations;
        self.outliving
            .questions
            .retain(|id| questions.contains_key(id));
    }

    /// Mark the pending elicitation `request_id` as an async question. Only a
    /// chat the driver holds keeps one: an orchestrated child's requests end
    /// with its run. Returns whether it was marked.
    pub(crate) fn keep_question_open(&mut self, request_id: &str) -> bool {
        self.prune_outliving();
        let held = self
            .pending_elicitations
            .get(request_id)
            .is_some_and(|item| self.session_roots.contains_key(&item.session_id));
        if held {
            self.outliving.questions.insert(request_id.to_string());
        }
        held
    }

    pub(crate) fn is_open_question(&self, request_id: &str) -> bool {
        self.outliving.questions.contains(request_id)
            && self.pending_elicitations.contains_key(request_id)
    }

    /// Pending elicitations an agent waits for. An async question holds
    /// nothing up, so it does not keep an idle agent alive.
    pub(super) fn blocking_elicitations(&self) -> usize {
        let open = self
            .outliving
            .questions
            .iter()
            .filter(|id| self.pending_elicitations.contains_key(*id))
            .count();
        self.pending_elicitations.len() - open
    }

    /// The elicitations that end with a turn of `session_id`, or with a stop
    /// of it: all but its async questions.
    pub(crate) fn end_turn_elicitations(&mut self, session_id: &str) -> Vec<PendingElicitation> {
        self.outliving.sparing = true;
        let drained = self.drain_session_elicitations(session_id);
        self.outliving.sparing = false;
        drained
    }

    /// Whether the drain under way leaves the async question `id` open.
    pub(super) fn spares_question(&self, id: &str) -> bool {
        self.outliving.sparing && self.outliving.questions.contains(id)
    }
}
