//! The model chip that opens the panel, the panel's search field, and the line that says who
//! gets the next message after a switch.

use std::cell::Cell;
use std::rc::Rc;

use crate::overlay::FieldMenu as _;
use rune::{El, KeyEvent, Span, Tx, col, icon, row, text, text_input};
use theme::Tokens;
use theme::icons as i;

use super::account::chip_dot;
use super::panel::{PANEL_HEIGHT, PANEL_WIDTH, selector_panel};
use super::rows::{Scale, agent_glyph_or_bot};
use crate::composer::account_chip::ChipDot;
use crate::composer::controls::{chevron, chip};
use crate::composer::foot_fit::{Name, text_width};
use super::{NavKey, SelectorAct, SelectorHooks, SelectorSpec};
use crate::base::{IconActionButton, IconActionSize};
use crate::overlay::{PANELS, Placement, Popover};
use crate::type_::{TEXT_BASE, TEXT_TOUCH, TEXT_XS};

/// How wide the desktop chip grows before the model's name is cut.
const CHIP_MAX_W: f32 = 240.0;

/// What of the chip's words shows: the model's name, and the effort after it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ChipRoom {
    pub name: bool,
    pub effort: bool,
}

impl ChipRoom {
    pub const ALL: ChipRoom = ChipRoom { name: true, effort: true };
}

/// The chip's name for the row it sits in, and the effort's width.
pub(in crate::composer) fn chip_size(spec: &SelectorSpec<'_>) -> (Name, f32) {
    let font = if spec.phone_sheet { TEXT_TOUCH } else { TEXT_XS };
    let effort = spec.effort_name.as_ref().filter(|_| !spec.armed).map_or(0.0, |e| text_width(e, font) + 6.0);
    let dot = if spec.account.as_ref().is_some_and(|a| a.dot != ChipDot::Ok) { 14.0 } else { 0.0 };
    // An armed switch has a cancel button beside it in the chevron's place.
    let armed = if spec.armed { 6.0 } else { 0.0 };
    let most = if spec.phone_sheet { f32::INFINITY } else { CHIP_MAX_W - 52.0 - effort - dot };
    (Name::chip(&spec.pill_label, font, most, dot + armed), effort)
}

/// Tells `keep` where the panel of the chip keyed `key` opens ([`SelectorSpec::pinned`]).
pub fn pin_panel<S: 'static>(key: &str, tx: &mut Tx, keep: impl FnOnce(&mut S, [i32; 2]) + 'static) {
    let right = Rc::new(Cell::new(None));
    let seen = right.clone();
    tx.read_layout(format!("{key}-agent-menu-trigger"), move |_: &mut S, chip, _| seen.set(chip.map(|[x, _, w, _]| x + w)));
    tx.read_layout("overlay-root", move |s: &mut S, window, _| {
        if let (Some(right), Some([_, _, width, _])) = (right.get(), window) {
            keep(s, [right.round() as i32, width.round() as i32]);
        }
    });
}

/// Where the open panel's right edge stays; a window of another width lets it follow its chip.
fn pinned_end(spec: &SelectorSpec<'_>) -> Option<f32> {
    let [right, width] = spec.pinned?;
    let [now, _] = rune::memo::layout_size("overlay-root")?;
    (now.round() as i32 == width).then_some(right as f32)
}

/// What the chip says after its glyph: the model, its effort, the account's dot, and the arrow
/// that tells it opens.
pub fn chip_words(t: &Tokens, spec: &SelectorSpec<'_>, room: ChipRoom) -> Vec<El> {
    let c = &t.colors;
    // The phone text floor: `text-sm` reads 15/24 on a touch phone.
    let font = if spec.phone_sheet { TEXT_TOUCH } else { TEXT_XS };
    let name = room.name.then(|| text(spec.pill_label.clone()).font(font).color(c.foreground).single_line().truncate().min_w(0.0));
    let effort = spec.effort_name.as_ref().filter(|_| room.effort && !spec.armed);
    let effort = effort.map(|effort| text(effort.clone()).font(font).color(c.muted_foreground).single_line());
    let dot = spec.account.as_ref().and_then(|a| chip_dot(t, a));
    let arrow = (!spec.armed).then(|| chevron(c.muted_foreground));
    [name, effort, dot, arrow].into_iter().flatten().collect()
}

