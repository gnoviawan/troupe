//! `PromptQueuePanel`: the chat's queued prompts, docked at the top of the composer card. A
//! header with the count (it folds the list) and Clear, then a row per prompt with its drag
//! handle (drag, or ArrowUp and ArrowDown), Steer, Edit and Remove. The queue sends top to
//! bottom.

use std::rc::Rc;

use rune::{Drag, El, Key, KeyEvent, Phase, Tx, col, el, icon, row, text};
use theme::Tokens;
use theme::icons as i;

use crate::base::{IconActionButton, IconActionSize};
use crate::base::diff_stat_counts::tabular;
use crate::pointer;
use crate::type_::{TEXT_SM, TEXT_TOUCH, TEXT_XS};
use crate::{Button, ButtonSize, ButtonVariant};

pub type OnQueue<S> = Rc<dyn Fn(&mut S, QueueAct, &mut Tx)>;

/// A press in the queued-prompts panel, by queue id.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum QueueAct {
    /// Collapse or expand the list.
    Toggle,
    Clear,
    /// Send this one now: into the running turn, or stop it first.
    Steer(String),
    /// Take a text-only prompt back into the draft.
    Edit(String),
    Remove(String),
    /// Move a prompt to this place, from its drag handle (`onMove`).
    Move(String, usize),
}

/// One queued prompt's row.
pub struct QueueRow {
    pub id: String,
    pub summary: String,
    pub editable: bool,
    /// It was meant for the topic before, so it goes out only when the person sends it.
    pub left: bool,
}

/// What the panel draws: the composer's key, the rows, whether the list is open, and whether
/// it sits on the phone (taller rows, actions always shown and named after their row).
pub struct QueueSpec<'a> {
    pub key: &'a str,
    pub rows: &'a [QueueRow],
    pub open: bool,
    pub phone: bool,
    /// The last reorder's words for the panel's live region (`aria-live="polite"`).
    pub announcement: &'a str,
    /// Steer's offer, none while the chat reopens (nothing can be sent yet): whether the agent
    /// takes input into its running turn, so Steer does not stop it.
    pub steer_joins_turn: Option<bool>,
    /// The teammate the prompts go to, in Crew: the panel says it in plain words.
    pub teammate: Option<&'a str>,
}

/// The Steer button's tooltip (`PromptQueuePanel`'s `hint`).
pub fn steer_hint(steer_joins_turn: bool) -> &'static str {
    if steer_joins_turn { "Send this into the running turn" } else { "Stop the turn and send this now" }
}

/// A row's height, which a drag steps by.
pub fn row_height(phone: bool) -> f32 {
    if phone { 44.0 } else { 36.0 }
}

/// The place a handle drag lands on: the place it started from, moved by whole rows of pointer
/// travel, inside the list.
pub fn drag_target(from: usize, dy: f32, count: usize, phone: bool) -> usize {
    let moved = (from as f32 + (dy / row_height(phone)).round()).max(0.0);
    (moved as usize).min(count.saturating_sub(1))
}

/// ArrowUp and ArrowDown on a focused handle: the place above or below, none past the ends.
pub fn key_target(key: &KeyEvent, at: usize, count: usize) -> Option<usize> {
    let plain = !key.mods.shift && !key.mods.cmd && !key.mods.ctrl && !key.mods.alt;
    match key.key {
        Key::Up if plain => at.checked_sub(1),
        Key::Down if plain => Some(at + 1).filter(|&to| to < count),
        _ => None,
    }
}

/// Between a row's actions with a mouse.
const ACTION_GAP: f32 = 2.0;

/// How far an action's hit box reaches past its 24-point slot. Actions stand that much further
/// apart, as in `icon_action_group`, so that no box covers another.
fn finger_reach() -> f32 {
    if pointer::coarse() { (pointer::TOUCH_TARGET - 24.0) / 2.0 } else { 0.0 }
}

/// An icon action of a queue row: `IconActionButton` at its 24 px `sm` slot.
fn queue_icon<S: 'static>(t: &Tokens, key: String, glyph: &'static rune::Icon, label: String, hint: &str, act: QueueAct, on: &OnQueue<S>) -> El {
    let on = on.clone();
    IconActionButton::new(glyph, label)
        .size(IconActionSize::Sm)
        .build(t)
        .key(key)
        .help(hint.to_owned())
        .on_press(move |s: &mut S, tx: &mut rune::Tx| on(s, act.clone(), tx))
}

