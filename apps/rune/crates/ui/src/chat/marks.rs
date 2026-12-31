//! The marks on the transcript's left edge: one short line per message the user sent, top to
//! bottom, evenly spaced and centred down the chat. Under the pointer the nearest mark grows and
//! its neighbours with it, a pill beside it names the message, and both follow the pointer as it
//! slides along; a press (or Enter) scrolls the chat to that message. The marks of the turns on
//! screen are brighter. After T3 Code's `TimelineMinimap`.
//!
//! The scroll bar at the other edge stays: it moves through the pixels, these through the turns.

use std::collections::BTreeMap;
use std::ops::Range;

use rune::{Anim, El, Key, KeyEvent, PointerEvent, Transition, Tx, Vec2, el, row, text};
use theme::Tokens;

use super::timeline::{Row, RowKind, message_text};
use super::{Lenses, scroll_key};
use crate::type_::TEXT_XS;

/// Fewer marks than this show nothing: with one message there is nowhere to jump.
const MIN_MARKS: usize = 2;
/// Between two marks, while they all fit.
const SPACING: f32 = 10.0;
/// Between two marks at the tightest; past that, neighbouring messages share one.
const MIN_SPACING: f32 = 5.0;
/// The most of the chat's height the marks take.
const MAX_HEIGHT_FRAC: f32 = 0.6;
const THICKNESS: f32 = 2.0;
/// How far past the first and last mark the pointer still counts.
const REACH: f32 = 8.0;
/// The width the notes rail takes on the same edge (`NoteMinimapRail`, `w-6`).
const NOTES_RAIL: f32 = 24.0;
const PILL_HEIGHT: f32 = 28.0;
const PILL_MAX_W: f32 = 320.0;
/// The most characters of a message the pill and the accessible name take.
const LABEL_CHARS: usize = 120;

/// What the marks remember between frames.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Marks {
    /// Per session, the transcript's laid-out size.
    size: BTreeMap<String, [f32; 2]>,
    /// Per session, the messages (by place among the user's) whose turns are on screen.
    lit: BTreeMap<String, Range<usize>>,
    /// The session and the row key of the message under the pointer or the keyboard. The key, not
    /// the place: older messages paged in above move every place.
    active: Option<(String, String)>,
}

impl Marks {
    /// The place among `keys` of the message under the pointer or the keyboard in `session`; none
    /// once that message is gone.
    fn active(&self, session: &str, keys: &[String]) -> Option<usize> {
        let (_, key) = self.active.as_ref().filter(|(s, _)| s == session)?;
        keys.iter().position(|k| k == key)
    }

    /// Points at the message whose row is keyed `to`, or at none; true when that is a change.
    fn point(&mut self, session: &str, to: Option<&String>) -> bool {
        let next = to.map(|key| (session.to_owned(), key.clone()));
        if to.is_none() && self.active.as_ref().is_some_and(|(s, _)| s != session) {
            return false;
        }
        std::mem::replace(&mut self.active, next.clone()) != next
    }

    /// The transcript laid out at `size`; true when that is a change.
    pub(super) fn set_size(&mut self, session: &str, size: [f32; 2]) -> bool {
        self.size.insert(session.to_owned(), size) != Some(size)
    }

    /// The rows `visible` are on screen; true when that lights other marks.
    pub(super) fn set_visible(&mut self, session: &str, rows: &[Row], sent: &[usize], visible: &Range<usize>) -> bool {
        let next = lit(sent, visible, rows.len());
        self.lit.insert(session.to_owned(), next.clone()).unwrap_or(0..0) != next
    }
}

/// The rows of `rows` that hold a message the user sent. A subagent's wake is an event row, not
/// the user's (`subagent_update`).
pub(super) fn sent(rows: &[Row], messages: &[model::acp::types::ChatMessage]) -> Vec<usize> {
    let typed = |i: usize| messages.get(i).is_some_and(|m| model::acp::subagent_update::parse(&m.blocks).is_none());
    rows.iter().enumerate().filter(|(_, r)| matches!(r.kind, RowKind::User(i) if typed(i))).map(|(n, _)| n).collect()
}

/// The messages whose turns overlap the rows `visible`: a turn runs from its message to the row
/// before the next, so a long reply keeps its mark lit.
fn lit(sent: &[usize], visible: &Range<usize>, rows: usize) -> Range<usize> {
    let end = visible.end.min(rows);
    if visible.start >= end {
        return 0..0;
    }
    let first = sent.partition_point(|&n| n <= visible.start).saturating_sub(1);
    first..sent.partition_point(|&n| n < end).max(first)
}

/// Where the marks sit in a transcript of a given size, in points.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Place {
    left: f32,
    top: f32,
    /// From the first mark to the last.
    height: f32,
    /// How many marks are drawn for the messages.
    marks: usize,
    /// How wide the strip that takes the pointer is.
    strip: f32,
    /// Mark widths by distance from the active one; the last is every other mark's.
    widths: [f32; 4],
}

