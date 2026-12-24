//! Host credential card. Typed values never enter the model or chat transcript.
use crate::{State, sync::Pending};
use model::acp::approvals::PendingQuestion;
use rune::{El, TextEdit, col, row, text};
use serde_json::{Value, json};
use theme::Tokens;
use troupe_protocol::ws::WsError;
use ui::{Button, ButtonSize, ButtonVariant, Input};
pub(crate) struct Form {
    pub edit: TextEdit,
    pub busy: bool,
    pub error: String,
}
impl Default for Form {
    fn default() -> Self {
        Self {
            edit: TextEdit::default().secure(),
            busy: false,
            error: String::new(),
        }
    }
}
impl State {
    fn submit_secret(&mut self, id: &str, session: &str, cancel: bool) {
        let form = self.session.chat.secret_cards.entry(id.into()).or_default();
        if form.busy {
            return;
        }
        if !cancel && form.edit.text.chars().count() < 4 {
            form.error = "Credential requires at least 4 characters.".into();
            return;
        }
        let mut edit = std::mem::replace(&mut form.edit, TextEdit::default().secure());
        let value = std::mem::take(&mut edit.text);
        form.busy = true;
        form.error.clear();
        self.raw_call("answer_secret", json!({ "questionId": id, "sessionId": session, "value": if cancel { None } else { Some(value) } }), Pending::SecretAnswer(id.into()));
    }
    pub(crate) fn credential_card_replied(
        &mut self,
        id: &str,
        result: Result<Option<Value>, WsError>,
    ) {
        if let Some(form) = self.session.chat.secret_cards.get_mut(id) {
            form.busy = false;
            if result.is_err() {
                form.error = "Could not save credential. Try again.".into();
            }
        }
    }
}
pub(crate) fn card(s: &State, t: &'static Tokens, q: &PendingQuestion, phone: bool) -> El {
    let empty = Form::default();
    let form = s.session.chat.secret_cards.get(&q.question_id).unwrap_or(&empty);
    let id = q.question_id.clone();
    let (save, cancel, enter) = (id.clone(), id.clone(), id.clone());
    let (session, cancel_session, enter_session) = (
        q.session_id.clone(),
        q.session_id.clone(),
        q.session_id.clone(),
    );
    let size = if phone {
        ButtonSize::Touch
    } else {
        ButtonSize::Xs
    };
    col()
        .w_full()
        .gap(8.0)
        .px(16.0)
        .py(16.0)
        .child(text(q.question_id.split(':').nth(1).unwrap_or_default()))
        .child(text(q.question.as_str().unwrap_or_default().to_owned()))
        .child(
            Input::new(&form.edit)
                .coarse(phone)
                .disabled(form.busy)
                .label(q.question_id.split(':').nth(1).unwrap_or_default())
                .build(t)
                .secure()
                .on_edit(move |s: &mut State| {
                    &mut s.session.chat.secret_cards.entry(id.clone()).or_default().edit
                })
                .on_submit(move |s: &mut State, _: &mut rune::Tx| {
                    s.submit_secret(&enter, &enter_session, false)
                }),
        )
        .child(text(form.error.clone()))
        .child(
            row()
                .gap(8.0)
                .child(
                    Button::new("Save")
                        .size(size)
                        .disabled(form.busy)
                        .build(t)
                        .on_press(move |s: &mut State| s.submit_secret(&save, &session, false)),
                )
                .child(
                    Button::new("Cancel")
                        .variant(ButtonVariant::Outline)
                        .size(size)
                        .disabled(form.busy)
                        .build(t)
                        .on_press(move |s: &mut State| {
                            s.submit_secret(&cancel, &cancel_session, true)
                        }),
                ),
        )
}

#[cfg(test)]
#[path = "secret_card_tests.rs"]
mod tests;