/// The row's drag handle (`GripVertical`), shown with two or more prompts.
fn grip<S: 'static>(t: &Tokens, spec: &QueueSpec, n: usize, item: &QueueRow, on: &OnQueue<S>) -> El {
    let c = &t.colors;
    let count = spec.rows.len();
    let phone = spec.phone;
    let (keyed, dragged) = (on.clone(), on.clone());
    let (key_id, drag_id) = (item.id.clone(), item.id.clone());
    // A 44-point target on the phone (DESIGN.md).
    let (w, h) = if phone { (44.0, 44.0) } else { (16.0, 16.0) };
    row()
        .key(format!("{}-queue-grip-{}", spec.key, item.id))
        .w(w)
        .h(h)
        .center()
        .radius(4.0)
        .role("button")
        .label(format!("Reorder: {}", item.summary))
        .description("Drag, or press the up and down arrow keys")
        .focusable(true)
        .child(icon(&i::GRIP_VERTICAL, 14.0).color(c.muted_foreground))
        .on_key(move |s: &mut S, key: &KeyEvent, tx: &mut Tx| match key_target(key, n, count) {
            Some(to) => {
                keyed(s, QueueAct::Move(key_id.clone(), to), tx);
                true
            }
            None => matches!(key.key, Key::Up | Key::Down),
        })
        .on_drag(move |s: &mut S, d: &mut Drag, tx: &mut Tx| match d.phase {
            // The place it started from, kept across the gesture: the row moves under it.
            Phase::Down => d.data = n as f32,
            Phase::Move => dragged(s, QueueAct::Move(drag_id.clone(), drag_target(d.data as usize, d.dy, count, phone)), tx),
            Phase::Up => {}
        })
}

fn queue_row<S: 'static>(t: &Tokens, spec: &QueueSpec, n: usize, item: &QueueRow, on: &OnQueue<S>) -> El {
    let c = &t.colors;
    let key = spec.key;
    // On the phone the actions always show, so each names its row.
    let named = |verb: &str| if spec.phone { format!("{verb}: {}", item.summary) } else { verb.to_owned() };
    // Hidden until the row's hover or keyboard focus; always shown on the phone.
    let on_hover = |action: El| if spec.phone { action } else { action.group_opacity(0.0, 1.0) };
    let steer = spec.steer_joins_turn.map(|joins| {
        let (steer, id) = (on.clone(), item.id.clone());
        let (words, hint) = match spec.teammate {
            Some(name) if joins => ("Send now", format!("{name} reads it while working")),
            Some(name) => ("Send now", format!("{name} stops and reads this first")),
            None => ("Steer", steer_hint(joins).to_owned()),
        };
        let glyph = &super::glyphs::CORNER_DOWN_RIGHT;
        // On a phone "Send now" would leave the message itself about 100 points.
        let button = if spec.phone && spec.teammate.is_some() {
            Button::icon_only(glyph, words, ButtonSize::Touch).glyph(14.0)
        } else {
            Button::new(words).icon(glyph).glyph(12.0)
        };
        let button = button.variant(ButtonVariant::Ghost);
        let button = if spec.phone { button.size(ButtonSize::Touch) } else { button.size(ButtonSize::Xs).fill(c.foreground.alpha(0.1)) };
        let button = button
            .build(t)
            .key(format!("{key}-queue-steer-{n}"))
            .label(named(words))
            .help(hint)
            .help_side(rune::Side::Top)
            .on_press(move |s: &mut S, tx: &mut rune::Tx| steer(s, QueueAct::Steer(id.clone()), tx));
        // An agent that takes input mid-turn shows Steer at rest: nothing else says it can.
        if joins { button } else { on_hover(button) }
    });
    let mut actions = row().gap(ACTION_GAP + 2.0 * finger_reach()).items_center().children(steer);
    if item.editable {
        actions = actions.child(on_hover(queue_icon(t, format!("{key}-queue-edit-{n}"), &i::EDIT, named("Edit"), "Edit", QueueAct::Edit(item.id.clone()), on)));
    }
    actions = actions.child(on_hover(queue_icon(
        t,
        format!("{key}-queue-remove-{n}"),
        &i::TRASH2,
        named(if spec.teammate.is_some() { "Take back" } else { "Remove from queue" }),
        if spec.teammate.is_some() { "Take back" } else { "Remove" },
        QueueAct::Remove(item.id.clone()),
        on,
    )));
    let lead = if spec.rows.len() > 1 {
        on_hover(grip(t, spec, n, item, on))
    } else {
        el().w(16.0).h(16.0)
    };
    // Keyed by queue id, so a row being dragged keeps its handle as it changes place.
    row()
        .key(format!("{key}-queue-row-{}", item.id))
        .w_full()
        .min_h(row_height(spec.phone))
        .pl(6.0)
        .pr(4.0)
        .gap(6.0)
        .items_center()
        .radius(8.0)
        .hover(c.foreground.alpha(0.06))
        .hover_group()
        .child(lead)
        .child(
            text(item.summary.clone())
                .font(if spec.phone { TEXT_TOUCH } else { TEXT_SM })
                .color(c.foreground)
                .truncate()
                .shrink()
                .grow(1.0),
        )
        .child(actions)
}

