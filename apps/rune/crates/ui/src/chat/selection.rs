//! `SelectionContextLayer`: text selected in a chat's messages becomes a selection context in
//! its composer. A finished pointer selection floats an "Add to context" button over it (under
//! it near the transcript's top); Cmd+L on macOS, Ctrl+L elsewhere, adds it from the keyboard.

use crate::glass::Float as _;
use rune::{El, KeyEvent, row, text};
use theme::Tokens;
use theme::icons as i;

use crate::type_::{TEXT_TOUCH, TEXT_TOUCH_MEDIUM, TEXT_XS_MEDIUM};

pub const BUTTON_HEIGHT: f32 = 32.0;
const BUTTON_GAP: f32 = 6.0;
/// About half the "Add to context | Save to Notes" bar's width plus a margin: keeps the
/// centred bar inside the list (`clampBarCentre`).
const EDGE_INSET: f32 = 200.0;

/// The shortcut as the button's hint shows it.
#[must_use]
pub fn shortcut_label(mac: bool) -> &'static str {
    if mac { "\u{2318}L" } else { "Ctrl+L" }
}

/// `isAddShortcut`: L with Cmd on macOS (Ctrl elsewhere), no Shift or Alt.
#[must_use]
pub fn is_add_shortcut(key: &KeyEvent, mac: bool) -> bool {
    selection_shortcut(key, mac, false)
}

/// `isSaveToNotesShortcut`: Cmd/Ctrl+Shift+L, no Alt.
pub fn is_save_shortcut(key: &KeyEvent, mac: bool) -> bool {
    selection_shortcut(key, mac, true)
}

fn selection_shortcut(key: &KeyEvent, mac: bool, shift: bool) -> bool {
    let letter = match &key.key {
        rune::Key::Text(t) => t.eq_ignore_ascii_case("l"),
        rune::Key::Command(c) => c.eq_ignore_ascii_case(&'l'),
        _ => false,
    };
    let m = key.mods;
    if !letter || m.shift != shift || m.alt {
        return false;
    }
    if mac { m.cmd && !m.ctrl } else { m.ctrl && !m.logo }
}

/// Where the button goes: the horizontal centre and the top edge, in window points, from the
/// selection's line boxes and the transcript's rect (`[x, y, w, h]` each). None when nothing
/// is selected or the selection scrolled out of the transcript.
#[must_use]
pub fn anchor(boxes: &[[f32; 4]], transcript: [f32; 4], height: f32) -> Option<(f32, f32)> {
    let first = boxes.first()?;
    let (mut left, mut top, mut right, mut bottom) = (first[0], first[1], first[0] + first[2], first[1] + first[3]);
    for b in &boxes[1..] {
        left = left.min(b[0]);
        top = top.min(b[1]);
        right = right.max(b[0] + b[2]);
        bottom = bottom.max(b[1] + b[3]);
    }
    let [lx, ly, lw, lh] = transcript;
    if bottom < ly || top > ly + lh {
        return None;
    }
    let centre = (left + right) / 2.0;
    // A list too narrow for the bar centres it (`clampBarCentre`).
    let x = if lw > EDGE_INSET * 2.0 { centre.clamp(lx + EDGE_INSET, lx + lw - EDGE_INSET) } else { lx + lw / 2.0 };
    let below = top - ly < height + BUTTON_GAP;
    let y = if below { bottom + BUTTON_GAP } else { top - height - BUTTON_GAP };
    Some((x, y))
}