impl Place {
    /// None when the chat is too short for marks, or its gutter too narrow to hold them beside
    /// the notes rail.
    fn of(size: [f32; 2], messages: usize, notes: bool) -> Option<Place> {
        let [w, h] = size;
        if messages < MIN_MARKS {
            return None;
        }
        let gutter = (w - super::COLUMN_MAX_W) / 2.0;
        let start = if notes { NOTES_RAIL } else { 0.0 };
        let (left, strip, widths) = if gutter >= start + 64.0 {
            (start + 14.0, 48.0, [32.0, 20.0, 14.0, 12.0])
        } else if notes {
            return None;
        } else {
            // Only the viewport's own 20 px of padding is clear of the messages.
            (3.0, 18.0, [15.0, 11.0, 8.0, 6.0])
        };
        let most = h * MAX_HEIGHT_FRAC;
        if most < MIN_SPACING * 4.0 {
            return None;
        }
        let height = ((messages - 1) as f32 * SPACING).min(most).floor();
        let marks = messages.min((height / MIN_SPACING) as usize + 1);
        Some(Place { left, top: ((h - height) / 2.0).round(), height, marks, strip, widths })
    }

    /// The mark message `n` of `messages` shares.
    fn mark_of(&self, n: usize, messages: usize) -> usize {
        if self.marks >= messages { n } else { (n as f32 / (messages - 1) as f32 * (self.marks - 1) as f32).round() as usize }
    }

    /// Mark `n`'s middle, from the first mark's.
    fn y(&self, n: usize) -> f32 {
        (n as f32 / (self.marks - 1) as f32 * self.height).round()
    }
}

/// The message at `y` down a strip `h` high that reaches [`REACH`] past both ends.
fn message_at(y: f32, h: f32, messages: usize) -> usize {
    let span = (h - 2.0 * REACH).max(1.0);
    (((y - REACH) / span).clamp(0.0, 1.0) * (messages - 1) as f32).round() as usize
}

/// One line that names a message: its words as the bubble shows them, or that it has none.
fn label(message: &model::acp::types::ChatMessage) -> String {
    let words = crate::composer::wire::copy_text(&message_text(message));
    let mut line = String::new();
    for word in words.split_whitespace() {
        if !line.is_empty() {
            line.push(' ');
        }
        line.push_str(word);
        if line.chars().count() > LABEL_CHARS {
            line = line.chars().take(LABEL_CHARS).collect::<String>() + "…";
            break;
        }
    }
    if line.is_empty() { "Attachment".to_owned() } else { line }
}

/// The message an arrow, Home or End moves to from `at`.
fn key_target(key: &Key, at: usize, messages: usize) -> Option<usize> {
    match key {
        Key::Up => Some(at.saturating_sub(1)),
        Key::Down => Some((at + 1).min(messages - 1)),
        Key::Home => Some(0),
        Key::End => Some(messages - 1),
        _ => None,
    }
}

