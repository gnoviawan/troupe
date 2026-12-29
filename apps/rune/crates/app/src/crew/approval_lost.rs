//! An answer whose link dropped before the host said yes or no. The host may have it, so the card
//! asks for nothing and says so until the host's list has come over the new link.

use model::crew_requests::ApprovalRequest;

use crate::State;

pub(super) const MAYBE_ALLOWED: &str =
    "The connection dropped. This may have been allowed already.";
pub(super) const MAYBE_ANSWERED: &str =
    "The connection dropped. This may have been answered already.";
pub(super) const MAYBE_SENT: &str = "The connection dropped. Your version may have gone already.";

impl State {
    /// What the card says when the link drops on this answer.
    pub(super) fn crew_lost_words(&self, id: &str, option: Option<&str>) -> &'static str {
        let request = self.crew_ui.approvals.get(id);
        let mut options = request.into_iter().flat_map(|r| &r.options);
        let yes =
            options.any(|o| Some(o.option_id.as_str()) == option && o.kind.starts_with("allow"));
        if yes {
            MAYBE_ALLOWED
        } else {
            MAYBE_ANSWERED
        }
    }

    /// The link dropped with an answer to `id` on it. False when no card gave that answer, so that
    /// whoever did tells the user.
    pub(crate) fn crew_answer_lost(&mut self, id: &str) -> bool {
        let ui = &mut self.crew_ui.approval;
        let Some(words) = ui.going.remove(id) else {
            return false;
        };
        log::warn!("[crew.approvals] the link dropped before an answer was heard of");
        let request = self.crew_ui.approvals.get(id);
        if request.is_some_and(ApprovalRequest::is_pending) {
            ui.unsure.insert(id.to_owned(), words);
        }
        true
    }

    /// Whether an answer to `id` was lost with its link and the host's list has not come since.
    pub(super) fn crew_answer_unsure(&self, id: &str) -> Option<&'static str> {
        self.crew_ui.approval.unsure.get(id).copied()
    }
}

#[cfg(test)]
#[path = "approval_lost_tests.rs"]
mod tests;
