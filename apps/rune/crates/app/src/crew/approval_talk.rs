//! Which request a talk shows: a chat, or one turn in a group. It shows one at a time, and always
//! one that can be answered there. The card, the pause before it takes a press (`approval_guard`)
//! and "1 more after this" all ask here, so no card stands there with buttons that do nothing.

use model::acp::approvals::PendingPermission;
use model::acp::Event;
use model::crew_requests::ApprovalRequest;

use super::approvals::Sent;
use crate::State;

/// Where the chat's own prompt stands (`card_places`).
pub(crate) const PROMPT: &str = "permission-dock";

/// What a chat of the crew asks the user now.
#[derive(Clone, Copy, Debug)]
pub(crate) enum Ask<'a> {
    /// The crew's card.
    Card(&'a ApprovalRequest),
    /// The chat's own prompt, which has every answer the AI offers.
    Prompt(&'a PendingPermission),
}

impl State {
    /// Whether what this chat asks is the crew's to answer: any chat of a teammate, their own, a
    /// routine's or one the user only reads.
    pub(crate) fn crew_asks_in(&self, session: &str) -> bool {
        self.crew_chat_member(session).is_some() || self.crew.only_to_read(session)
    }

    /// Whether the crew's card has an answer for `r`, or says why this device has none.
    fn crew_card_does(&self, r: &ApprovalRequest) -> bool {
        self.crew_ui.approvals.view_only || r.offer(false).answerable()
    }

    /// What the chat asks: the request that waits the longest of those that can be answered in it,
    /// by the card or by the prompt that the chat brought. One that only the list knows and no card
    /// can answer never stands before another. None for a chat that is not the crew's.
    pub(crate) fn crew_ask(&self, session: &str) -> Option<Ask<'_>> {
        if !self.crew_asks_in(session) {
            return None;
        }
        let approvals = &self.crew_ui.approvals;
        let prompts = &self.session.chat.acp.pending_permissions;
        let waiting = || approvals.pending().filter(move |r| r.session_id == session);
        for r in waiting() {
            if self.crew_card_does(r) {
                return Some(Ask::Card(r));
            }
            let unsure = self.crew_answer_unsure(&r.request_id).is_some();
            if let Some(prompt) = prompts.get(&r.request_id).filter(|_| !unsure) {
                return Some(Ask::Prompt(prompt));
            }
        }
        // The chat can hear of its request before the list does, and an older host has no list.
        let mut own = self.session.chat.acp.waiting_permissions(session).into_iter();
        if let Some(prompt) = own.find(|p| approvals.get(&p.request_id).is_none()) {
            return Some(Ask::Prompt(prompt));
        }
        // The answers of the last one are still on their way to this chat, or the user's answer was
        // lost with its link, which the card says.
        let mut rest = waiting().filter(|r| {
            let id = &r.request_id;
            self.crew_answer_unsure(id).is_some() || !self.crew_answer_out(id)
        });
        rest.next().map(Ask::Card)
    }

    /// The request that a teammate's chat draws among its messages, in Crew's reading view.
    pub(crate) fn crew_chat_request(&self, session: &str) -> Option<&ApprovalRequest> {
        self.crew_member_for_chat(session)
            .filter(|_| self.session.chat.loaded.contains(session))?;
        self.crew_asked_card(session)
    }

    /// The request of a teammate's chat where Crew's reading view does not draw it, which is in Code.
    /// Its card stands over the message box there, or over the question that stands in its place.
    /// Also in the reading view while the messages are not here and the chat brought the request, or
    /// when they did not come: whoever is asked can always answer.
    pub(crate) fn crew_dock_request(&self, session: &str) -> Option<&ApprovalRequest> {
        let r = self.crew_asked_card(session)?;
        let reads = self.crew_member_for_chat(session).is_some();
        let brought = || {
            self.session
                .chat
                .acp
                .pending_permissions
                .contains_key(&r.request_id)
        };
        let chat = &self.session.chat;
        let opening = || !chat.loaded.contains(session) && (brought() || chat.restore.error(session).is_some());
        (!reads || opening()).then_some(r)
    }

    fn crew_asked_card(&self, session: &str) -> Option<&ApprovalRequest> {
        match self.crew_ask(session)? {
            Ask::Card(r) => Some(r),
            Ask::Prompt(_) => None,
        }
    }

    /// The request a member chat shows because it was answered here and the host's list has not
    /// come yet: the card stays where it is until the line that takes its place.
    pub(crate) fn crew_chat_answering(&self, session: &str) -> Option<(&ApprovalRequest, &Sent)> {
        self.crew_member_for_chat(session)?;
        let sent = self.crew_ui.approval.sent.iter();
        sent.filter(|(_, sent)| sent.prompt.session_id == session)
            .find_map(|(id, sent)| {
                let r = self.crew_ui.approvals.get(id)?;
                (r.is_pending() && self.crew_card_does(r)).then_some((r, sent))
            })
    }

    /// The requests that wait in the talk `r` is in, itself among them, oldest first. A turn in a
    /// group has its own. One that was answered by the chat's prompt a moment ago is not counted.
    pub(super) fn crew_queue<'a>(
        &'a self,
        r: &'a ApprovalRequest,
        in_turn: bool,
    ) -> impl Iterator<Item = &'a ApprovalRequest> {
        self.crew_ui.approvals.pending().filter(move |x| {
            let same = x.session_id == r.session_id && (!in_turn || x.turn_id == r.turn_id);
            same && (x.request_id == r.request_id || !self.crew_prompt_answered(x))
        })
    }

    fn crew_prompt_answered(&self, r: &ApprovalRequest) -> bool {
        let prompts = &self.session.chat.acp.pending_permissions;
        !self.crew_card_does(r)
            && self.crew_answer_out(&r.request_id)
            && !prompts.contains_key(&r.request_id)
    }

    /// Whether its group's turn shows `r` now: the one that waits the longest of those a card can
    /// answer. One that no card can comes last, with the way to the chat that can.
    pub(super) fn crew_turn_shows(&self, r: &ApprovalRequest) -> bool {
        let first = self.crew_queue(r, true).find(|x| self.crew_card_does(x));
        let first = first.or_else(|| self.crew_queue(r, true).next());
        first.is_some_and(|first| first.request_id == r.request_id)
    }

    /// An answer to the chat's own prompt. It can come to stand where the crew's card was, so it
    /// has the same pause, and until the host's list has the answer it does not ask again.
    pub(crate) fn crew_prompt_step(&mut self, event: Event) {
        if let Event::RespondPermission(id, option) = &event {
            if !self.crew_card_settled(PROMPT, id, self.now) {
                log::info!("[crew.approvals] a press came before the prompt had stood long enough");
                return;
            }
            if self
                .crew_ui
                .approvals
                .get(id)
                .is_some_and(ApprovalRequest::is_pending)
            {
                self.crew_answer_leaves(id, self.crew_lost_words(id, option.as_deref()));
            }
        }
        self.acp_step(event);
    }
}

#[cfg(test)]
#[path = "approval_talk_tests.rs"]
mod tests;
