//! The card of a question the agent asked without waiting for the answer. It stands over the
//! composer and the approvals, and leaves both usable.

use rune::{El, col};
use theme::Tokens;

use crate::State;

/// The card of `session_id`'s async question. It steps aside while another card stands in the
/// composer's place, and comes back after.
pub(crate) fn card(s: &State, t: &'static Tokens, session_id: &str, phone: bool) -> Option<El> {
    let (question, more) = s.session.chat.acp.async_question(session_id)?;
    if crate::chat_strips::closed(s, session_id) || crate::chat_docks::standing_in(s, session_id) {
        return None;
    }
    let empty = ui::chat::elicitation::Form::default();
    let form = s.session.chat.reader.form_of(&question.request_id).unwrap_or(&empty);
    let hooks = ui::chat::elicitation::Hooks {
        toast: |s: &mut State, why: &str| s.toast_error(why, ""),
        request_link: |s: &mut State, url: &str| s.request_link_open(url),
        form: |s: &mut State, id: &str| s.session.chat.reader.form(id),
    };
    let card = ui::chat::async_question::card(t, question, more, form, phone, crate::chat_view::lenses(), hooks, crate::chat_docks::asker(s, session_id))
        .unwrap_or_else(|| crate::chat_view::elicitation_prompt(s, t, question, phone, &mut Vec::new()));
    Some(col().key(format!("async-question-dock-{session_id}")).w_full().shrink().min_h(0.0).child(card))
}
