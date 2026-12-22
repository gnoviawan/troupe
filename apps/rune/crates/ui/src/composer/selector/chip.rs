//! The model chip that opens the panel, the panel's search field and agent tabs, and the line
//! that says who gets the next message after a switch.

use crate::overlay::FieldMenu as _;
use model::selector::{AgentTab, PanelView, agent_tab_selected, same_config};
use rune::{El, KeyEvent, Span, Tx, col, el, icon, row, text, text_input};
use theme::Tokens;
use theme::icons as i;

use super::account::chip_dot;
use super::panel::selector_panel;
use super::rows::{agent_glyph, agent_glyph_or_bot, divider, section_label, tab_icon_data};
use crate::composer::account_chip::ChipDot;
use super::{NavKey, SelectorAct, SelectorHooks, SelectorSpec};
use crate::Spinner;
use crate::base::button::GHOST_PRESS;
use crate::base::diff_stat_counts::tabular;
use crate::base::{IconActionButton, IconActionSize};
use crate::overlay::{PANELS, Placement, Popover};
use crate::type_::{TEXT_BASE, TEXT_TOUCH, TEXT_XS};

/// The composer's agent and model chip with its panel (on the phone it opens the sheet), and the
/// cancel button when a mid-chat switch is armed. `compact` (the composer at
/// rest) drops the effort and the chevron.
pub fn selector_chip<S: 'static>(
    t: &'static Tokens,
    spec: &SelectorSpec<'_>,
    compact: bool,
    hooks: &SelectorHooks<S>,
    on_close: impl Fn(&mut S) + Clone + 'static,
) -> El {
    let c = &t.colors;
    // `AgentGlyph` on the trigger: the shown agent's logo; React's `Bot` with no agent.
    let chip_glyph = |size: f32| match &spec.chip_icon {
        Some(data) => agent_glyph_or_bot(t, spec.agent_icons, data, size, c.muted_foreground),
        None => icon(&i::BOT, size).color(c.muted_foreground).a11y_hidden(),
    };
    let ink = if spec.armed {
        c.foreground
    } else {
        c.muted_foreground
    };

    let trigger = if spec.phone_sheet {
        let on = hooks.act.clone();
        let mut pill = row()
            .key(format!("{}-agent", spec.key))
            .role("button")
            .label(spec.pill_aria.clone())
            .h(44.0)
            .my(-4.0)
            .pl(4.0)
            .pr(6.0)
            .gap(6.0)
            .items_center()
            .min_w(0.0)
            .radius(8.0)
            .hover(c.foreground.alpha(0.06)).press(c.foreground.alpha(crate::base::button::GHOST_PRESS))
            .disabled(spec.disabled)
            .child(chip_glyph(14.0))
            .child(
                // The phone text floor: `text-sm` reads 15/24 on a touch phone.
                text(spec.pill_label.clone())
                    .font(TEXT_TOUCH)
                    .color(ink)
                    .single_line()
                    .truncate()
                    .min_w(0.0),
            );
        if !spec.armed
            && let Some(effort) = &spec.effort_name
        {
            pill = pill.child(
                text(effort.clone())
                    .font(TEXT_TOUCH)
                    .color(c.muted_foreground)
                    .single_line(),
            );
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
        let account = spec.account.as_ref();
        let mut pill = row()
            .key(format!("{}-agent", spec.key))
            .role("button")
            .label(match account {
                Some(a) if a.dot != ChipDot::Ok => format!("{}. {}", spec.pill_aria, a.aria),
                _ => spec.pill_aria.clone(),
            })
            .h(28.0)
            .px(6.0)
            .gap(6.0)
            .items_center()
            .min_w(0.0)
            .max_w(240.0)
            .radius(8.0)
            .hover(c.foreground.alpha(0.06)).press(c.foreground.alpha(GHOST_PRESS))
            .disabled(spec.disabled)
            .child(chip_glyph(14.0))
            .child(
                text(spec.pill_label.clone())
                    .font(TEXT_XS)
                    .color(c.foreground)
                    .single_line()
                    .truncate()
                    .min_w(0.0),
            );
        if !spec.armed
            && !compact
            && let Some(effort) = &spec.effort_name
        {
            pill = pill.child(
                text(effort.clone())
                    .font(TEXT_XS)
                    .color(c.muted_foreground)
                    .single_line(),
            );
        }
        pill = pill.children(account.and_then(|a| chip_dot(t, a)));
        if !spec.armed && (!compact || spec.pending) {
            pill = pill.child(icon(&i::CHEVRON_DOWN, 12.0).color(c.muted_foreground).a11y_hidden());
        }
        if spec.open {
            pill = pill.fill(c.foreground.alpha(0.10));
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
            .width(340.0)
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

    if !spec.armed {
        return trigger;
    }
    let on_cancel = hooks.act.clone();
    let cancel = IconActionButton::new(&i::X, "Cancel agent switch")
        .size(IconActionSize::Sm)
        .build(t)
        .key(format!("{}-agent-switch-cancel", spec.key))
        .on_press(move |s: &mut S, tx: &mut Tx| on_cancel(s, SelectorAct::CancelSwitch, tx));
    row().gap(2.0).items_center().min_w(0.0).child(trigger).child(cancel)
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
        .border(1.0, c.border.alpha(0.6))
        .hover_border(c.field_border)
        .focus_within_ring(1.0, -1.0, c.focus_ring)
        .focus_within_ring_except(refresh_key.clone())
        .child(icon(&i::SEARCH, if spec.touch { 16.0 } else { 14.0 }).color(c.muted_foreground).a11y_hidden())
        .child(col().grow(1.0).min_w(0.0).child(input));

    if spec.can_refresh_models {
        let name = spec.projection.view_tab.as_ref().map_or_else(|| "this agent".to_owned(), |tab| tab.name.clone());
        let on = hooks.act.clone();
        let off = spec.disabled || spec.models_refreshing;
        let mut refresh = IconActionButton::new(&i::REFRESH_CW, format!("Refresh {name} models")).size(IconActionSize::Sm).disabled(off);
        if spec.models_refreshing {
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

/// The agents a pick can go to, by name, and the rest behind "More agents". While another
/// agent's models show, the composer's own agent carries a dot.
pub(super) fn tab_strip<S: 'static>(t: &'static Tokens, spec: &SelectorSpec<'_>, hooks: &SelectorHooks<S>) -> Option<El> {
    let p = &spec.projection;
    let has_more = !p.tabs.overflow.is_empty();
    if p.searching || (p.tabs.visible.len() <= 1 && !has_more) {
        return None;
    }
    let c = &t.colors;
    let h = if spec.touch { 44.0 } else { 28.0 };
    let tab_box = |key: String, label: String, selected: bool, act: SelectorAct| -> El {
        let mut tab = row()
            .key(key)
            .role("tab")
            .label(label)
            .checked(selected)
            .h(h)
            .gap(6.0)
            .center()
            .radius(8.0)
            .hover(c.foreground.alpha(if selected { 0.0 } else { 0.06 }))
            .press(c.foreground.alpha(GHOST_PRESS))
            .focusable(!spec.disabled)
            .disabled(spec.disabled);
        if selected {
            tab = tab.fill(c.foreground.alpha(0.10));
        }
        if !spec.disabled {
            let on = hooks.act.clone();
            tab = tab.on_press(move |s: &mut S, tx: &mut Tx| on(s, act.clone(), tx));
        }
        tab
    };
    let ink = |selected: bool| if selected { c.foreground } else { c.muted_foreground };
    let mut strip = row().key(format!("{}-selector-tabs", spec.key)).role("tablist").label("Agents").mx(4.0).gap(2.0).items_center();
    let viewing_current = p.showing_more || same_config(p.view_id.as_deref(), spec.current_config_id.as_deref());
    for tab in &p.tabs.visible {
        let selected = !p.showing_more && agent_tab_selected(tab, p.view_id.as_deref());
        let current = !viewing_current && is_current(tab, spec);
        let label = if current { format!("{}, current agent", tab.name) } else { tab.name.clone() };
        let mut btn = tab_box(format!("{}-tab-{}", spec.key, tab.config_id), label, selected, SelectorAct::SelectTab(tab.config_id.clone()))
            .px(6.0)
            .min_w(0.0)
            .child(agent_glyph(t, spec.agent_icons, &tab_icon_data(tab), 14.0, ink(selected)))
            .child(text(tab.name.clone()).key("name").font(TEXT_XS).color(ink(selected)).single_line().truncate().shrink().min_w(0.0));
        // The picked tab keeps its whole name; the others give way.
        btn = if selected { btn } else { btn.shrink().help_when_descendant_truncated("name", tab.name.clone(), None) };
        if current {
            btn = btn.child(el().key("current").size(6.0, 6.0).radius(3.0).fill(c.success).a11y_hidden());
        }
        strip = strip.child(btn);
    }
    if has_more {
        let selected = p.showing_more || p.view_in_overflow;
        strip = strip.child(
            tab_box(format!("{}-tab-more", spec.key), "More agents".to_owned(), selected, SelectorAct::ShowMore)
                .w(h)
                .child(icon(&i::MORE_HORIZONTAL, 14.0).color(ink(selected)).a11y_hidden()),
        );
    }
    Some(col().w_full().child(section_label(t, "Agent")).child(strip).child(divider(t).mt(8.0)))
}

fn is_current(tab: &AgentTab, spec: &SelectorSpec<'_>) -> bool {
    agent_tab_selected(tab, spec.current_config_id.as_deref())
}
