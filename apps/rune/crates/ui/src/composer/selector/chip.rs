//! Trigger pill, `AgentTabStrip`, and search bar for `SelectorPanelV2`.

use crate::overlay::FieldMenu as _;
use model::selector::{PanelView, agent_tab_selected};
use rune::{El, KeyEvent, Tx, col, el, icon, row, text, text_input};
use theme::Tokens;
use theme::icons as i;

use super::panel::selector_panel;
use super::rows::{agent_glyph, agent_glyph_or_bot, tab_icon_data};
use super::{NavKey, SelectorAct, SelectorHooks, SelectorSpec};
use crate::overlay::{Placement, Popover};
use crate::Spinner;
use crate::type_::{TEXT_BASE, TEXT_TOUCH, TEXT_XS};

/// The composer's agent/model trigger pill, its `SelectorPanelV2` popover (or phone sheet
/// opener), and the cancel button when a mid-chat switch is armed. `compact` (the composer at
/// rest) drops the effort and the chevron.
pub fn selector_chip<S: 'static>(
    t: &'static Tokens,
    spec: &SelectorSpec<'_>,
    compact: bool,
    hooks: &SelectorHooks<S>,
    on_close: impl Fn(&mut S) + Clone + 'static,
    layer: &mut Vec<El>,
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
        let mut pill = row()
            .key(format!("{}-agent", spec.key))
            .role("button")
            .label(spec.pill_aria.clone())
            .h(28.0)
            .px(6.0)
            .gap(6.0)
            .items_center()
            .min_w(0.0)
            .max_w(240.0)
            .radius(8.0)
            .hover(c.foreground.alpha(0.06)).press(c.foreground.alpha(crate::base::button::GHOST_PRESS))
            .disabled(spec.disabled)
            .child(chip_glyph(13.0))
            .child(
                text(spec.pill_label.clone())
                    .font(TEXT_XS)
                    .color(ink)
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
        if !spec.armed && (!compact || spec.pending) {
            pill = pill.child(icon(&i::CHEVRON_DOWN, 12.0).color(c.muted_foreground).a11y_hidden());
        }
        if !spec.disabled {
            pill = pill.on_press(move |s: &mut S, tx: &mut Tx| {
                on(s, SelectorAct::Open(next_open), tx);
            });
        }
        // The option flyouts anchor to rows inside the panel, so they mount after it.
        let mut flyouts = Vec::new();
        let panel = selector_panel(t, spec, hooks, &mut flyouts);
        let trigger = Popover::new(format!("{}-agent-menu", spec.key), pill)
            .label("Agent and model selector")
            .width(300.0)
            .padding(0.0)
            .placement(Placement::TopEnd)
            .open(spec.open)
            .child(panel)
            .on_close(on_close)
            .build(t, layer);
        if spec.open {
            layer.extend(flyouts);
        }
        trigger
    };

    if !spec.armed {
        return trigger;
    }
    let on_cancel = hooks.act.clone();
    let reach = if spec.touch { 11.0 } else { 0.0 };
    let cancel = row()
        .key(format!("{}-agent-switch-cancel", spec.key))
        .w(22.0 + 2.0 * reach)
        .h(22.0 + 2.0 * reach)
        .mx(-reach)
        .my(-reach)
        .center()
        .role("button")
        .label("Cancel agent switch")
        .child(
            row()
                .w(22.0)
                .h(22.0)
                .center()
                .radius(4.0)
                .hover(c.foreground.alpha(0.1))
                .child(icon(&i::X, 10.0).color(c.muted_foreground).a11y_hidden()),
        )
        .on_press(move |s: &mut S, tx: &mut Tx| {
            on_cancel(s, SelectorAct::CancelSwitch, tx);
        });
    row()
        .gap(2.0)
        .items_center()
        .min_w(0.0)
        .child(trigger)
        .child(cancel)
}

