//! The panel's agent tabs.

use model::selector::{AgentTab, TabRoom, agent_tab_selected, same_config};
use rune::{El, Tx, col, el, icon, row, text};
use theme::Tokens;
use theme::icons as i;

use super::panel::PANEL_WIDTH;
use super::rows::{PANEL_PAD, agent_glyph, divider, section_label, tab_icon_data};
use super::{SelectorAct, SelectorHooks, SelectorSpec};
use crate::base::button::GHOST_PRESS;
use crate::type_::TEXT_XS;

const STRIP_MX: f32 = 4.0;
const STRIP_GAP: f32 = 2.0;
const STRIP_WIDTH: f32 = PANEL_WIDTH - 2.0 * (PANEL_PAD + STRIP_MX);
const TAB_PX: f32 = 6.0;
const TAB_GAP: f32 = 6.0;
const GLYPH: f32 = 14.0;
const DOT: f32 = 6.0;

fn tab_height(touch: bool) -> f32 {
    if touch { 44.0 } else { 28.0 }
}

/// The width of an agent's tab with its whole name. The composer's own agent keeps the room for
/// its dot, so the tabs stay put when another agent's models open.
pub fn tab_width(name: &str, current: bool) -> f32 {
    let dot = if current { TAB_GAP + DOT } else { 0.0 };
    2.0 * TAB_PX + GLYPH + TAB_GAP + rune::text::advance(name, TEXT_XS).ceil() + dot
}

/// The panel's tab row, for `model::selector` to choose the tabs that fit it.
pub fn tab_room(tab: &dyn Fn(&AgentTab) -> f32) -> TabRoom<'_> {
    TabRoom { width: STRIP_WIDTH, gap: STRIP_GAP, more: tab_height(crate::pointer::coarse()), tab }
}

/// The agents a pick can go to, by name, and the rest behind "More agents". While another
/// agent's models show, the composer's own agent carries a neutral dot, and its name says so.
pub(super) fn tab_strip<S: 'static>(t: &'static Tokens, spec: &SelectorSpec<'_>, hooks: &SelectorHooks<S>) -> Option<El> {
    let p = &spec.projection;
    let has_more = !p.tabs.overflow.is_empty();
    if p.searching || (p.tabs.visible.len() <= 1 && !has_more) {
        return None;
    }
    let c = &t.colors;
    let h = tab_height(spec.touch);
    let tab_box = |key: String, label: String, selected: bool, act: SelectorAct| -> El {
        let mut tab = row()
            .key(key)
            .role("tab")
            .label(label)
            .checked(selected)
            .h(h)
            .gap(TAB_GAP)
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
    let mut strip = row().key(format!("{}-selector-tabs", spec.key)).role("tablist").label("Agents").mx(STRIP_MX).gap(STRIP_GAP).items_center();
    let viewing_current = p.showing_more || same_config(p.view_id.as_deref(), spec.current_config_id.as_deref());
    let shared = (STRIP_WIDTH - h) / 2.0 - STRIP_GAP;
    for tab in &p.tabs.visible {
        let selected = !p.showing_more && agent_tab_selected(tab, p.view_id.as_deref());
        let current = !viewing_current && is_current(tab, spec);
        let label = if current { format!("{}, current agent", tab.name) } else { tab.name.clone() };
        let mut btn = tab_box(format!("{}-tab-{}", spec.key, tab.config_id), label, selected, SelectorAct::SelectTab(tab.config_id.clone()))
            .px(TAB_PX)
            .min_w(0.0)
            .child(agent_glyph(t, spec.agent_icons, &tab_icon_data(tab), GLYPH, ink(selected)))
            .child(text(tab.name.clone()).key("name").font(TEXT_XS).color(ink(selected)).single_line().truncate().shrink().min_w(0.0));
        // The chat's agent and the viewed one show even where both don't fit: then the longer
        // name is cut.
        if tab_width(&tab.name, is_current(tab, spec)) > shared {
            btn = btn.shrink().help_when_descendant_truncated("name", tab.name.clone(), None);
        }
        if current {
            btn = btn.child(el().key("current").size(DOT, DOT).radius(DOT / 2.0).fill(c.muted_foreground).a11y_hidden());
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
