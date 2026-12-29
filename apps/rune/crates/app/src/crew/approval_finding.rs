//! What looks wrong in a request, right over its answers: the sentences the computer made, in the
//! warning colour. They say what to look at and never that the rest is fine, so a request without
//! one has the card it always had. And why it asks at all, when that is not in the request itself.

use std::ops::Range;

use model::crew_finding_words::{COMMAND_MAY_SEND, EDIT_KEEPS_WHO, may_send};
use model::crew_request_words::Words;
use model::crew_requests::{ApprovalRequest, Finding};
use model::crew_talks::{asked_because_unseen, asks_because_unseen};
use rune::{Direction, El, TextStyle, col, icon, row, text};
use theme::Tokens;
use theme::icons as i;
use ui::type_::sans;
use ui::{Button, ButtonSize, ButtonVariant};

use super::approval_guard::Aim;
use super::approval_picture as picture;
use crate::State;

/// The mark, and the space after it. What stands under a sentence starts where its words do.
const MARK: f32 = 14.0;
const GAP: f32 = 8.0;

pub(super) const fn words_font(phone: bool) -> TextStyle {
    if phone { sans(15.0, 400.0, 22.0) } else { sans(14.0, 400.0, 20.0) }
}

/// The words over a card's buttons, in the size of what follows from a yes.
pub(super) fn over_buttons(words: String, phone: bool) -> El {
    text(words).font(words_font(phone))
}

/// How wide a line of words is in `list`, as it was drawn last. Before that the least there is: a
/// talk on the smallest phone, a narrow pane on a desktop.
fn room(s: &State, list: &str, phone: bool) -> f32 {
    let drawn = s.crew_ui.approval.checks_width.get(list).map(|width| width - MARK - GAP);
    drawn.unwrap_or(if phone { 190.0 } else { 240.0 })
}

/// The places of `says` that stay on one line: an address with what touches it, when the line has
/// the room. A longer one breaks inside, so that it is never cut.
fn unbroken(says: &str, values: &[Range<usize>], room: f32, phone: bool) -> Vec<Range<usize>> {
    let whole = |place: &Range<usize>| {
        let before = says[..place.start].char_indices().rev().find(|(_, c)| c.is_whitespace());
        let start = before.map_or(0, |(at, c)| at + c.len_utf8());
        let end = says[place.end..].find(char::is_whitespace).map_or(says.len(), |at| place.end + at);
        start..end
    };
    // A point for what rounding adds.
    let fits = |place: &Range<usize>| rune::text::measure(&says[place.clone()], &[], words_font(phone), None).0 + 1.0 <= room;
    values.iter().filter_map(|value| [whole(value), value.clone()].into_iter().find(&fits)).collect()
}

/// What looks wrong in `r`, the most important first. None when nothing was found, or by a computer
/// that does not look. Under the last one, once, the way to have the member look again.
pub(super) fn view(s: &State, t: &'static Tokens, r: &ApprovalRequest, phone: bool, aim: &Aim) -> Option<El> {
    if !r.looks_wrong() {
        return None;
    }
    let id = &r.request_id;
    let (shown, rest) = r.checks(s.crew_ui.approval.checks_open.contains(id));
    let folded = shown.len() < r.findings.len();
    let room = room(s, &aim.list, phone);
    let lines = shown.iter().enumerate().map(|(n, finding)| line(t, finding, format!("crew-approval-check-{n}-{id}"), phone, room));
    let lines = col().key(format!("crew-approval-checks-{id}")).w_full().gap(8.0).children(lines);
    let lines = match rest {
        0 => lines,
        rest if folded => lines.child(row().child(more(t, id, rest, phone))),
        rest => lines.child(unlisted(t, rest, phone)),
    };
    let ask = super::approval_check::button(s, t, r, phone, aim).map(|ask| row().child(under_words(ask, phone)));
    let list = aim.list.clone();
    Some(lines.children(looked_again(t, r, phone)).children(ask).on_layout_tx(move |s: &mut State, [_, _, width, _], tx| {
        let known = s.crew_ui.approval.checks_width.insert(list.clone(), width);
        if known.is_some_and(|known| (known - width).abs() < 0.5) {
            tx.live_only();
        }
    }))
}

