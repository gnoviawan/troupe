//! The selector's panel: search, agent tabs, one list of models, the active model's options, the
//! context bar and the account.

use model::selector::{
    AgentGroup, AgentTab, CatalogModel, FavoriteHit, PanelView, agent_tab_selected, entry_disable_reason, favorite_id,
    favorite_key, favorite_row_name,
};
use rune::{El, Key, KeyEvent, Tx, col};
use theme::Tokens;
use theme::icons as i;

use super::account::{account_list, account_row};
use super::chip::search_bar;
use super::flyout::flyout_focus_keys;
use super::options::{EFFORT, session_options};
use super::rows::{Glyphs, ModelRow, PANEL_PAD, agent_row, context_summary, divider, hint_row, model_row, section_label};
use super::setup::setup_view;
use super::states::{Lead, busy, install, message, other_error, own_error};
use super::tabs::tab_strip;
use super::{SelectorAct, SelectorHooks, SelectorSpec};

pub(super) const PANEL_WIDTH: f32 = 340.0;
/// How tall the list grows before it scrolls.
const LIST_MAX: f32 = 288.0;
/// What a short window leaves of it: three rows. Below that the whole middle scrolls.
const LIST_MIN: f32 = 160.0;

/// The panel. Only the list scrolls while the window has the room for three of its rows; in a
/// shorter one everything under the search field scrolls with it.
pub fn selector_panel<S: 'static>(t: &'static Tokens, spec: &SelectorSpec<'_>, hooks: &SelectorHooks<S>, layer: &mut Vec<El>) -> El {
    let p = &spec.projection;
    let key = &spec.key;
    let panel = col().key(format!("{key}-selector-panel")).w_full().min_h(0.0).shrink().padding(PANEL_PAD);

    if let Some(account) = spec.account.as_ref().filter(|a| a.open) {
        return panel.child(account_list(t, key, account, spec.touch, hooks));
    }

    let Body { rows, height, below } = panel_body(t, spec, hooks);
    let mut middle = col()
        .key(format!("{key}-selector-middle"))
        .w_full()
        .min_h(0.0)
        .shrink()
        .pt(4.0)
        .scroll(rune::ScrollSpec { stick_bottom: false })
        .children(tab_strip(t, spec, hooks));
    if !rows.is_empty() {
        middle = middle.child(
            col()
                .key(format!("{key}-selector-list"))
                .w_full()
                .max_h(LIST_MAX)
                .min_h(height.min(LIST_MIN))
                .shrink()
                .gap(1.0)
                .scroll(rune::ScrollSpec { stick_bottom: false })
                .children(rows),
        );
    }
    middle = middle.children(below);

    // Everything under the list is about the composer's own agent and its active model.
    let own = p.own_footer && !p.searching && spec.setup.is_none();
    if own && !active_shown(spec) && !spec.edit_sections.is_empty() {
        let pinned = ModelRow {
            key: format!("{key}-pinned-row"),
            name: spec.pinned_name.clone(),
            agent_name: None,
            description: None,
            selected: true,
            highlighted: false,
            in_favorites: false,
            favorite: None,
            starred: false,
            pick_config: p.effective_id.clone(),
            pick_model: spec.model_value.clone().unwrap_or_default(),
            pick_values: None,
        };
        middle = middle.child(
            col()
                .key(format!("{key}-selector-pinned"))
                .w_full()
                .child(section_label(t, "Current model"))
                .child(model_row(t, glyphs(spec), pinned, spec.disabled, spec.touch, hooks)),
        );
    }
    if own {
        let sections: Vec<_> = spec.edit_sections.iter().chain(&spec.rest_sections).collect();
        let options = session_options(t, key, &sections, spec.open_flyout.as_deref(), spec.disabled, spec.touch, hooks, layer);
        let usage = spec.context_summary.as_ref().map(|usage| context_summary(t, usage));
        if options.is_some() || usage.is_some() {
            middle = middle.child(divider(t)).children(options).children(usage);
        }
        // The account belongs to the agent that runs the chat now, not to an armed one.
        if let Some(account) = spec.account.as_ref().filter(|_| !spec.armed) {
            middle = middle.child(divider(t)).child(account_row(t, key, account, spec.disabled, hooks));
        }
    }
    // Not while a busy chat asks its question, nor for an agent without models.
    let nothing_to_choose = matches!(p.view, PanelView::Other { confirming: true, .. } | PanelView::Current { catalog: None });
    if let Some(other) = p.other_hint_tab.as_ref().filter(|_| spec.setup.is_none() && !nothing_to_choose) {
        middle = middle.child(hint_row(t, None, format!("Choose a model to set {EFFORT} and Fast mode for {}.", other.name)));
    }

    let mut panel = panel.child(search_bar(t, spec, hooks)).child(middle);
    // Escape closes an open flyout first and leaves the panel open, wherever focus is in the
    // panel; focus goes to the flyout's row, as from inside it.
    if let Some(open) = spec.open_flyout.as_deref() {
        let close = hooks.act.clone();
        let (_, back_to) = flyout_focus_keys(key, open);
        panel = panel.on_key(move |s: &mut S, k: &KeyEvent, tx: &mut Tx| {
            if k.key != Key::Escape {
                return false;
            }
            close(s, SelectorAct::ToggleFlyout(None), tx);
            tx.focus(back_to.clone(), true);
            true
        });
    }
    panel
}

