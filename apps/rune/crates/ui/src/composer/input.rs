//! The composer's field: its pills, its keys before the editor, and the two hints drawn over it
//! (the recalled prompt's place and the suggested next prompt).

use std::rc::Rc;

use rune::{El, KeyEvent, PillStyle, Transition, Tx, icon, row, text, text_input};
use theme::Tokens;
use theme::icons as i;

use super::Pill;
use super::field::pill_of;
use super::view::{Hooks, OnKey, Place, Spec, tool_icon, waits};
use crate::Spinner;
use crate::base::bubble::BUBBLE_TEXT;
use crate::base::diff_stat_counts::tabular;
use crate::motion::{quick, reduced_motion, tween};
use crate::overlay::FieldMenu as _;
use crate::paint::pad;
use crate::type_::{TEXT_BASE, TEXT_TOUCH_MEDIUM, TEXT_XS};

/// Every pill's corner, and its inset from its glyph or words.
const PILL: PillStyle = PillStyle::new().radius(6.0).pad_x(6.0);

/// A pill's look by its kind. A skill is the accent on its own wash. A command is a quiet key
/// with an edge and no glyph: the `/` it starts with is its mark.
pub(super) fn pill_look(t: &Tokens, id: &str) -> PillStyle {
    let c = &t.colors;
    let pill = pill_of(id);
    if let Some(Pill::Command { .. }) = pill {
        return PILL.bg(c.foreground.alpha(0.06)).fg(c.foreground).ring(c.popover_edge, 0.5);
    }
    let glyph: &'static rune::Icon = match &pill {
        Some(Pill::Skill { .. }) => &i::SPARKLES,
        Some(Pill::File { abs_path, .. }) if abs_path.ends_with('/') => &i::FOLDER,
        Some(Pill::File { .. }) => &i::FILE_TEXT,
        Some(Pill::Context { .. } | Pill::Conversation { .. }) => &i::MESSAGE_SQUARE,
        Some(Pill::Tool { id }) => tool_icon(id),
        Some(Pill::Note { .. }) => &i::NOTE,
        Some(Pill::Canvas { .. }) => &i::LAYERS,
        Some(Pill::Command { .. }) | None => &i::FILE_TEXT,
    };
    let chosen = c.foreground.alpha(0.1);
    let (bg, ink) = match pill {
        Some(Pill::Canvas { .. } | Pill::Skill { .. }) => (c.primary.alpha(0.1), c.primary),
        Some(Pill::Conversation { .. }) => {
            return PILL.bg(c.foreground.alpha(0.06)).fg(c.foreground).ring(c.popover_edge, 0.5).icon(glyph);
        }
        _ => (chosen, c.foreground),
    };
    PILL.bg(bg).fg(ink).icon(glyph)
}

pub(super) fn field<S: 'static>(t: &'static Tokens, spec: &Spec, hooks: &Hooks<S>) -> El {
    let c = &t.colors;
    // One line, then up to six in a chat; the launcher has room for more.
    let (min_h, max_h) = match spec.place {
        Place::Start => (40.0, 160.0),
        Place::Chat => (24.0, 22.75 * 6.0),
        Place::Phone => (24.0, 120.0),
    };
    let (edit, change, key, paste, submit) = (
        hooks.edit.clone(),
        hooks.changed.clone(),
        field_keys(spec, hooks),
        hooks.paste.clone(),
        hooks.send.clone(),
    );
    let input = text_input(spec.edit, field_font(spec))
        .key(format!("{}-field", spec.key))
        .label("Message")
        .placeholder(spec.placeholder.clone(), if drawn_apart(spec) { c.muted_foreground.alpha(0.0) } else { placeholder_ink(t, spec) })
        .color(c.foreground)
        .w_full()
        .pill_style(move |id| pill_look(t, id))
        .on_edit_menu(rune::edit_access(move |s: &mut S| edit(s)))
        .on_input_change(move |s: &mut S, tx| change(s, tx))
        .on_input_key(move |s: &mut S, k, tx| key(s, k, tx))
        .on_input_paste(move |s: &mut S, content, tx| paste(s, content, tx))
        .on_submit(move |s: &mut S, tx| submit(s, tx))
        .disabled(spec.disabled);
    // React's placeholder is one line, clipped with an ellipsis (`::before` out of flow,
    // `white-space: nowrap; text-overflow: ellipsis`); a wrapped field would instead wrap the
    // hint over several lines, a character or two per line in a narrow pane. The field is
    // unwrapped only while it is empty, so typed text keeps its soft wrapping. A word longer than
    // the line, a link say, breaks (`overflow-wrap: anywhere`).
    let input = if spec.edit.text.is_empty() { input.nowrap() } else { input.wrap_anywhere() };
    rune::auto_grow(input, 1, 8).min_h(min_h).max_h(max_h)
}

