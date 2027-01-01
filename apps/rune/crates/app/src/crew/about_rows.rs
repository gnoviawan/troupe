//! What About's tabs are built of: a part under its heading, a row's words and button, and what
//! stands in for a part that is not there. Each at a pointer's size, and at a finger's on a phone.

use rune::{Align, El, Icon, col, icon, row, text};
use theme::Tokens;
use theme::icons as i;
use ui::settings::{self, Heading, Layout};
use ui::type_::sans;
use ui::{Button, ButtonSize, ButtonVariant, SwitchSize};

use super::super::form_rows::{FADE, pressed};
use super::super::member_view::{older_title, older_ways};
use crate::State;

/// A part of the page: its title and note beside its card, over it where there is no room. A
/// phone reads them at 15 px. `meta` is a quiet count after the title.
pub(in crate::crew) fn part(t: &Tokens, phone: bool, key: &str, title: &str, meta: &str, note: &str, content: Vec<El>) -> El {
    part_with(t, phone, key, Heading { title, meta, description: note }, None, content)
}

/// [`part`] with a button under its note.
pub(super) fn part_with(t: &Tokens, phone: bool, key: &str, heading: Heading<'_>, action: Option<El>, content: Vec<El>) -> El {
    if !phone {
        return settings::section(t, key, heading, Layout::Split, action.into_iter().collect(), content);
    }
    let Heading { title, meta, description: note } = heading;
    let c = &t.colors;
    let title_line = row()
        .key("title")
        .w_full()
        .gap(8.0)
        .items_center()
        .child(text(title.to_owned()).font(sans(15.0, 500.0, 22.0)).color(c.foreground).role("heading").wrap().shrink().min_w(0.0))
        .children((!meta.is_empty()).then(|| text(meta.to_owned()).font(sans(13.0, 400.0, 18.0)).color(c.muted_foreground).single_line()));
    let head = col().key("head").w_full().gap(4.0).child(title_line).children(
        (!note.is_empty())
            .then(|| text(note.to_owned()).key("description").font(sans(15.0, 400.0, 22.0)).color(c.muted_foreground).wrap()),
    );
    let head = head.children(action.map(|action| row().key("action").w_full().pt(8.0).child(action)));
    col().key(key.to_owned()).role("group").label(title.to_owned()).w_full().gap(12.0).items_stretch().child(head).children(content)
}

/// An empty row of a card.
pub(super) fn shell(key: impl Into<String>, phone: bool) -> El {
    row()
        .key(key.into())
        .w_full()
        .min_h(if phone { 60.0 } else { 48.0 })
        .px(if phone { 14.0 } else { 16.0 })
        .py(8.0)
        .gap(12.0)
        .items_center()
}

/// A row's switch: small beside a pointer's words, and a finger's on a phone.
pub(super) fn switch_size(phone: bool) -> SwitchSize {
    if phone { SwitchSize::Default } else { SwitchSize::Sm }
}

/// A row's title, on one line.
pub(super) fn title(t: &Tokens, words: &str, phone: bool) -> El {
    text(words.to_owned())
        .font(sans(if phone { 15.0 } else { 12.0 }, 500.0, if phone { 20.0 } else { 16.0 }))
        .color(t.colors.foreground)
        .single_line()
        .truncate_fade_width(FADE)
}

/// The quiet words under a row's title. A phone has fewer of them on a line, so they get more lines.
pub(super) fn detail(t: &Tokens, words: &str, phone: bool) -> El {
    text(words.to_owned())
        .font(sans(if phone { 15.0 } else { 12.0 }, 400.0, if phone { 20.0 } else { 16.0 }))
        .color(t.colors.muted_foreground)
        .wrap()
        .max_lines(if phone { 4 } else { 2 })
}

/// A title over its detail, taking the room its row has left. Nothing is drawn for no detail.
pub(super) fn words(t: &Tokens, name: &str, under: &str, phone: bool) -> El {
    col()
        .key("words")
        .grow(1.0)
        .min_w(0.0)
        .gap(2.0)
        .child(title(t, name, phone))
        .children((!under.is_empty()).then(|| detail(t, under, phone)))
}

/// A row that only says something.
pub(super) fn says(t: &Tokens, key: impl Into<String>, words: &str, phone: bool) -> El {
    shell(key, phone).child(detail(t, words, phone).max_lines(6).grow(1.0).min_w(0.0))
}

/// A row that leads somewhere: a mark at its end, and the whole of it presses.
pub(in crate::crew) fn leads(t: &'static Tokens, out: El, label: &str, locked: bool, press: impl Fn(&mut State) + 'static) -> El {
    let c = &t.colors;
    let out = out
        .role("button")
        .label(label.to_owned())
        .focusable(!locked)
        .focus_ring(2.0, -2.0, c.focus_ring)
        .child(icon(&i::CHEVRON_RIGHT, 14.0).color(c.muted_foreground).a11y_hidden());
    let out = if locked { out.disabled(true).opacity(0.6) } else { out.hover(c.row_hover).press(c.row_hover) };
    pressed(out, locked, press)
}

/// The button at the end of a row: 28 px, and on a phone 44 with room for a finger.
pub(in crate::crew) fn button(
    t: &'static Tokens,
    key: impl Into<String>,
    label: &str,
    phone: bool,
    locked: bool,
    press: impl Fn(&mut State) + 'static,
) -> El {
    let out = Button::new(label)
        .variant(ButtonVariant::Secondary)
        .size(if phone { ButtonSize::Touch } else { ButtonSize::Xs })
        .disabled(locked)
        .build(t)
        .key(key.into())
        .shrink_by(0.0);
    pressed(if phone { out.min_w(72.0) } else { out }, locked, press)
}

/// What stands where a part has nothing to show: why, and what to do about it.
pub(super) fn blank(
    t: &'static Tokens,
    key: &str,
    glyph: &'static Icon,
    title: &str,
    detail: &str,
    phone: bool,
    action: Option<El>,
) -> El {
    let c = &t.colors;
    let (big, small, line) = if phone { (15.0, 15.0, 22.0) } else { (14.0, 12.0, 18.0) };
    col()
        .key(key.to_owned())
        .w_full()
        .gap(6.0)
        .px(if phone { 16.0 } else { 24.0 })
        .py(if phone { 24.0 } else { 32.0 })
        .items_center()
        .radius(8.0)
        .fill(c.card)
        .border(1.0, c.border)
        .child(icon(glyph, 20.0).color(c.muted_foreground).mb(4.0).a11y_hidden())
        .child(text(title.to_owned()).font(sans(big, 500.0, 20.0)).color(c.foreground).wrap().align(Align::Center))
        .child(
            text(detail.to_owned()).font(sans(small, 400.0, line)).color(c.muted_foreground).wrap().max_w(384.0).align(Align::Center),
        )
        .children(action.map(|action| row().key("action").pt(8.0).child(action)))
}

/// The computer runs a Troupe that does not know this part yet. `it` is what an update lets a person
/// do, from its verb on.
pub(super) fn older(s: &State, t: &'static Tokens, key: &str, glyph: &'static Icon, it: &str, phone: bool, again: El) -> El {
    blank(t, key, glyph, &older_title(s), &format!("Update it to {it}."), phone, Some(older_ways(t, again, phone)))
}