fn glyphs<'a>(spec: &'a SelectorSpec<'_>) -> Glyphs<'a> {
    Glyphs { icons: spec.agent_icons, tabs: &spec.projection.all_tabs }
}

/// Whether the active model is one of the rows of the list.
fn active_shown(spec: &SelectorSpec<'_>) -> bool {
    matches!(&spec.projection.view, PanelView::Effective { catalog: Some(cat), .. }
        if cat.options.iter().any(|m| spec.model_value.as_deref() == Some(m.value.as_str())))
}

fn tab_of<'a>(all: &'a [AgentTab], config_id: Option<&str>) -> Option<&'a AgentTab> {
    let cid = config_id?;
    all.iter().find(|t| t.config_id == cid).or_else(|| all.iter().find(|t| agent_tab_selected(t, Some(cid))))
}

fn name_of(all: &[AgentTab], config_id: Option<&str>) -> String {
    tab_of(all, config_id).map(|t| t.name.clone()).filter(|n| !n.is_empty()).unwrap_or_else(|| "this agent".to_owned())
}

/// What the viewed agent, the search or "More agents" shows.
#[derive(Default)]
struct Body {
    /// The list's rows, which scroll.
    rows: Vec<El>,
    /// The rows' height with a mouse.
    height: f32,
    /// What must stay in sight under them: a hint, a busy chat's question, an error.
    below: Option<El>,
}

impl Body {
    fn push(&mut self, row: El, height: f32) {
        self.rows.push(row);
        self.height += height + 1.0;
    }

    fn only(below: El) -> Self {
        Self { below: Some(below), ..Self::default() }
    }
}

/// A model of `config_id`'s own catalog as a row keyed `key`.
fn catalog_row(spec: &SelectorSpec<'_>, key: String, config_id: Option<&str>, model: &CatalogModel) -> ModelRow {
    let favorite = config_id.map(|cid| (cid.to_owned(), model.value.clone(), None));
    let starred = config_id
        .is_some_and(|cid| spec.starred_ids.contains(&favorite_id(&favorite_key(cid.to_owned(), model.value.clone(), None))));
    ModelRow {
        key,
        name: model.name.clone(),
        agent_name: None,
        description: model.description.clone(),
        selected: false,
        highlighted: false,
        in_favorites: false,
        favorite,
        starred,
        pick_config: config_id.map(str::to_owned),
        pick_model: model.value.clone(),
        pick_values: None,
    }
}