pub(super) fn search_bar<S: 'static>(
    t: &'static Tokens,
    spec: &SelectorSpec<'_>,
    hooks: &SelectorHooks<S>,
) -> El {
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

    let mut bar = row()
        .key(format!("{}-selector-search-band", spec.key))
        .w_full()
        .h(if spec.touch { 48.0 } else { 36.0 })
        .px(if spec.touch { 20.0 } else { 12.0 })
        .gap(8.0)
        .items_center()
        .border_sides([0.0, 0.0, 0.5, 0.0], c.border)
        .child(
            icon(&i::SEARCH, if spec.touch { 16.0 } else { 14.0 })
                .color(c.muted_foreground)
                .a11y_hidden(),
        )
        .child(col().grow(1.0).min_w(0.0).child(input));

    if spec.can_refresh_models {
        let name = spec
            .projection
            .view_tab
            .as_ref()
            .map_or_else(|| "this agent".to_owned(), |tab| tab.name.clone());
        let on = hooks.act.clone();
        let glyph: El = if spec.models_refreshing {
            Spinner::new().size(if spec.touch { 16.0 } else { 13.0 }).decorative().build(c.muted_foreground, false)
        } else {
            icon(&i::REFRESH_CW, if spec.touch { 16.0 } else { 13.0 }).color(c.muted_foreground).a11y_hidden()
        };
        let mut refresh = row()
            .key(format!("{}-selector-refresh", spec.key))
            .role("button")
            .label(format!("Refresh {name} models"))
            .w(if spec.touch { 44.0 } else { 24.0 })
            .h(if spec.touch { 44.0 } else { 24.0 })
            .center()
            .radius(6.0)
            .disabled(spec.disabled || spec.models_refreshing)
            .child(glyph);
        if !spec.disabled && !spec.models_refreshing {
            refresh = refresh.hover(c.foreground.alpha(0.06)).focusable(true).on_press(move |s: &mut S, tx: &mut Tx| {
                on(s, SelectorAct::RefreshModels, tx);
            });
        } else {
            refresh = refresh.opacity(0.5);
        }
        bar = bar.child(refresh);
    }
    if let PanelView::Search { count, .. } = &spec.projection.view {
        bar = bar.child(
            text(count.to_string())
                .font(TEXT_XS)
                .color(c.muted_foreground),
        );
    }
    bar
}

pub(super) fn tab_strip<S: 'static>(
    t: &'static Tokens,
    spec: &SelectorSpec<'_>,
    hooks: &SelectorHooks<S>,
) -> Option<El> {
    let p = &spec.projection;
    let has_more = !p.tabs.overflow.is_empty();
    let count = p.tabs.visible.len() + usize::from(has_more);
    if p.searching || (count <= 1 && !has_more) {
        return None;
    }
    let c = &t.colors;
    let tab_w = if spec.touch { 44.0 } else { 36.0 };
    let tab_h = if spec.touch { 44.0 } else { 32.0 };
    let mut strip = row()
        .key(format!("{}-selector-tabs", spec.key))
        .role("tablist")
        .label("Agents")
        .w_full()
        .px(if spec.touch { 12.0 } else { 4.0 })
        .items_center()
        .border_sides([0.0, 0.0, 0.5, 0.0], c.border);

    for tab in &p.tabs.visible {
        let selected = !p.showing_more && agent_tab_selected(tab, p.view_id.as_deref());
        let on = hooks.act.clone();
        let cid = tab.config_id.clone();
        let mut btn = col()
            .key(format!("{}-tab-{}", spec.key, tab.config_id))
            .role("tab")
            .label(tab.name.clone())
            .w(tab_w)
            .h(tab_h)
            .items_center()
            .justify_center()
            .radius(6.0)
            .hover(c.foreground.alpha(0.06)).press(c.foreground.alpha(crate::base::button::GHOST_PRESS))
            .focusable(!spec.disabled)
            .disabled(spec.disabled)
            .child(agent_glyph(
                t,
                spec.agent_icons,
                &tab_icon_data(tab),
                15.0,
                if selected { c.foreground } else { c.muted_foreground },
            ));
        if selected {
            btn = btn.child(
                el().key("indicator")
                    .w(tab_w - 16.0)
                    .h(2.0)
                    .radius(1.0)
                    .fill(c.foreground)
                    .pin(None, Some(0.0), None, None),
            );
        }
        if !spec.disabled {
            btn = btn.on_press(move |s: &mut S, tx: &mut Tx| {
                on(s, SelectorAct::SelectTab(cid.clone()), tx);
            });
        }
        strip = strip.child(btn);
    }

    if has_more {
        let selected = p.showing_more || p.view_in_overflow;
        let on = hooks.act.clone();
        let mut more_btn = col()
            .key(format!("{}-tab-more", spec.key))
            .role("tab")
            .label("More agents")
            .w(tab_w)
            .h(tab_h)
            .items_center()
            .justify_center()
            .radius(6.0)
            .hover(c.foreground.alpha(0.06)).press(c.foreground.alpha(crate::base::button::GHOST_PRESS))
            .focusable(!spec.disabled)
            .disabled(spec.disabled)
            .child(
                icon(&i::MORE_HORIZONTAL, 16.0)
                    .color(if selected {
                        c.foreground
                    } else {
                        c.muted_foreground
                    })
                    .a11y_hidden(),
            );
        if selected {
            more_btn = more_btn.child(
                el().key("indicator")
                    .w(tab_w - 16.0)
                    .h(2.0)
                    .radius(1.0)
                    .fill(c.foreground)
                    .pin(None, Some(0.0), None, None),
            );
        }
        if !spec.disabled {
            more_btn = more_btn.on_press(move |s: &mut S, tx: &mut Tx| {
                on(s, SelectorAct::ShowMore, tx);
            });
        }
        strip = strip.child(el().grow(1.0)).child(more_btn);
    }

    Some(strip)
}
