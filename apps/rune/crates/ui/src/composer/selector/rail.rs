//! The providers, by icon, at the left of the list: Favorites, the agents a pick can go to, and
//! "Add provider". The column keeps its place, its order and its tiles whatever the list beside
//! it shows, so a provider never moves under the pointer.

use std::rc::Rc;

use model::selector::{AgentTab, ListRow, PanelView, agent_tab_selected, same_config};
use rune::{El, KeyEvent, Side, Tx, col, el, icon, row};
use theme::Tokens;
use theme::icons as i;

use crate::ThinBar as _;
use super::rows::{Scale, agent_glyph, move_focus, tab_icon_data};
use super::{SelectorAct, SelectorHooks, SelectorSpec};
use crate::base::button::GHOST_PRESS;

const PAD: f32 = 6.0;
const DOT: f32 = 6.0;

/// One tile of the rail.
struct Tile {
    key: String,
    name: String,
    label: String,
    selected: bool,
    /// Was searched and has no match.
    dim: bool,
    act: SelectorAct,
    face: El,
}

pub(super) fn rail<S: 'static>(t: &'static Tokens, spec: &SelectorSpec<'_>, hooks: &SelectorHooks<S>) -> El {
    let c = &t.colors;
    let p = &spec.projection;
    let key = &spec.key;
    let scale = Scale::of(spec);
    let (side, glyph) = if scale.touch { (44.0, 20.0) } else { (28.0, 16.0) };
    // A search looks through every provider, so none is open; a setup opens its own agent.
    let setup = spec.setup.as_ref().map(|s| s.tab.config_id.as_str());
    let viewed = if p.searching { None } else { setup.or(p.view_id.as_deref()) };
    let shows = |on: bool| on && !p.searching && setup.is_none();
    let viewing_current = same_config(viewed, spec.current_config_id.as_deref());
    let ink = |selected: bool| if selected { c.foreground } else { c.muted_foreground };

    let on_favorites = shows(matches!(p.view, PanelView::Favorites { .. }));
    let mut tiles = vec![Tile {
        key: format!("{key}-tab-favorites"),
        name: "Favorites".to_owned(),
        label: "Favorites".to_owned(),
        selected: on_favorites,
        dim: false,
        act: SelectorAct::ShowFavorites,
        face: icon(&i::STAR, glyph).color(ink(on_favorites)).a11y_hidden(),
    }];
    for tab in &p.tabs.visible {
        let selected = agent_tab_selected(tab, viewed);
        let current = !viewing_current && agent_tab_selected(tab, spec.current_config_id.as_deref());
        let label = match current {
            true if spec.crew_words() => format!("{}, in use", tab.name),
            true => format!("{}, current agent", tab.name),
            false => tab.name.clone(),
        };
        let mut face = row().center().child(agent_glyph(t, spec.agent_icons, &tab_icon_data(tab), glyph, ink(selected)));
        if current {
            let off = -(side - glyph) / 2.0 + 2.0;
            face = face.child(el().key("current").pin(None, None, Some(off), Some(off)).size(DOT, DOT).radius(DOT / 2.0).fill(c.muted_foreground).a11y_hidden());
        }
        tiles.push(Tile {
            key: format!("{key}-tab-{}", tab.config_id),
            name: label.clone(),
            label,
            selected,
            dim: p.searching && !has_match(spec, tab) && !p.unsearched.contains(tab),
            act: SelectorAct::SelectTab(tab.config_id.clone()),
            face,
        });
    }
    let agents = tiles.len();
    if !p.tabs.overflow.is_empty() {
        let selected = shows(matches!(p.view, PanelView::More { .. }));
        tiles.push(Tile {
            key: format!("{key}-tab-more"),
            name: "Add provider".to_owned(),
            label: "Add provider".to_owned(),
            selected,
            dim: false,
            act: SelectorAct::ShowMore,
            face: icon(&i::PLUS, glyph).color(ink(selected)).a11y_hidden(),
        });
    }

    let stops: Rc<[String]> = if spec.disabled { Rc::from([]) } else { tiles.iter().map(|tile| tile.key.clone()).collect() };
    let mut drawn = tiles.into_iter().map(|tile| {
        let mut e = row()
            .key(tile.key.clone())
            .role("tab")
            // Opening a provider can start it, so the arrows only reach its tile.
            .no_focus_follows()
            .press_on_return()
            .label(tile.label)
            .checked(tile.selected)
            .help(tile.name)
            .help_side(Side::Left)
            .size(side, side)
            .center()
            .radius(8.0)
            .hover(c.foreground.alpha(if tile.selected { 0.0 } else { 0.06 }))
            .press(c.foreground.alpha(GHOST_PRESS))
            .focusable(!spec.disabled)
            .disabled(spec.disabled)
            .child(if tile.dim { tile.face.opacity(0.35) } else { tile.face });
        if tile.selected {
            e = e.fill(c.foreground.alpha(0.10));
        }
        if !spec.disabled {
            let (on, act) = (hooks.act.clone(), tile.act);
            let (stops, me) = (stops.clone(), tile.key);
            e = e
                .on_press(move |s: &mut S, tx: &mut Tx| on(s, act.clone(), tx))
                .on_key(move |_: &mut S, k: &KeyEvent, tx: &mut Tx| move_focus(&stops, &me, k, tx));
        }
        e
    });
    let mut list = col()
        .key(format!("{key}-selector-tabs"))
        .w_full()
        .grow(1.0)
        .shrink()
        .min_h(0.0)
        .py(PAD)
        .gap(2.0)
        .items_center()
        .scroll(rune::ScrollSpec { stick_bottom: false })
        .children(drawn.next())
        .child(el().w(16.0).h(0.5).my(4.0).fill(c.border));
    list = list.children(drawn.by_ref().take(agents - 1));
    col()
        .key(format!("{key}-selector-rail"))
        .role("tablist")
        .label(if spec.crew_words() { "AIs" } else { "Providers" })
        .w(scale.rail_width())
        .min_h(0.0)
        .child(list.thin_bar(t))
        .children(drawn.next().map(|add| col().w_full().items_center().py(PAD).child(add)))
}

/// Whether the search found the agent, or a model of it.
fn has_match(spec: &SelectorSpec<'_>, tab: &AgentTab) -> bool {
    spec.projection.list.iter().any(|section| {
        agent_tab_selected(tab, section.config_id.as_deref())
            || section.rows.iter().any(|row| matches!(row, ListRow::Agent(found) if found.config_id == tab.config_id))
    })
}
