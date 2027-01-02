//! The chrome of a question to the user, for `AskUserQuestion` and the question batch of a form:
//! the header with its window buttons, the numbered rows, the footer with the key hints, and the
//! bar the card folds to.

use rune::{El, col, el, icon, row, text};
use theme::Tokens;
use theme::icons as i;

use super::prompt_card::{Weight, answer, small, tag};
use crate::base::field_edge;
use crate::base::button::{GHOST_HOVER, GHOST_PRESS};
use crate::type_::{TEXT_BASE_MEDIUM, TEXT_SM, TEXT_SM_MEDIUM, TEXT_TOUCH, TEXT_TOUCH_MEDIUM, TEXT_XS_MEDIUM};
use crate::{Button, ButtonSize, ButtonVariant};

/// A question's place in its batch.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mark {
    Answered,
    Current,
    /// Skipped, or not reached yet.
    Open,
}

/// The batch's progress, a bar per question: `width` each, or shared out over the row.
pub fn progress(t: &Tokens, marks: &[Mark], width: Option<f32>) -> El {
    let c = &t.colors;
    let bar = |mark: &Mark| {
        let b = el().h(3.0).radius(crate::paint::PILL).fill(match mark {
            Mark::Answered => c.primary,
            Mark::Current => c.foreground,
            Mark::Open => c.muted,
        });
        match width {
            Some(w) => b.w(w).shrink(),
            None => b.grow(1.0),
        }
    };
    let bars = row().key("question-progress").gap(if width.is_some() { 3.0 } else { 4.0 }).items_center().a11y_hidden().children(marks.iter().map(bar));
    if width.is_some() { bars.shrink() } else { bars.w_full() }
}

/// "Leo asks" for a teammate, else what any chat's agent asks.
fn title(asker: Option<&str>, count: usize) -> String {
    match asker {
        Some(name) => format!("{name} asks"),
        None if count > 1 => "Agent questions".to_owned(),
        None => "Agent question".to_owned(),
    }
}

/// What the button that sends a single answer says.
pub fn submit_words(asker: Option<&str>) -> &'static str {
    if asker.is_some() { "Answer" } else { "Submit" }
}

/// The top of the card: its title, then the `controls` (pager, minimise, close), with the
/// progress of a batch under them.
pub fn header(t: &Tokens, asker: Option<&str>, marks: &[Mark], controls: Vec<El>, phone: bool) -> El {
    let font = if phone { TEXT_TOUCH_MEDIUM } else { TEXT_SM_MEDIUM };
    let line = row()
        .w_full()
        .gap(if phone { 2.0 } else { 8.0 })
        .items_center()
        .child(text(title(asker, marks.len())).font(font).color(t.colors.foreground).single_line().truncate().grow(1.0).min_w(0.0))
        .children(controls);
    let mut head = col().w_full().gap(10.0).pt(10.0).pb(4.0).pl(16.0).pr(8.0).child(line);
    if marks.len() > 1 {
        head = head.child(col().w_full().pr(8.0).child(progress(t, marks, None)));
    }
    head
}

/// The question: what it is about, its words, and the notes under them.
pub fn prompt(t: &Tokens, eyebrow: Option<&str>, heading: El, notes: &[&str], phone: bool) -> El {
    let note = |words: &str| text(words.to_owned()).font(small(phone)).color(t.colors.muted_foreground).wrap();
    col()
        .w_full()
        .gap(4.0)
        .px(16.0)
        .pt(12.0)
        .pb(8.0)
        .children(eyebrow.map(|e| note(e).a11y_hidden()))
        .child(heading.font(TEXT_BASE_MEDIUM).color(t.colors.foreground).wrap())
        .children(notes.iter().map(|n| note(n)))
}

/// `parseOptionLabel`: a trailing "(Recommended)" becomes the badge.
pub fn option_label(label: &str) -> (&str, bool) {
    let trimmed = label.trim_end();
    match trimmed.strip_suffix("(Recommended)") {
        Some(rest) => (rest.trim_end(), true),
        None => (label, false),
    }
}