/// The side of its trigger the panel opens on. A page's field can be anywhere in the window, and the
/// panel is as tall as it is: with no room under the field or over it, it opens beside the field.
/// The window's own bar, which can hold the buttons that close it, is no room.
fn placement(spec: &SelectorSpec<'_>) -> Placement {
    const BAR: f32 = 44.0;
    const AWAY: f32 = 4.0 + 8.0;
    if !spec.opens_below {
        return Placement::TopEnd;
    }
    let field = rune::memo::window_layout_with(&format!("{}-agent-menu-trigger", spec.key), |[_, y, _, h]| (y, h));
    let window = rune::memo::layout_size("overlay-root");
    if let (Some((y, h)), Some([_, tall]), true) = (field, window, spec.picks_for.is_some()) {
        let needs = PANEL_HEIGHT + 2.0 + AWAY;
        if tall - (y + h) < needs && y - BAR < needs {
            return Placement::LeftStart;
        }
    }
    Placement::BottomEnd
}

/// `trigger` with the panel it opens, while `spec` says it is open. The panel and the option
/// flyouts mount in the window's own layer: a composer in a split pane is clipped to the pane, and
/// what sits beside it draws later.
pub fn selector_popover<S: 'static>(
    t: &'static Tokens,
    spec: &SelectorSpec<'_>,
    trigger: El,
    hooks: &SelectorHooks<S>,
    on_close: impl Fn(&mut S) + Clone + 'static,
) -> El {
    let mut mounted = Vec::new();
    let mut flyouts = Vec::new();
    let panel = selector_panel(t, spec, hooks, &mut flyouts);
    let placement = placement(spec);
    let trigger = Popover::new(format!("{}-agent-menu", spec.key), trigger)
        .label(if spec.crew_words() { "AI and model" } else { "Agent and model selector" })
        .width(PANEL_WIDTH + 2.0)
        .padding(0.0)
        .placement(placement)
        .open(spec.open)
        .end_at(pinned_end(spec).filter(|_| spec.open && placement != Placement::LeftStart))
        .child(panel)
        .on_close(on_close)
        .build(t, &mut mounted);
    if spec.open {
        mounted.extend(flyouts);
    }
    mounted.into_iter().fold(trigger, |trigger, e| trigger.portal(PANELS, e))
}

/// The composer's agent and model chip with its panel (on the phone it opens the sheet), and the
/// cancel button when a mid-chat switch is armed. `room` says what of its words fits.
pub fn selector_chip<S: 'static>(
    t: &'static Tokens,
    spec: &SelectorSpec<'_>,
    room: ChipRoom,
    hooks: &SelectorHooks<S>,
    on_close: impl Fn(&mut S) + Clone + 'static,
) -> El {
    let c = &t.colors;
    // `AgentGlyph` on the trigger: the shown agent's logo; React's `Bot` with no agent.
    let chip_glyph = |size: f32| match &spec.chip_icon {
        Some(data) => agent_glyph_or_bot(t, spec.agent_icons, data, size, c.muted_foreground),
        None => icon(&i::BOT, size).color(c.muted_foreground).a11y_hidden(),
    };
    // The chip says when the account needs a look; the panel and the sheet hold the rest.
    let label = match &spec.account {
        Some(a) if a.dot != ChipDot::Ok => format!("{}. {}", spec.pill_aria, a.aria),
        _ => spec.pill_aria.clone(),
    };
    let words = match &spec.effort_name {
        Some(effort) if !spec.armed => format!("{} {effort}", spec.pill_label),
        _ => spec.pill_label.clone(),
    };
    let trigger = if spec.phone_sheet {
        let on = hooks.act.clone();
        let pill = row()
            .key(format!("{}-agent", spec.key))
            .role("button")
            .label(label)
            .focusable(!spec.disabled)
            .press_on_return()
            .h(44.0)
            .my(-4.0)
            .pl(4.0)
            .pr(6.0)
            .gap(6.0)
            .items_center()
            .min_w(0.0)
            .shrink()
            .radius(8.0)
            .hover(c.foreground.alpha(0.06)).press(c.foreground.alpha(crate::base::button::GHOST_PRESS))
            .disabled(spec.disabled)
            .child(chip_glyph(14.0))
            .children(chip_words(t, spec, room));
        if spec.disabled {
            pill
        } else {
            pill.on_press(move |s: &mut S, tx: &mut Tx| on(s, SelectorAct::OpenSheet, tx))
        }
    } else {
        let on = hooks.act.clone();
        let next_open = !spec.open;
        let mut pill = chip(t, format!("{}-agent", spec.key), label, spec.open || spec.armed)
            .min_w(0.0)
            .shrink()
            .max_w(CHIP_MAX_W)
            .disabled(spec.disabled)
            .child(chip_glyph(14.0))
            .children(chip_words(t, spec, room));
        if !spec.disabled {
            pill = pill.on_press(move |s: &mut S, tx: &mut Tx| {
                on(s, SelectorAct::Open(next_open), tx);
            });
        }
        selector_popover(t, spec, pill, hooks, on_close)
    };

    let trigger = if room.name { trigger } else { trigger.help(words) };
    if !spec.armed {
        return trigger;
    }
    let on_cancel = hooks.act.clone();
    let cancel = IconActionButton::new(&i::X, "Cancel agent switch")
        .size(IconActionSize::Sm)
        .build(t)
        .key(format!("{}-agent-switch-cancel", spec.key))
        .on_press(move |s: &mut S, tx: &mut Tx| on_cancel(s, SelectorAct::CancelSwitch, tx));
    row().gap(2.0).items_center().min_w(0.0).child(trigger.shrink().min_w(0.0)).child(cancel)
}