/// The field's keys before the editor, in `ChatInputBar.handleKeyDown`'s order: prompt recall
/// (off on the phone), the host's keys (the open menu, Escape), then on a phone chat a plain
/// Return adds a new line, as a soft keyboard has no Shift+Return; only Send sends there.
fn field_keys<S: 'static>(spec: &Spec, hooks: &Hooks<S>) -> OnKey<S> {
    let recall = spec.place != Place::Phone && !spec.disabled;
    let phone_chat = spec.place == Place::Phone && spec.chat;
    let (history, key, edit, change) = (hooks.history.clone(), hooks.key.clone(), hooks.edit.clone(), hooks.changed.clone());
    Rc::new(move |s: &mut S, k: &KeyEvent, tx: &mut Tx| {
        if recall && history(s, k, tx) {
            return true;
        }
        if key(s, k, tx) {
            return true;
        }
        if phone_chat && phone_newline(k) {
            let shifted = KeyEvent { key: rune::Key::Enter, mods: rune::Mods { shift: true, ..k.mods } };
            edit(s).key_in(&shifted, None);
            change(s, tx);
            return true;
        }
        false
    })
}

/// A Return the phone turns into a new line: no Shift (already one), Cmd or Ctrl (they send).
pub fn phone_newline(k: &KeyEvent) -> bool {
    k.key == rune::Key::Enter && !k.mods.shift && !k.mods.cmd && !k.mods.ctrl
}

/// `ComposerHistoryHint`: "History 2/6" over the field while a recalled prompt shows, a 12/16
/// muted caption.
pub fn history_hint(t: &Tokens, key: &str, (index, total): (usize, usize)) -> El {
    let ink = t.colors.muted_foreground;
    pad(row().key(format!("{key}-history")).w_full(), [10.0, 16.0, 0.0, 16.0])
        .gap(6.0)
        .items_center()
        .live_region(rune::LiveRegion::Polite)
        .child(icon(&i::HISTORY, 12.0).color(ink).a11y_hidden())
        .child(text(format!("History {index}/{total}")).font(tabular(TEXT_XS)).color(ink))
}

fn placeholder_ink(t: &Tokens, spec: &Spec) -> rune::Color {
    if spec.disabled { t.colors.disabled_foreground } else { t.colors.muted_foreground }
}

/// A chat's empty field draws its placeholder as an element of its own, so it can give way to
/// "Resuming chat…" and come back; the field keeps the words for assistive tech.
fn drawn_apart(spec: &Spec) -> bool {
    spec.chat && spec.edit.text.is_empty() && !spec.placeholder.is_empty()
}

/// The placeholder over the empty field, blurred away while "Resuming chat…" has its place.
pub(super) fn placeholder_line(t: &Tokens, spec: &Spec) -> Option<El> {
    let away = waits(spec);
    drawn_apart(spec).then(|| {
        overlay_line(spec, "placeholder")
            .a11y_hidden()
            .opacity(if away { 0.0 } else { 1.0 })
            .opacity_motion(quick(t))
            .blur(if away && !reduced_motion() { SWAP_BLUR } else { 0.0 })
            .blur_motion(quick(t))
            // Typing replaces the placeholder at once.
            .transition(Transition::none())
            .child(text(spec.placeholder.clone()).font(field_font(spec)).color(placeholder_ink(t, spec)).single_line().truncate().shrink().min_w(0.0))
    })
}