/// The "Add to context" button, centred on `x` with its top at `y`. `hover` hears the pointer
/// enter and leave it: a press on it clears the text selection before its release lands.
/// `on_note_drag` makes Save to Notes draggable onto the Notes panel (desktop).
#[allow(clippy::too_many_arguments)]
pub fn button<S: 'static>(
    t: &'static Tokens,
    (x, y): (f32, f32),
    phone: bool,
    mac: bool,
    notes: bool,
    on_add: impl Fn(&mut S, &mut rune::Tx) + 'static,
    on_notes: impl Fn(&mut S, &mut rune::Tx) + 'static,
    hover: impl Fn(&mut S, bool) + 'static,
    on_note_drag: Option<impl Fn(&mut S, &rune::Drag, &mut rune::Tx) + 'static>,
) -> El {
    let c = &t.colors;
    let shortcut = shortcut_label(mac);
    let save_shortcut = if mac { "\u{2318}\u{21e7}L" } else { "Ctrl+Shift+L" };
    let font = if phone { TEXT_TOUCH_MEDIUM } else { TEXT_XS_MEDIUM };
    let chip = |key: &'static str, glyph: &'static rune::Icon, label: &'static str, keys: &'static str| {
        let mut e = row()
            .key(key)
            .role("button")
            .label(label)
            .help(format!("{label} ({keys})"))
            .h(if phone { 44.0 } else { BUTTON_HEIGHT })
            .gap(6.0)
            .px(10.0)
            .items_center()
            .radius(8.0)
            .hover(c.foreground.alpha(crate::overlay::menu::MENU_HIGHLIGHT))
            .press(c.foreground.alpha(crate::base::button::GHOST_PRESS))
            .focusable(true)
            .child(rune::icon(glyph, 14.0).color(c.muted_foreground).a11y_hidden())
            .child(text(label).font(font).color(c.popover_foreground).single_line());
        if !phone {
            e = e.child(
                text(keys)
                    .font(TEXT_XS_MEDIUM)
                    .color(c.muted_foreground)
                    .px(4.0)
                    .radius(4.0)
                    .border(1.0, c.border)
                    .a11y_hidden(),
            );
        }
        e
    };
    let hover = std::rc::Rc::new(hover);
    let hover_add = hover.clone();
    let add = chip("chat-selection-add", &i::BLOCK_QUOTE, "Add to context", shortcut)
        .on_hover_change(move |s: &mut S, on: bool, _tx: &mut rune::Tx| hover_add(s, on))
        .on_press(move |s: &mut S, tx: &mut rune::Tx| on_add(s, tx));
    let mut save = chip("chat-selection-save-note", &i::NOTE, "Save to Notes", save_shortcut)
        .on_hover_change(move |s: &mut S, on: bool, _tx: &mut rune::Tx| hover(s, on))
        .on_press(move |s: &mut S, tx: &mut rune::Tx| on_notes(s, tx));
    // A text selection cannot be dragged in Rune, so the bar's Save to Notes carries it: drag
    // it onto the Notes panel to drop the excerpt where it lands (`startExcerptDrag`).
    if let Some(drag) = on_note_drag {
        save = save.on_drag(move |s: &mut S, d: &mut rune::Drag, tx: &mut rune::Tx| drag(s, d, tx));
    }
    // Only a chat that keeps notes offers Save to Notes (`onSaveNote &&`).
    let notes_chip = notes.then_some(save);
    let bar = row()
        .key("chat-selection-actions")
        // A press on the bar leaves the text selection as it is (a web page's `preventDefault`
        // on `mousedown`). Without it the press cleared the selection, and the live runtime's
        // hover leave that follows the press dropped it before the release reached a chip.
        .keeps_text_selection()
        .gap(2.0)
        // 12 outside, 4 padding, the chips' 8 inside (concentric).
        .padding(4.0)
        .radius(12.0)
        .border(1.0, c.border)
        .float_fill(t, c.popover)
        .child(add)
        .children(notes_chip);
    let bar = crate::paint::shadows(bar, &t.shadows.shadow_control);
    row().pin(Some(x - EDGE_INSET), Some(y), None, None).w(EDGE_INSET * 2.0).justify_center().child(bar)
}

/// How far the Save to Notes chip moves before it drags rather than presses.
pub const NOTE_DRAG_SLOP: f32 = 4.0;

/// `NotesPanel`'s `indexAt`: where a dropped excerpt goes among the cards (`[x, y, w, h]`,
/// in order), one past every card whose middle is above the pointer. None when the pointer
/// is outside the list.
#[must_use]
pub fn drop_index(point: [f32; 2], list: [f32; 4], cards: &[[f32; 4]]) -> Option<usize> {
    let [lx, ly, lw, lh] = list;
    let [x, y] = point;
    if x < lx || x > lx + lw || y < ly || y > ly + lh {
        return None;
    }
    Some(cards.iter().filter(|c| y > c[1] + c[3] / 2.0).count())
}