/// `RowKey`: the option's number, which doubles as its shortcut. A picked row fills it.
fn number(t: &Tokens, n: usize, picked: bool, phone: bool) -> El {
    let c = &t.colors;
    let (fill, ink, font) = if picked { (c.primary_fill, c.primary_foreground, if phone { TEXT_TOUCH_MEDIUM } else { TEXT_XS_MEDIUM }) } else { (c.muted, c.muted_foreground, small(phone)) };
    let side = if phone { 24.0 } else { 18.0 };
    row().h(side).min_w(side).px(4.0).center().radius(4.0).fill(fill).child(text(n.to_string()).font(font).color(ink)).a11y_hidden()
}

/// The check of a row that several can hold.
pub fn check(t: &Tokens, on: bool) -> El {
    let c = &t.colors;
    let mark = row().size(16.0, 16.0).center().radius(4.0).a11y_hidden();
    if on { mark.fill(c.primary_fill).child(icon(&i::CHECK, 12.0).color(c.primary_foreground)) } else { mark.border(1.5, c.field_border) }
}

/// One numbered answer.
pub struct Choice<'a> {
    pub key: String,
    /// From 1.
    pub n: usize,
    pub label: &'a str,
    pub description: Option<&'a str>,
    pub picked: bool,
    pub multi: bool,
    pub phone: bool,
}

/// The row of `o`: its fill and its number say a pick; only a question that takes several has a
/// check box as well.
pub fn choice(t: &Tokens, o: Choice<'_>) -> El {
    let c = &t.colors;
    let (words, recommended) = option_label(o.label);
    let label = text(words.to_owned()).font(if o.phone { TEXT_TOUCH } else { TEXT_SM }).color(c.foreground).wrap().min_w(0.0).shrink();
    let badge = recommended.then(|| tag(t, None, "Recommended", o.phone));
    let mut body = col().grow(1.0).min_w(0.0).gap(2.0).child(row().w_full().gap(6.0).items_center().flex_wrap().child(label).children(badge));
    if let Some(d) = o.description {
        body = body.child(text(d.to_owned()).font(small(o.phone)).color(if o.picked { c.foreground } else { c.muted_foreground }).wrap());
    }
    // The number and the check stand on the label's line.
    let line = if o.phone { 24.0 } else { 20.0 };
    let beside = |e: El| row().h(line).items_center().child(e);
    let r = row()
        .key(o.key)
        .role(if o.multi { "checkbox" } else { "radio" })
        .label(o.label.to_owned())
        .checked(o.picked)
        .w_full()
        .min_h(if o.phone { 44.0 } else { 40.0 })
        .gap(10.0)
        .px(8.0)
        .py(10.0)
        .items_start()
        .radius(10.0)
        .focusable(true)
        .focus_ring(2.0, 0.0, c.focus_ring)
        .child(beside(number(t, o.n, o.picked, o.phone)))
        .child(body)
        .children(o.multi.then(|| beside(check(t, o.picked))));
    if o.picked { r.fill(c.foreground.alpha(crate::overlay::menu::MENU_PICKED)) } else { r.hover(c.foreground.alpha(GHOST_HOVER)).press(c.foreground.alpha(GHOST_PRESS)) }
}

/// The row that takes the user's own words in `field`, numbered after the last option.
pub fn own_answer(t: &Tokens, n: usize, typed: bool, field: El, phone: bool) -> El {
    let line = row()
        .w_full()
        .h(if phone { 44.0 } else { 40.0 })
        .mt(4.0)
        .gap(10.0)
        .px(8.0)
        .items_center()
        .radius(10.0)
        .child(number(t, n, typed, phone))
        .child(field.grow(1.0).min_w(0.0));
    field_edge(t, line)
}

/// The rows, named for assistive tech as one group.
pub fn choices(label: &str, multi: bool, rows: Vec<El>) -> El {
    col().role(if multi { "group" } else { "radiogroup" }).label(label.to_owned()).w_full().gap(2.0).px(8.0).pb(8.0).children(rows)
}

/// "The agent provided no options.", in place of the rows.
pub fn no_choices(t: &Tokens, asker: Option<&str>, phone: bool) -> El {
    text(asker.map_or_else(|| "The agent provided no options.".to_owned(), |name| format!("{name} gave no answers to pick from."))).font(small(phone)).color(t.colors.muted_foreground).px(16.0).pb(12.0)
}

/// The foot of the card: what the keys do (`rows` is how many the digits reach), how many are
/// picked or skipped, and the buttons, which take the next line in a narrow card. A phone has no
/// keys to name.
pub fn footer(t: &Tokens, rows: usize, status: Option<String>, buttons: Vec<El>, phone: bool) -> El {
    footer_with(t, rows, status, buttons, phone, "esc close")
}