fn favorite_row(spec: &SelectorSpec<'_>, fav: &FavoriteHit) -> ModelRow {
    let p = &spec.projection;
    let own = p.effective_id.as_deref() == Some(fav.config_id.as_str());
    ModelRow {
        key: format!("{}-fav-{}", spec.key, favorite_id(&fav.favorite)),
        name: favorite_row_name(&fav.model.name, fav.label.as_deref()),
        agent_name: if own { None } else { tab_of(&p.all_tabs, Some(&fav.config_id)).map(|t| t.name.clone()) },
        description: fav.model.description.clone(),
        selected: fav.active,
        highlighted: false,
        in_favorites: true,
        favorite: Some((fav.favorite.config_id.clone(), fav.favorite.model_id.clone(), fav.favorite.options.clone())),
        starred: true,
        pick_config: Some(fav.config_id.clone()),
        pick_model: fav.model.value.clone(),
        pick_values: fav.favorite.options.clone(),
    }
}

fn panel_body<S: 'static>(t: &'static Tokens, spec: &SelectorSpec<'_>, hooks: &SelectorHooks<S>) -> Body {
    const LABEL: f32 = 28.0;
    let key = &spec.key;
    if let Some(setup) = &spec.setup {
        return Body::only(setup_view(t, spec.agent_icons, key, setup, spec.disabled, spec.touch, hooks));
    }
    let p = &spec.projection;
    let mut out = Body::default();
    let model = |row: ModelRow, out: &mut Body| {
        let h = row.height();
        out.push(model_row(t, glyphs(spec), row, spec.disabled, spec.touch, hooks), h);
    };
    let agent = |tab: &AgentTab, row_key: String, badge: Option<&str>, highlighted: bool, out: &mut Body| {
        let on = hooks.act.clone();
        let cid = tab.config_id.clone();
        let act = if spec.not_set_up.contains(&cid) { SelectorAct::OpenSetup(cid) } else { SelectorAct::SelectTab(cid) };
        let row = agent_row(t, spec.agent_icons, row_key, tab, badge, highlighted, spec.disabled, spec.touch, move |s: &mut S, tx: &mut Tx| {
            on(s, act.clone(), tx);
        });
        out.push(row, 28.0);
    };
    let badge_of = |tab: &AgentTab| spec.badges.get(&tab.config_id).map(String::as_str);

    match &p.view {
        PanelView::Search { count: 0, .. } => {
            return Body::only(message(t, "No models or agents match.", Some("Try another name."), Lead::None));
        }
        PanelView::Search { own, others, agents, .. } => {
            let effective = p.effective_id.as_deref();
            let own = own.iter().map(|m| {
                let mut row = catalog_row(spec, format!("{key}-search-own-{}", m.value), effective, m);
                row.selected = spec.model_value.as_deref() == Some(m.value.as_str());
                (effective, row)
            });
            let others = others.iter().map(|hit| {
                let cid = hit.config_id.as_str();
                (Some(cid), catalog_row(spec, format!("{key}-search-other-{cid}-{}", hit.model.value), Some(cid), &hit.model))
            });
            let mut at = 0;
            for (cid, mut row) in own.chain(others) {
                row.agent_name = tab_of(&p.all_tabs, cid).map(|t| t.name.clone());
                row.highlighted = at == spec.highlight;
                model(row, &mut out);
                at += 1;
            }
            for tab in agents {
                agent(tab, format!("{key}-search-agent-{}", tab.config_id), badge_of(tab), at == spec.highlight, &mut out);
                at += 1;
            }
        }
        PanelView::More { groups } => {
            for (n, group) in groups.iter().enumerate() {
                if n > 0 {
                    out.push(divider(t), 8.5);
                }
                if group.group != AgentGroup::Ready {
                    out.push(section_label(t, group.label.clone()), LABEL);
                }
                for tab in &group.tabs {
                    // The group's own label says "Not set up".
                    let badge = if group.group == AgentGroup::Setup { None } else { badge_of(tab) };
                    agent(tab, format!("{key}-more-{}", tab.config_id), badge, false, &mut out);
                }
            }
        }
        PanelView::Install { tab, entry, installing, install_blocked, can_install } => {
            let reason = entry_disable_reason(entry);
            return Body::only(install(t, key, tab, reason, *installing, *install_blocked, *can_install, hooks));
        }
        PanelView::Effective { catalog: None, .. } => {
            return Body::only(message(t, "This agent gives no model choice.", spec.capabilities.as_deref(), Lead::None));
        }
        PanelView::Effective { catalog: Some(cat), favorites, stale } => {
            let heading = if favorites.is_empty() {
                "Model".to_owned()
            } else {
                out.push(section_label(t, "Favorites"), LABEL);
                for fav in favorites {
                    model(favorite_row(spec, fav), &mut out);
                }
                p.view_tab.as_ref().map_or_else(|| "Models".to_owned(), |tab| tab.name.clone())
            };
            out.push(section_label(t, heading), LABEL);
            for m in &cat.options {
                let mut row = catalog_row(spec, format!("{key}-model-{}", m.value), p.effective_id.as_deref(), m);
                row.selected = spec.model_value.as_deref() == Some(m.value.as_str());
                model(row, &mut out);
            }
            if let Some((status, err)) = stale.as_ref().and_then(|s| Some((s, s.error.as_ref()?))) {
                let title = format!("{}. These models are from the last session.", err.label);
                out.below = Some(own_error(t, key, title, Some(&err.detail), status, true, hooks));
            }
        }
        PanelView::Current { catalog } => {
            let viewed = name_of(&p.all_tabs, p.view_id.as_deref());
            let keeps = format!("Keeps {viewed} and cancels the switch to {}.", name_of(&p.all_tabs, p.effective_id.as_deref()));
            let hint = hint_row(t, Some(&i::UNDO2), keeps);
            let Some(cat) = catalog else {
                let none = message(t, format!("{viewed} gives no model choice."), spec.capabilities.as_deref(), Lead::None);
                return Body::only(col().w_full().child(none).child(hint));
            };
            out.push(section_label(t, format!("{viewed} models")), LABEL);
            for m in &cat.options {
                model(catalog_row(spec, format!("{key}-cur-{}", m.value), p.view_id.as_deref(), m), &mut out);
            }
            out.below = Some(hint);
        }
        PanelView::Other { catalog, confirming } => {
            let target = name_of(&p.all_tabs, p.view_id.as_deref());
            out.push(section_label(t, format!("{target} models")), LABEL);
            for m in &catalog.options {
                let mut row = catalog_row(spec, format!("{key}-other-{}", m.value), p.view_id.as_deref(), m);
                row.selected = *confirming && spec.confirm_model.as_deref() == Some(m.value.as_str());
                model(row, &mut out);
            }
            out.below = Some(if *confirming {
                busy(t, key, &spec.current_agent_name, spec.turn_busy, hooks)
            } else {
                let words = if spec.empty_chat {
                    format!("Starts this chat on {target}.")
                } else {
                    format!("Switches to {target} on the next send.")
                };
                hint_row(t, Some(&i::ARROW_RIGHT_LEFT), words)
            });
        }
        PanelView::Error { title, detail, status: Some(status), .. } => {
            return Body::only(own_error(t, key, title.clone(), detail.as_deref(), status, false, hooks));
        }
        PanelView::Error { title, detail, can_retry, .. } => {
            return Body::only(other_error(t, key, title, detail.as_deref(), *can_retry, spec.other_sign_in.as_ref(), hooks));
        }
        PanelView::Loading { title } => return Body::only(message(t, title.clone(), None, Lead::Loading)),
    }
    out
}
