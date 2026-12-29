//! A form that is filled in does not go away with one wrong press. Escape, a press beside it, its
//! ✕ and Back ask "Throw this away?" first, "Throw your changes away?" where it is saved already, and "Keep writing" is where the keyboard starts.
//!
//! A form takes part in three steps:
//! 1. it has a `pub(super) static FORM: Form`;
//! 2. every way out that a person can press by mistake calls [`leave`] with it;
//! 3. its `build` calls [`question`] last, into the layer of its menus.
//!
//! The form's own `close` calls [`closed`], because a save that lands closes it as well.

use rune::El;
use theme::Tokens;
use ui::overlay::{ConfirmDialog, ConfirmVariant};

use crate::State;

/// The question about something that is not saved anywhere yet.
pub(super) const NEW: &str = "Throw this away?";

/// The question about changes to something that stays.
pub(super) const CHANGES: &str = "Throw your changes away?";

pub(crate) struct Form {
    /// The question's layer is keyed `{key}-dialog`. No two forms share it.
    pub key: &'static str,
    /// The question: a new thing goes as a whole, and of a saved one only what was changed.
    pub title: fn(&State) -> &'static str,
    /// What is lost, or what stays, as one sentence.
    pub lost: fn(&State) -> String,
    /// Whether the form on screen holds something a person put in. A save on its way still lands,
    /// so then nothing would be thrown away.
    pub filled: fn(&State) -> bool,
    /// Closes the form and what is open on it.
    pub close: fn(&mut State),
}

/// Leave a form: at once when nothing was put in, and else after the question.
pub(super) fn leave(s: &mut State, form: &'static Form) {
    if (form.filled)(s) {
        s.crew_ui.throw_away = Some(form);
    } else {
        (form.close)(s);
    }
}

/// The form closed, so nothing asks about it any more.
pub(super) fn closed(s: &mut State) {
    s.crew_ui.throw_away = None;
}

/// The question, over the form it is about.
pub(super) fn question(s: &State, t: &'static Tokens, form: &'static Form, phone: bool, layer: &mut Vec<El>) {
    if s.crew_ui.throw_away.is_none_or(|asked| asked.key != form.key) {
        return;
    }
    ConfirmDialog::new(form.key, (form.title)(s), (form.lost)(s))
        .variant(ConfirmVariant::Danger)
        .cancel_label("Keep writing")
        .confirm_label("Throw away")
        .phone(phone)
        .open(true)
        .on_cancel(closed)
        .on_confirm(form.close)
        .build(t, layer);
}
