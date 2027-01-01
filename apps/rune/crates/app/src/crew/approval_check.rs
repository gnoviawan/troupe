//! "Ask Mia to check": the computer refuses the request and has her look again at what looks wrong
//! in it. One press is one no and one message, however often it comes and over whichever link.

use model::crew_finding_words::ask_to_check;
use model::crew_requests::ApprovalRequest;
use rune::El;
use serde_json::json;
use theme::Tokens;
use troupe_protocol::ws::WsError;
use ui::overlay::ToastKind;
use ui::{Button, ButtonSize, ButtonVariant};

use super::approval_guard::Aim;
use super::approval_lost::MAYBE_ANSWERED;
use super::approvals::ApprovalCall;
use super::members::Call;
use crate::State;
use crate::sync::{CLOSED, Pending};

/// The button under what looks wrong. None where she can't be asked: by an older computer, from a
/// device that may not answer, when she left, and while another text for it is being written.
pub(super) fn button(s: &State, t: &'static Tokens, r: &ApprovalRequest, phone: bool, aim: &Aim) -> Option<El> {
    let id = r.request_id.clone();
    if !r.is_pending() || !s.crew_can_ask(r) {
        return None;
    }
    let ask = Button::new(ask_to_check(&s.crew_approval_name(r)))
        .variant(ButtonVariant::Ghost)
        .size(if phone { ButtonSize::Touch } else { ButtonSize::Xs })
        // A long name breaks the words and not the card.
        .wrap()
        .disabled(s.crew_answer_out(&id))
        .settling(aim.settles)
        .build(t)
        .key(format!("crew-approval-check-ask-{id}"));
    Some(ask.on_press(aim.press(move |s| s.crew_approval_check(&id))))
}

/// "Try again" on the line of a check whose member could not be asked.
pub(super) fn again(s: &State, t: &'static Tokens, r: &ApprovalRequest, phone: bool) -> Option<El> {
    let id = r.request_id.clone();
    (r.check_failed() && s.crew_can_ask(r)).then(|| {
        Button::new("Try again")
            .variant(ButtonVariant::Secondary)
            .size(if phone { ButtonSize::Touch } else { ButtonSize::Xs })
            .disabled(s.crew_answer_out(&id))
            .build(t)
            .key(format!("crew-approval-check-again-{id}"))
            .on_press(move |s: &mut State| s.crew_approval_check(&id))
    })
}

impl State {
    fn crew_can_ask(&self, r: &ApprovalRequest) -> bool {
        let is_there = self.crew.members.iter().any(|m| Some(&m.id) == r.member_id.as_ref());
        let editing = self.crew_ui.approval.editing.contains(&r.request_id);
        let wants = r.is_pending() && r.can_check && !editing || r.check_failed();
        wants && is_there && !self.crew_ui.approvals.view_only
    }

    pub(crate) fn crew_approval_check(&mut self, id: &str) {
        let request = self.crew_ui.approvals.get(id);
        if self.crew_answer_out(id) || !request.is_some_and(|r| self.crew_can_ask(r)) {
            return;
        }
        // The same command after a link that dropped, so the computer knows it for the same press.
        let command = match &self.crew_ui.approval.check_command {
            Some((of, command)) if of == id => command.clone(),
            _ => crate::ids::uuid(),
        };
        self.crew_ui.approval.check_command = Some((id.to_owned(), command.clone()));
        self.crew_answer_leaves(id, MAYBE_ANSWERED);
        log::info!("[crew.approvals] ask a member to look again");
        self.raw_call_with_command_id(
            "crew_request_check",
            json!({"requestId": id}),
            command,
            |_| Pending::Crew(Call::Approval(ApprovalCall::Check(id.to_owned()))),
        );
    }

    pub(super) fn crew_check_reply(&mut self, id: &str, error: Option<WsError>) {
        self.crew_ui.approval.busy.remove(id);
        if error.as_ref().is_none_or(|e| e.code != CLOSED) {
            self.crew_ui.approval.check_command = None;
        }
        // The watch carries what became of it.
        let Some(e) = error else { return };
        self.crew_approval_failed(id, &e, "Could not ask for that. Try again.");
        // The line of an answered request stays as it was, so the press needs a word of its own.
        let request = self.crew_ui.approvals.get(id).filter(|r| r.check_failed());
        if let Some(name) = request.filter(|_| e.code != CLOSED).map(|r| self.crew_approval_name(r)) {
            self.toasts.push(self.now, ToastKind::Error, format!("{name} still couldn't be asked."), None);
        }
    }
}

#[cfg(test)]
#[path = "approval_check_tests.rs"]
mod tests;