/// [`footer`] with `escape` as the hint for the Escape key.
pub fn footer_with(t: &Tokens, rows: usize, status: Option<String>, buttons: Vec<El>, phone: bool, escape: &str) -> El {
    let c = &t.colors;
    let note = |words: String| text(words).font(small(phone)).color(c.muted_foreground);
    let hint = (rows > 0 && !phone).then(|| {
        let digits = if rows > 1 { format!("1–{}", rows.min(9)) } else { "1".to_owned() };
        note(format!("↑↓ move · {digits} pick · {escape}")).a11y_hidden()
    });
    // The status takes the room between, so it stands beside the buttons; on a line of their own
    // the buttons take it and keep the right edge.
    let status = status.map(|s| row().key("question-status").grow(99.0).justify_end().child(note(s)));
    row()
        .w_full()
        .gap(12.0)
        .py(8.0)
        .pl(16.0)
        .pr(8.0)
        .items_center()
        .flex_wrap()
        .border_sides([0.5, 0.0, 0.0, 0.0], c.border)
        .children(hint)
        .children(status)
        // Keyed: the status comes and goes before it, and a button keeps its focus.
        .child(row().key("question-buttons").grow(1.0).max_w_full().gap(8.0).items_center().justify_end().children(buttons))
}

/// The button that sends the answers or moves on; Return presses it.
pub fn send(t: &Tokens, label: &str, disabled: bool, phone: bool) -> El {
    let b = answer(t, label, Weight::Primary, phone).disabled(disabled);
    let ink = if disabled { t.colors.disabled_foreground } else { t.colors.primary_foreground };
    // Touch has no Return key to press here.
    let b = if phone { b } else { b.trailing(text("↵").font(TEXT_SM).color(ink).a11y_hidden()) };
    b.build(t)
}

/// A header window button (minimise, `×`), 44 points on a phone.
pub fn window_button(t: &Tokens, glyph: &'static rune::Icon, label: &str, phone: bool) -> El {
    quiet_icon(t, glyph, label, phone).side(28.0).build(t)
}

/// The pager's arrow, off at the batch's end.
pub fn page_button(t: &Tokens, glyph: &'static rune::Icon, label: &str, off: bool, phone: bool) -> El {
    quiet_icon(t, glyph, label, phone).disabled(off).build(t)
}

fn quiet_icon(t: &Tokens, glyph: &'static rune::Icon, label: &str, phone: bool) -> Button {
    let size = if phone { ButtonSize::Touch } else { ButtonSize::IconXs };
    Button::icon_only(glyph, label, size).variant(ButtonVariant::Ghost).glyph(14.0).rest_ink(t.colors.muted_foreground)
}

/// `Resume`, on the folded bar.
pub fn resume_button(t: &Tokens, phone: bool) -> El {
    let chevron = icon(&i::CHEVRON_UP, 14.0).color(t.colors.muted_foreground).a11y_hidden();
    answer(t, "Resume", Weight::Secondary, phone).trailing(chevron).build(t)
}

/// The card folded to one bar: the question on a line, the place in its batch, and Resume.
pub fn folded(t: &Tokens, asker: Option<&str>, heading: &str, marks: &[Mark], place: Option<String>, resume: El, phone: bool) -> El {
    let c = &t.colors;
    let batch = marks.len() > 1;
    // In a narrow pane the track gives way first: the place says the same.
    let words = col()
        .w(0.0)
        .grow(1.0)
        .min_w(84.0)
        .child(text(title(asker, marks.len())).font(small(phone)).color(c.muted_foreground).single_line().truncate())
        .child(text(heading.to_owned()).font(if phone { TEXT_TOUCH } else { TEXT_SM }).color(c.foreground).single_line().truncate());
    row()
        .key("question-minimized")
        .w_full()
        .h(if phone { 60.0 } else { 52.0 })
        .gap(12.0)
        .pl(14.0)
        .pr(8.0)
        .items_center()
        .child(icon(&i::MESSAGE_QUESTION, 16.0).color(c.primary).a11y_hidden())
        .child(words)
        .children((batch && !phone).then(|| progress(t, marks, Some(16.0))))
        .children(place.map(|p| text(p).font(small(phone)).color(c.muted_foreground)))
        .child(resume)
}