/// "Resuming chat…" in the placeholder's place while a stopped chat reopens.
pub(super) fn resuming_line(t: &Tokens, spec: &Spec) -> El {
    let ink = t.colors.muted_foreground;
    let words = spec.talk.as_ref().map_or_else(|| "Resuming chat…".to_owned(), |talk| format!("Opening {}'s chat…", talk.name));
    let blur = if reduced_motion() { 0.0 } else { SWAP_BLUR };
    overlay_line(spec, "resuming")
        .gap(8.0)
        .role("status")
        .label(words.clone())
        .transition(Transition::asymmetric(Transition::blur(blur), Transition::none()))
        .transition_motion(quick(t), tween(0.0, t.easings.ease_out))
        .child(Spinner::new().size(12.0).decorative().build(ink, false))
        .child(text(words).font(field_font(spec)).color(ink).single_line().truncate().shrink().min_w(0.0))
}

/// The blur of the placeholder's swap.
const SWAP_BLUR: f32 = 2.0;

/// A line drawn over the empty field, where its first line is.
fn overlay_line(spec: &Spec, name: &str) -> El {
    row().key(format!("{}-{name}", spec.key)).absolute(0.0, 0.0).w_full().h(field_font(spec).line_px().max(24.0)).items_center()
}

/// `ComposerSuggestionHint`: the agent's predicted next prompt over the empty field's first
/// line, in the placeholder's place, then the key that takes it: `[suggestion …] [Tab]`. One
/// line: a long suggestion ends in an ellipsis and the key stays in view. The phone has no Tab
/// key: there the key is a `Use` button that takes the suggestion through the host's Tab, so
/// both fill the field the same way and neither sends. Out of flow, it never moves the caret
/// or grows the field; screen readers hear it once, as a sentence.
pub(super) fn suggestion_hint<S: 'static>(t: &Tokens, spec: &Spec, hooks: &Hooks<S>, text_value: &str, font: rune::TextStyle) -> El {
    let c = &t.colors;
    let phone = spec.place == Place::Phone;
    let spoken = format!("Suggestion: {text_value}. {}", if phone { "Use it with the Use button." } else { "Press Tab to use it." });
    // On the phone the row is the Use button's 44 points tall, centred on the 24-point line.
    let (top, min_h) = if phone { (-10.0, 44.0) } else { (0.0, 0.0) };
    let line = row()
        .key(format!("{}-suggestion", spec.key))
        .absolute(0.0, top)
        .min_h(min_h)
        .w_full()
        .items_center()
        .gap(6.0)
        .live_region(rune::LiveRegion::Polite)
        .label(spoken)
        .child(text(text_value.to_owned()).font(font).color(c.muted_foreground).single_line().truncate().shrink().min_w(0.0));
    if !phone {
        return line.child(crate::base::kbd::kbd(t, "Tab"));
    }
    let key = hooks.key.clone();
    let tab = KeyEvent { key: rune::Key::Tab, mods: rune::Mods::default() };
    // Phone floor (DESIGN.md): 15px text and a 44-point tap target. The chip stays small; the
    // pressable box around it is 44 by 44, centred on the field's line (the overlay is out of
    // flow, so the field does not grow).
    let chip = pad(row(), [0.0, 8.0, 0.0, 8.0])
        .radius(6.0)
        .border(1.0, c.field_border)
        .child(text("Use").font(TEXT_TOUCH_MEDIUM).color(c.foreground));
    let use_button = row()
        .key(format!("{}-suggestion-use", spec.key))
        .min_h(44.0)
        .min_w(44.0)
        .center()
        .child(chip)
        .role("button")
        .label("Use suggestion")
        .focusable(!spec.disabled)
        .on_press(move |s: &mut S, tx: &mut rune::Tx| {
            key(s, &tab, tx);
        });
    line.child(use_button)
}

/// The field's text style: the suggestion overlay draws in it so it sits where the placeholder
/// would.
pub(super) fn field_font(spec: &Spec) -> rune::TextStyle {
    match spec.place {
        Place::Phone => TEXT_BASE,
        _ => BUBBLE_TEXT,
    }
}