/// `MessageSelectHint` (Paper "10.3"): the line under a message in select-text mode. React
/// says "Press and drag to select."; Rune has no touch range selection at its pin, so the
/// mode selects the whole message and says so. Done
/// (44 px) leaves the mode; when the chat keeps notes, Save to Notes (enabled once text in the
/// message is selected) saves the selection and leaves it.
pub fn select_hint<S: 'static>(
    t: &'static Tokens,
    message_id: &str,
    save: Option<(bool, impl Fn(&mut S, &mut rune::Tx) + 'static)>,
    done: impl Fn(&mut S) + 'static,
) -> El {
    let c = &t.colors;
    let action = |key: String, label: &'static str, enabled: bool| {
        let e = row()
            .key(key)
            .role("button")
            .label(label)
            .h(44.0)
            .px(12.0)
            .items_center()
            .radius(8.0)
            .focusable(enabled)
            .child(text(label).font(TEXT_TOUCH_MEDIUM).color(if enabled { c.primary } else { c.disabled_foreground }).single_line());
        if enabled { e.press(c.primary.alpha(0.10)) } else { e.disabled(true) }
    };
    let mut buttons = row().mr(-12.0).items_center();
    if let Some((enabled, on_save)) = save {
        let mut b = action(format!("message-select-save-{message_id}"), "Save to Notes", enabled);
        if enabled {
            b = b.on_press(move |s: &mut S, tx: &mut rune::Tx| on_save(s, tx));
        }
        buttons = buttons.child(b);
    }
    buttons = buttons.child(action(format!("message-select-done-{message_id}"), "Done", true).on_press(move |s: &mut S| done(s)));
    row()
        .key(format!("message-select-hint-{message_id}"))
        .w_full()
        .pt(4.0)
        .gap(12.0)
        .items_center()
        .justify_between()
        .child(text("The whole message is selected. Tap Done to go back.").font(TEXT_TOUCH).color(c.muted_foreground).wrap().min_w(0.0).grow(1.0))
        .child(buttons)
}

#[cfg(test)]
#[path = "selection_tests.rs"]
mod drop_tests;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_button_floats_over_the_selection_and_stays_inside_the_list() {
        let list = [100.0, 50.0, 600.0, 400.0];
        // Two lines in the middle: centred over them, above the first.
        let at = anchor(&[[300.0, 200.0, 100.0, 16.0], [200.0, 216.0, 60.0, 16.0]], list, BUTTON_HEIGHT).unwrap();
        assert_eq!(at, (300.0, 200.0 - BUTTON_HEIGHT - 6.0));
        // Near the top: under the selection instead.
        assert_eq!(anchor(&[[300.0, 60.0, 20.0, 16.0]], list, BUTTON_HEIGHT), Some((310.0, 82.0)));
        // At the left edge: pulled in by the inset.
        assert_eq!(anchor(&[[100.0, 300.0, 10.0, 16.0]], list, BUTTON_HEIGHT).unwrap().0, 100.0 + EDGE_INSET);
        // A list narrower than the bar: centred in it.
        assert_eq!(anchor(&[[120.0, 300.0, 10.0, 16.0]], [100.0, 50.0, 300.0, 400.0], BUTTON_HEIGHT).unwrap().0, 250.0);
        // Scrolled away, or nothing selected.
        assert_eq!(anchor(&[[300.0, 500.0, 10.0, 16.0]], list, BUTTON_HEIGHT), None);
        assert_eq!(anchor(&[], list, BUTTON_HEIGHT), None);
    }

    #[test]
    fn the_shortcut_is_cmd_l_on_the_mac_and_ctrl_l_elsewhere() {
        let key = |ctrl: bool, cmd: bool, shift: bool| KeyEvent {
            key: rune::Key::Command('l'),
            mods: rune::Mods { ctrl, cmd, shift, ..rune::Mods::default() },
        };
        // macOS: Cmd+L, not Ctrl+L.
        assert!(is_add_shortcut(&key(false, true, false), true));
        assert!(!is_add_shortcut(&key(true, false, false), true));
        // Elsewhere Ctrl reports `cmd` with it.
        assert!(is_add_shortcut(&key(true, true, false), false));
        assert!(!is_add_shortcut(&key(true, true, true), false), "Shift+Ctrl+L is not it");
        assert!(!is_add_shortcut(&key(false, false, false), false));
        assert_eq!(shortcut_label(false), "Ctrl+L");
    }
}