/// How many `wait`. Those that were left behind would seem to go out by themselves.
fn head_words(rows: &[QueueRow], wait: &str) -> String {
    let (count, left) = (rows.len(), rows.iter().filter(|row| row.left).count());
    match left {
        0 => format!("{count} {wait}"),
        left if left == count => format!("{count} from the topic before"),
        left => format!("{count} {wait}, {left} from before"),
    }
}

/// The panel, or nothing with an empty queue. A hairline closes it off from the field.
pub fn queue_panel<S: 'static>(t: &'static Tokens, spec: &QueueSpec, on: &OnQueue<S>) -> Option<El> {
    if spec.rows.is_empty() {
        return None;
    }
    let c = &t.colors;
    let key = spec.key;
    let toggle = on.clone();
    let (count_words, clear_words) = match spec.teammate {
        Some(_) => (head_words(spec.rows, "waiting"), "Take all back"),
        None => (head_words(spec.rows, "queued"), "Clear queue"),
    };
    let clear = queue_icon(t, format!("{key}-queue-clear"), &i::X, clear_words.to_owned(), clear_words, QueueAct::Clear, on);
    let head = if spec.phone { row_height(true) } else { 32.0 };
    let header = row()
        .key(format!("{key}-queue-head"))
        .w_full()
        .h(head)
        .pr(4.0)
        .gap(finger_reach())
        .items_center()
        .child(
            row()
                .key(format!("{key}-queue-toggle"))
                .grow(1.0)
                .min_w(0.0)
                .h_full()
                .pl(6.0)
                .gap(6.0)
                .items_center()
                .role("button")
                .label(count_words.clone())
                .child(
                    row().w(16.0).h(16.0).center().child(
                        icon(if spec.open { &i::CHEVRON_DOWN } else { &i::CHEVRON_RIGHT }, 14.0).color(c.muted_foreground),
                    ),
                )
                .child(text(count_words).font(tabular(if spec.phone { TEXT_TOUCH } else { TEXT_XS })).color(c.muted_foreground))
                .on_press(move |s: &mut S, tx: &mut rune::Tx| toggle(s, QueueAct::Toggle, tx)),
        )
        .child(clear);
    // `PromptQueuePanel`'s polite live region: no paint, only the words a reorder says.
    let live = el()
        .key(format!("{key}-queue-live"))
        .role("status")
        .label(spec.announcement.to_owned())
        .live_region(rune::LiveRegion::Polite)
        .size(0.0, 0.0);
    let mut panel =
        crate::paint::pad(col().key(format!("{key}-queue")).w_full(), [8.0, 8.0, 6.0, 8.0]).child(header).child(live);
    if spec.open {
        for (n, item) in spec.rows.iter().enumerate() {
            panel = panel.child(queue_row(t, spec, n, item, on));
        }
    }
    Some(col().w_full().child(panel).child(row().w_full().px(8.0).child(el().w_full().h(0.5).fill(c.border))))
}
