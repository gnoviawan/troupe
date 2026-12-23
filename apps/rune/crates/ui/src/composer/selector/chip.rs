//! The model chip that opens the panel, the panel's search field and agent tabs, and the line
//! that says who gets the next message after a switch.

use crate::overlay::FieldMenu as _;
use model::selector::PanelView;
use rune::{El, KeyEvent, Span, Tx, col, icon, row, text, text_input};
use theme::Tokens;
use theme::icons as i;

use super::account::chip_dot;
use super::panel::{PANEL_WIDTH, selector_panel};
use super::rows::agent_glyph_or_bot;
use crate::composer::account_chip::ChipDot;
use crate::composer::controls::{chevron, chip};
use crate::composer::foot_fit::{Name, text_width};
use super::{NavKey, SelectorAct, SelectorHooks, SelectorSpec};
use crate::Spinner;
use crate::base::diff_stat_counts::tabular;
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
    let account_dot = spec.account.as_ref().and_then(|a| chip_dot(t, a));
    let words = match &spec.effort_name {
        Some(effort) if !spec.armed => format!("{} {effort}", spec.pill_label),
        _ => spec.pill_label.clone(),
    };
    let trigger = if spec.phone_sheet {
        let on = hooks.act.clone();
        let mut pill = row()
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
            // The phone text floor: `text-sm` reads 15/24 on a touch phone.
            .children(room.name.then(|| text(spec.pill_label.clone()).font(TEXT_TOUCH).color(c.foreground).single_line().truncate().min_w(0.0)));
        if !spec.armed
            && room.effort
            && let Some(effort) = &spec.effort_name
        {
            pill = pill.child(
                text(effort.clone())
                    .font(TEXT_TOUCH)
                    .color(c.muted_foreground)
                    .single_line(),
            );
        }
        pill = pill.children(account_dot);
        if !spec.armed {
            pill = pill.child(chevron(c.muted_foreground));
        }
        if !spec.disabled {
            pill = pill.on_press(move |s: &mut S, tx: &mut Tx| {
                on(s, SelectorAct::OpenSheet, tx);
            });
        }
        pill
    } else {
        let on = hooks.act.clone();
        let next_open = !spec.open;
        let mut pill = chip(t, format!("{}-agent", spec.key), label, spec.open || spec.armed)
            .min_w(0.0)
            .shrink()
            .max_w(CHIP_MAX_W)
            .disabled(spec.disabled)
            .child(chip_glyph(14.0))
            .children(room.name.then(|| text(spec.pill_label.clone()).font(TEXT_XS).color(c.foreground).single_line().truncate().min_w(0.0)));
        if !spec.armed
            && room.effort
            && let Some(effort) = &spec.effort_name
        {
            pill = pill.child(
                text(effort.clone())
                    .font(TEXT_XS)
                    .color(c.muted_foreground)
                    .single_line(),
            );
        }
        pill = pill.children(account_dot);
        if !spec.armed {
            pill = pill.child(chevron(c.muted_foreground));
        }
        if !spec.disabled {
            pill = pill.on_press(move |s: &mut S, tx: &mut Tx| {
                on(s, SelectorAct::Open(next_open), tx);
            });
        }
        // The panel and the option flyouts mount in the window's own layer: a composer in a split
        // pane is clipped to the pane, and what sits beside it draws later.
        let mut mounted = Vec::new();
        let mut flyouts = Vec::new();
        let panel = selector_panel(t, spec, hooks, &mut flyouts);
        let trigger = Popover::new(format!("{}-agent-menu", spec.key), pill)
            .label("Agent and model selector")
            .width(PANEL_WIDTH)
            .padding(0.0)
            .placement(if spec.opens_below { Placement::BottomEnd } else { Placement::TopEnd })
            .open(spec.open)
            .child(panel)
            .on_close(on_close)
            .build(t, &mut mounted);
        if spec.open {
            mounted.extend(flyouts);
        }
        mounted.into_iter().fold(trigger, |trigger, e| trigger.portal(PANELS, e))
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

/// The search field with the refresh of the viewed agent's list, or the number of matches.
pub(super) fn search_bar<S: 'static>(t: &'static Tokens, spec: &SelectorSpec<'_>, hooks: &SelectorHooks<S>) -> El {
    let c = &t.colors;
    let edit_access = hooks.search_edit.clone();
    let on_change = hooks.act.clone();
    let on_key = hooks.act.clone();
    let input = text_input(
        spec.search_edit,
        if spec.touch { TEXT_BASE } else { TEXT_XS },
    )
    .key(format!("{}-selector-search", spec.key))
    .label("Search models and agents")
    .placeholder("Search models…", c.muted_foreground)
    .color(c.foreground)
    .w_full()
    .on_edit_menu(rune::edit_access(move |s: &mut S| edit_access(s)))
    .on_input_change(move |s: &mut S, tx: &mut Tx| {
        on_change(s, SelectorAct::SearchChanged, tx);
    })
    .on_input_key(move |s: &mut S, k: &KeyEvent, tx: &mut Tx| {
        let nav = match k.key {
            rune::Key::Enter => NavKey::Enter,
            rune::Key::Down => NavKey::Down,
            rune::Key::Up => NavKey::Up,
            rune::Key::Escape => NavKey::Escape,
            _ => return false,
        };
        on_key(s, SelectorAct::SearchKey(nav), tx);
        true
    });

    let refresh_key = format!("{}-selector-refresh", spec.key);
    let mut bar = row()
        .key(format!("{}-selector-search-band", spec.key))
        .mx(4.0)
        .mt(2.0)
        .h(if spec.touch { 44.0 } else { 32.0 })
        .pl(10.0)
        .pr(4.0)
        .gap(8.0)
        .items_center()
        .radius(8.0)
        .fill(c.card)
        .border(1.0, c.field_border)
        .focus_within_ring(1.0, -1.0, c.focus_ring)
        .focus_within_ring_except(refresh_key.clone())
        .child(icon(&i::SEARCH, if spec.touch { 16.0 } else { 14.0 }).color(c.muted_foreground).a11y_hidden())
        .child(col().grow(1.0).min_w(0.0).child(input));

    if spec.can_refresh_models {
        let name = spec.projection.view_tab.as_ref().map_or_else(|| "this agent".to_owned(), |tab| tab.name.clone());
        let on = hooks.act.clone();
        let off = spec.disabled || spec.models_refreshing;
        let mut refresh = IconActionButton::new(&i::REFRESH_CW, format!("Refresh {name} models")).size(IconActionSize::Sm).disabled(off);
        // An empty list shows its own spinner.
        if spec.models_refreshing && !matches!(spec.projection.view, PanelView::Loading { .. }) {
            refresh = refresh.icon_element(Spinner::new().size(14.0).decorative().build(c.muted_foreground, false));
        }
        let mut refresh = refresh.build(t).key(refresh_key);
        if !off {
            refresh = refresh.on_press(move |s: &mut S, tx: &mut Tx| on(s, SelectorAct::RefreshModels, tx));
        }
        bar = bar.child(refresh);
    }
    if let PanelView::Search { count, .. } = &spec.projection.view {
        bar = bar.child(text(count.to_string()).key(format!("{}-selector-count", spec.key)).font(tabular(TEXT_XS)).color(c.muted_foreground).pr(6.0));
    }
    bar
}