/// Above the composer while a switch waits for the next send: which agent gets that message,
/// and that it gets the chat so far. The phone says it in its sheet.
pub fn handoff_line(t: &Tokens, spec: &SelectorSpec<'_>) -> Option<El> {
    const LEAD: &str = "Your next message goes to ";
    let agent = spec.armed_name.as_deref().filter(|_| !spec.phone_sheet)?;
    let c = &t.colors;
    let tail = if spec.empty_chat { "." } else { " with this chat's history." };
    let name = Span::new(LEAD.len(), LEAD.len() + agent.len()).color(c.foreground);
    Some(
        row()
            .key(format!("{}-handoff", spec.key))
            .role("status")
            .w_full()
            .px(16.0)
            .pb(8.0)
            .gap(8.0)
            .child(row().h(16.0).items_center().child(icon(&i::ARROW_RIGHT_LEFT, 14.0).color(c.muted_foreground).a11y_hidden()))
            .child(
                text(format!("{LEAD}{agent}{tail}"))
                    .spans(vec![name])
                    .font(TEXT_XS)
                    .color(c.muted_foreground)
                    .wrap_anywhere()
                    .shrink()
                    .min_w(0.0),
            ),
    )
}

/// The search over every provider's models. It keeps focus while the panel is open, so its keys
/// drive the rest: Up and Down the rows, with Alt the providers, and Left and Right the effort
/// while there is no text to move in.
pub(super) fn search_bar<S: 'static>(t: &'static Tokens, spec: &SelectorSpec<'_>, hooks: &SelectorHooks<S>) -> El {
    let c = &t.colors;
    let scale = Scale::of(spec);
    let edit_access = hooks.search_edit.clone();
    let on_change = hooks.act.clone();
    let on_key = hooks.act.clone();
    let no_text = spec.search_edit.text.is_empty();
    let mut input = text_input(spec.search_edit, if scale.touch { TEXT_BASE } else { TEXT_XS })
        .key(format!("{}-selector-search", spec.key))
        .label(format!("Search all {}", spec.providers()))
        .placeholder(format!("Search all {}…", spec.providers()), c.muted_foreground)
        .color(c.foreground)
        .w_full()
        .on_edit_menu(rune::edit_access(move |s: &mut S| edit_access(s)))
        .on_input_change(move |s: &mut S, tx: &mut Tx| {
            on_change(s, SelectorAct::SearchChanged, tx);
        });
    if !scale.phone {
        input = input.on_input_key(move |s: &mut S, k: &KeyEvent, tx: &mut Tx| {
            let plain = k.mods == rune::Mods::default();
            let nav = match k.key {
                rune::Key::Enter => NavKey::Enter,
                rune::Key::Down if k.mods.alt => NavKey::NextProvider,
                rune::Key::Up if k.mods.alt => NavKey::PreviousProvider,
                rune::Key::Down => NavKey::Down,
                rune::Key::Up => NavKey::Up,
                rune::Key::Left if no_text && plain => NavKey::LessEffort,
                rune::Key::Right if no_text && plain => NavKey::MoreEffort,
                rune::Key::Escape => NavKey::Escape,
                _ => return false,
            };
            on_key(s, SelectorAct::SearchKey(nav), tx);
            true
        });
    }
    let field = row()
        .key(format!("{}-selector-search-band", spec.key))
        .w_full()
        .h(if scale.touch { 44.0 } else { 30.0 })
        .px(10.0)
        .gap(8.0)
        .items_center()
        .radius(8.0)
        .fill(c.card)
        .border(1.0, c.field_border)
        .focus_within_ring(1.0, -1.0, c.focus_ring)
        .child(icon(&i::SEARCH, if scale.touch { 16.0 } else { 14.0 }).color(c.muted_foreground).a11y_hidden())
        .child(col().grow(1.0).min_w(0.0).child(input));
    row().w_full().padding(6.0).child(field)
}