/// `button` with its words where the sentences have theirs.
fn under_words(button: El, phone: bool) -> El {
    button.ml(MARK + GAP - if phone { 16.0 } else { 8.0 })
}

/// That the member was asked about all of this before and still uses it.
fn looked_again(t: &Tokens, r: &ApprovalRequest, phone: bool) -> Option<El> {
    let says = r.looked_again.clone().filter(|_| r.is_pending())?;
    let words = over_buttons(says, phone).color(t.colors.muted_foreground).wrap().ml(MARK + GAP);
    Some(words.role("status").key(format!("crew-approval-looked-again-{}", r.request_id)))
}

fn line(t: &Tokens, finding: &Finding, key: String, phone: bool, room: f32) -> El {
    let c = &t.colors;
    let says = finding.sentence();
    let values = finding.values();
    // The whole sentence, never fewer lines of it: a cut address is what one is warned about.
    let words = over_buttons(says.to_owned(), phone).color(c.warning).wrap_anywhere();
    let words = words.no_wrap_ranges(unbroken(says, &values, room, phone));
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
    let press = id.to_owned();
    let more = Button::new(format!("{rest} more to check"))
        .variant(ButtonVariant::Ghost)
        .size(if phone { ButtonSize::Touch } else { ButtonSize::Xs })
        .trailing(icon(&i::CHEVRON_RIGHT, 14.0).color(t.colors.muted_foreground).a11y_hidden())
        .build(t)
        .key(format!("crew-approval-checks-more-{id}"));
    under_words(more, phone).on_press(move |s: &mut State| {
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

/// Why this asks, or asked, when that is only because the person had not seen what was written in
/// Telegram. The way there, unless all of it was in front of them in this very talk.
pub(super) fn unseen_note(s: &State, t: &'static Tokens, r: &ApprovalRequest, phone: bool) -> Option<El> {
    let talk = r.unseen.clone().filter(|_| r.is_pending())?;
    let (id, looks) = (&r.request_id, &s.crew_ui.rooms.looks);
    let is_unseen = looks.is_unseen(&talk);
    let says = if is_unseen { asks_because_unseen } else { asked_because_unseen };
    let says = says(&s.crew_approval_name(r));
    let says = over_buttons(says, phone).color(t.colors.muted_foreground).wrap().key(format!("crew-approval-unread-{id}"));
    let is_left = is_unseen && (!s.talk_on_screen(&talk) || looks.first(&talk).is_some());
    let opens = is_left && s.talk_opens(&talk);
    let read = opens.then(|| {
        let read = Button::new("Read it").variant(ButtonVariant::Outline).size(if phone { ButtonSize::Touch } else { ButtonSize::Xs });
        let read = read.build(t).key(format!("crew-approval-read-{id}"));
        row().child(read.on_press(move |s: &mut State| s.read_unseen(&talk)))
    });
    Some(col().w_full().gap(8.0).child(says).children(read))
}

/// The same lines over the chat's own prompt for request `id`, which draws the answers this card
/// can't, and over them the files that go along.
pub(crate) fn over_prompt(s: &State, t: &'static Tokens, id: &str, phone: bool) -> Option<El> {
    let r = s.crew_ui.approvals.get(id)?;
    let list = super::approval_talk::PROMPT;
    let aim = Aim::at(s, list, id);
    let parts: Vec<El> = picture::beside(s, t, r, None, phone, list)
        .into_iter()
        .chain(view(s, t, r, phone, &aim))
        .chain(picture::lines(s, t, r, phone, list))
        .chain(unseen_note(s, t, r, phone))
        .collect();
    // The lines tell how wide they are, so the space around them is not theirs.
    (!parts.is_empty()).then(|| col().w_full().px(16.0).py(10.0).gap(12.0).children(parts))
}