/// The marks of `session` over its transcript, whose user messages are the rows `sent` of
/// `rows`; `notes` when the notes rail shows on the same edge.
pub(super) fn marks<S: 'static>(t: &'static Tokens, state: &S, session: &str, lenses: Lenses<S>, rows: &[Row], sent: &[usize], notes: bool) -> Option<El> {
    let count = sent.len();
    let store = &(lenses.reader)(state).marks;
    let place = Place::of(*store.size.get(session)?, count, notes)?;
    let c = &t.colors;
    // Only the row keys a press or a move needs, so the handlers hold no message text.
    let keys: std::rc::Rc<[String]> = sent.iter().filter_map(|&r| rows.get(r)).map(|r| r.key.clone()).collect();
    let active = store.active(session, &keys);
    let lit = store.lit.get(session).cloned().unwrap_or(0..0);
    let lit_marks = if lit.is_empty() { 0..0 } else { place.mark_of(lit.start, count)..place.mark_of(lit.end - 1, count) + 1 };
    let active_mark = active.map(|n| place.mark_of(n, count));
    let still = crate::motion::reduced_motion();
    let glide = if still { Anim::INSTANT } else { crate::motion::quick(t).into() };

    let widest = place.widths[0];
    let lines = (0..place.marks).map(|n| {
        let away = active_mark.map_or(usize::MAX, |at| at.abs_diff(n));
        let width = place.widths[away.min(3)];
        let ink = match (away == 0, lit_marks.contains(&n)) {
            (true, _) => c.foreground,
            (_, true) => c.foreground.alpha(0.7),
            _ => c.muted_foreground.alpha(0.35),
        };
        // The line is always at its widest and slides out from behind the clip: a change of
        // width is a paint-only move that picks up from where it is, never a layout.
        let line = el()
            .key("line")
            .size(widest, THICKNESS)
            .radius(THICKNESS / 2.0)
            .fill(ink)
            .offset(width - widest, 0.0)
            .offset_motion(glide);
        el()
            .key(format!("chat-mark-{session}-{n}"))
            .size(widest, THICKNESS)
            .clip_rounded(THICKNESS / 2.0)
            .pin(Some(0.0), Some(REACH + place.y(n) - THICKNESS / 2.0), None, None)
            .child(line)
            .a11y_hidden()
    });

    let messages = (lenses.acp)(state).messages.get(session).map_or(&[][..], Vec::as_slice);
    let named = |n: usize| match sent.get(n).and_then(|&r| rows.get(r)).map(|r| &r.kind) {
        Some(RowKind::User(i)) => messages.get(*i).map(label),
        _ => None,
    };
    let current = if lit.is_empty() { count - 1 } else { lit.start };
    let name = named(active.unwrap_or(current)).unwrap_or_default();

    let point = {
        let (session, keys) = (session.to_owned(), keys.clone());
        move |s: &mut S, to: Option<usize>, tx: &mut Tx| {
            if (lenses.reader_mut)(s).marks.point(&session, to.and_then(|n| keys.get(n))) {
                tx.animated();
            } else {
                tx.live_only();
            }
        }
    };
    let (moved, left, focused, keyed) = (point.clone(), point.clone(), point.clone(), point);
    let (hovering, pressed, on_key) = (session.to_owned(), session.to_owned(), session.to_owned());
    let (move_keys, key_keys) = (keys.clone(), keys.clone());
    let strip = el()
        .key(format!("chat-marks-{session}"))
        .role("button")
        .label(format!("Jump to message: {name}"))
        .size(place.strip, place.height + 2.0 * REACH)
        .pin(Some(place.left), Some(place.top - REACH), None, None)
        .focusable(true)
        .press_on_return()
        .preserve_focus_on_press(true)
        .focus_ring(2.0, 0.0, c.focus_ring)
        .radius(4.0)
        .wheel_passes_below()
        .children(lines)
        .on_pointer_move_local(move |s: &mut S, p: PointerEvent, tx: &mut Tx| {
            // A press that began elsewhere (a text selection) passes over the marks.
            if p.pressing && (lenses.reader)(s).marks.active(&hovering, &move_keys).is_none() {
                return tx.live_only();
            }
            moved(s, Some(message_at(p.y, p.h, count)), tx);
        })
        .on_hover_change(move |s: &mut S, inside, tx: &mut Tx| {
            if inside { tx.live_only() } else { left(s, None, tx) }
        })
        .on_focus_change(move |s: &mut S, on, tx: &mut Tx| {
            let to = (on && tx.focus_visible()).then_some(current);
            focused(s, to, tx);
        })
        .on_key(move |s: &mut S, ev: &KeyEvent, tx: &mut Tx| {
            let at = (lenses.reader)(s).marks.active(&on_key, &key_keys);
            if ev.key == Key::Escape && at.is_some() {
                keyed(s, None, tx);
                return true;
            }
            let Some(to) = key_target(&ev.key, at.unwrap_or(current), count) else { return false };
            keyed(s, Some(to), tx);
            true
        })
        .on_press(move |s: &mut S, tx: &mut Tx| {
            // A tap brings no hover first: it says where it landed.
            let tapped = tx.press_point().filter(|_| tx.touch_tap()).map(|p| message_at(p.y, p.h, count));
            let to = tapped.or_else(|| (lenses.reader)(s).marks.active(&pressed, &keys)).unwrap_or(current);
            let Some(key) = keys.get(to) else { return };
            log::info!("[chat] jump to user message {} of {count}", to + 1);
            tx.scroll_center_in(scroll_key(&pressed), key.clone());
        });

    let mut out = el().key(format!("chat-marks-layer-{session}")).pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0)).child(strip);
    if let Some(n) = active_mark {
        out = out.child(pill(t, session, name, place.left + widest + 8.0, place.top + place.y(n), glide));
    }
    Some(out)
}

/// The pill beside the active mark, its middle at `y`. It stays mounted while the pointer slides,
/// so it glides from mark to mark, and fades only as the pointer comes and goes.
fn pill(t: &'static Tokens, session: &str, name: String, x: f32, y: f32, glide: Anim) -> El {
    let c = &t.colors;
    let body = row()
        .h(PILL_HEIGHT)
        .max_w(PILL_MAX_W)
        .items_center()
        .px(8.0)
        .child(text(name).font(TEXT_XS).color(c.popover_foreground).single_line().truncate().min_w(0.0));
    let n = &t.numbers;
    let grow = if crate::motion::reduced_motion() { Transition::opacity() } else { Transition::scale_anchor(n.tt_scale, Vec2::new(0.0, 0.5)) };
    let tween = |ms| crate::motion::tween(ms, t.easings.ease_out);
    crate::overlay::popover_surface(t, body, 8.0)
        .key(format!("chat-marks-pill-{session}"))
        .role("tooltip")
        .pin(Some(x), Some(-PILL_HEIGHT / 2.0), None, None)
        .offset(0.0, y)
        .offset_motion(glide)
        .transition(grow)
        .transition_motion(tween(n.tt_in_dur), tween(n.tt_out_dur))
        .a11y_hidden()
}

#[cfg(test)]
#[path = "marks_tests.rs"]
mod tests;
