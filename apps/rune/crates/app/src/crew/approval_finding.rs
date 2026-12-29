//! What looks wrong in a request, right over its answers: the sentences the computer made, in the
//! warning colour. They say what to look at and never that the rest is fine, so a request without
//! one has the card it always had.

use model::crew_finding_words::{COMMAND_MAY_SEND, EDIT_KEEPS_WHO, may_send};
use model::crew_request_words::Words;
use model::crew_requests::{ApprovalRequest, Finding};
use rune::{Direction, El, col, icon, row, text};
use theme::Tokens;
use theme::icons as i;
use ui::type_::sans;
use ui::{Button, ButtonSize, ButtonVariant};

use crate::State;

/// The mark, and the space after it. What stands under a sentence starts where its words do.
const MARK: f32 = 14.0;
const GAP: f32 = 8.0;
/// Letters that fit on a line of the smallest phone. A longer address has to break inside.
const ONE_LINE: usize = 16;

/// The words over a card's buttons, in the size of what follows from a yes.
pub(super) fn over_buttons(words: String, phone: bool) -> El {
    text(words).font(if phone { sans(15.0, 400.0, 22.0) } else { sans(14.0, 400.0, 20.0) })
}

/// What looks wrong in `r`, the most important first. None when nothing was found, or by a computer
/// that does not look.
pub(super) fn view(s: &State, t: &'static Tokens, r: &ApprovalRequest, phone: bool) -> Option<El> {
    if !r.looks_wrong() {
        return None;
    }
    let id = &r.request_id;
    let (shown, rest) = r.checks(s.crew_ui.approval.checks_open.contains(id));
    let folded = shown.len() < r.findings.len();
    let lines = shown.iter().enumerate().map(|(n, finding)| line(t, finding, format!("crew-approval-check-{n}-{id}"), phone));
    let lines = col().key(format!("crew-approval-checks-{id}")).w_full().gap(8.0).children(lines);
    Some(match rest {
        0 => lines,
        rest if folded => lines.child(row().child(more(t, id, rest, phone))),
        rest => lines.child(unlisted(t, rest, phone)),
    })
}

fn line(t: &Tokens, finding: &Finding, key: String, phone: bool) -> El {
    let c = &t.colors;
    let says = finding.sentence();
    let values = finding.values();
    // The whole sentence, never fewer lines of it: a cut address is what one is warned about.
    let words = over_buttons(says.to_owned(), phone).color(c.warning).wrap_anywhere();
    let words = words.no_wrap_ranges(values.iter().filter(|place| says[(*place).clone()].chars().count() <= ONE_LINE).cloned());
    let words = values.into_iter().fold(words, |words, place| words.isolate(place, Direction::Ltr));
    row()
        .w_full()
        .gap(GAP)
        .items_start()
        .child(icon(&i::ALERT_TRIANGLE, MARK).color(c.warning).mt(if phone { 4.0 } else { 3.0 }).a11y_hidden())
        .child(words.grow(1.0).min_w(0.0).role("status").label(says.to_owned()).key(key))
}

/// Opens the rest in place. It goes with the press, so a second one hits nothing.
fn more(t: &'static Tokens, id: &str, rest: usize, phone: bool) -> El {
    let (size, side) = if phone { (ButtonSize::Touch, 16.0) } else { (ButtonSize::Xs, 8.0) };
    let press = id.to_owned();
    Button::new(format!("{rest} more to check"))
        .variant(ButtonVariant::Ghost)
        .size(size)
        .build(t)
        .key(format!("crew-approval-checks-more-{id}"))
        .ml(MARK + GAP - side)
        .on_press(move |s: &mut State| {
            s.crew_ui.approval.checks_open.insert(press.clone());
        })
}

/// The computer sends a few and counts the others.
fn unlisted(t: &Tokens, rest: usize, phone: bool) -> El {
    let words = if rest == 1 {
        "One more thing to check is not shown here.".to_owned()
    } else {
        format!("{rest} more things to check are not shown here.")
    };
    over_buttons(words, phone).color(t.colors.muted_foreground).wrap().ml(MARK + GAP)
}

/// Under the open field, where who gets it is what looks wrong: a new text does not mend that.
pub(super) fn edit_note(t: &Tokens, r: &ApprovalRequest, phone: bool) -> Option<El> {
    let note = || over_buttons(EDIT_KEEPS_WHO.to_owned(), phone).color(t.colors.muted_foreground).wrap();
    r.edit_keeps_who().then(|| note().key(format!("crew-approval-edit-keeps-{}", r.request_id)))
}

/// Over the buttons of a command that may send a mail, which nobody looks into.
pub(super) fn command_note(t: &Tokens, r: &ApprovalRequest, words: &Words, phone: bool) -> Option<El> {
    let sends = !r.looks_wrong() && words.command.as_deref().is_some_and(may_send);
    let note = || over_buttons(COMMAND_MAY_SEND.to_owned(), phone).color(t.colors.muted_foreground).wrap();
    sends.then(|| note().key(format!("crew-approval-may-send-{}", r.request_id)))
}

/// The same lines over the chat's own prompt for request `id`, which draws the answers this card
/// can't.
pub(crate) fn over_prompt(s: &State, t: &'static Tokens, id: &str, phone: bool) -> Option<El> {
    let r = s.crew_ui.approvals.get(id)?;
    view(s, t, r, phone).map(|lines| lines.px(16.0).py(10.0))
}
