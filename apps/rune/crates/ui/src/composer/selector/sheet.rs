//! The phone composer's model sheet (`mobile/MobileModelSheet.tsx` and its parts:
//! `MobileProviderList`, `MobileProviderSetup`, `MobileSheetOptions` and `MobileUsageCard`).
//!
//! The root view stacks the Provider row, the options card (Effort, Mode, Fast, Context window
//! and the rest), the search field, the model list and the usage card. Sub-views sit above it on
//! a route stack the app owns: every provider grouped by what a tap does, an agent's install
//! view, an agent's setup screen (save, start, sign in), and an option's choices. The panel's
//! state is the desktop selector's ([`SelectorSpec`]); only the routes, the provider search, the
//! Mode option, the model counts and the usage card are the sheet's own.

mod rows;
mod setup;
mod usage;

use std::collections::BTreeMap;
use std::rc::Rc;

use model::selector::{
    AgentGroup, AgentTab, CatalogModel, ChoiceSection, FavoriteHit, PanelView,
    agent_tab_selected, entry_disable_reason, favorite_id, favorite_key, favorite_row_name,
    group_agent_tabs, is_installed_tab,
};
use rune::{El, TextEdit, Tx, col, icon, row, text};
use theme::Tokens;
use theme::icons as i;

use self::rows::{Accessory, Row, group, hint, message, search_field, title_text, value_text};
pub use self::usage::{CompactView, ContextUse};
use super::setup::{busy_block, install_state, status_actions};
use super::{SelectorAct, SelectorHooks, SelectorSpec};
use crate::composer::controls::{Risk, chip_label, mode_kind};
use crate::mobile::sheet_card;
use crate::type_::TEXT_TOUCH;
use crate::{Button, ButtonSize, ButtonVariant, Spinner, Switch, SwitchSize, skeleton};

/// Past this many models the root shows its search field even for one agent.
pub const SEARCH_THRESHOLD: usize = 12;
/// The prefix of every key the sheet draws.
pub const KEY: &str = "model-sheet";

/// A view pushed above the sheet's model list (`SheetRoute`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SheetRoute {
    Providers,
    Install(String),
    Setup(String),
    Option(String),
    /// The accounts of the agent the composer runs.
    Accounts,
}

/// Everything the sheet draws beyond the selector's own state.
pub struct SheetSpec<'a> {
    pub selector: SelectorSpec<'a>,
    pub routes: &'a [SheetRoute],
    pub provider_edit: &'a TextEdit,
    /// The chat's modes as the options card's Mode row.
    pub mode: Option<ChoiceSection>,
    /// Model counts of the ready agents (`useKnownCatalogs`), for the providers list.
    pub model_counts: BTreeMap<String, usize>,
    pub context: Option<ContextUse>,
    /// An agent's icon at a size.
    pub glyph: &'a dyn Fn(&AgentTab, f32) -> El,
}

/// A press in the sheet.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SheetAct {
    Selector(SelectorAct),
    Push(SheetRoute),
    /// Back one view.
    Pop,
    /// `pickProvider`: a provider row (or the failed list's "Use …").
    PickProvider(String),
    ProviderSearch,
    PickMode(String),
    /// The Context row's Compact: `/compact` sent as a prompt.
    Compact,
}

type EditAccess<S> = Rc<dyn for<'a> Fn(&'a mut S) -> &'a mut TextEdit>;

/// Callbacks wiring the sheet into app state.
pub struct SheetHooks<S> {
    pub selector: SelectorHooks<S>,
    pub act: Rc<dyn Fn(&mut S, SheetAct, &mut Tx)>,
    pub provider_edit: EditAccess<S>,
}

/// The sheet's title, its depth (for Back) and its rows.
pub struct SheetBody {
    pub title: String,
    pub depth: usize,
    pub children: Vec<El>,
}

/// `sheetOptions` folded with Mode: what the options card lists.
#[must_use]
pub fn options_of(spec: &SheetSpec<'_>) -> Vec<ChoiceSection> {
    model::selector::sheet_options(&spec.selector.edit_sections, &spec.selector.rest_sections, spec.mode.clone())
}

fn send<S: 'static>(hooks: &SheetHooks<S>, act: SheetAct) -> impl Fn(&mut S, &mut Tx) + Clone + 'static {
    let on = hooks.act.clone();
    move |s: &mut S, tx: &mut Tx| on(s, act.clone(), tx)
}

fn tab_of<'a>(all: &'a [AgentTab], config_id: Option<&str>) -> Option<&'a AgentTab> {
    let id = config_id?;
    all.iter().find(|t| t.config_id == id).or_else(|| all.iter().find(|t| agent_tab_selected(t, Some(id))))
}

fn name_of(all: &[AgentTab], config_id: Option<&str>) -> String {
    tab_of(all, config_id).map(|t| t.name.clone()).filter(|n| !n.is_empty()).unwrap_or_else(|| "this agent".to_owned())
}

/// The sheet's title, depth and rows for the top route.
pub fn sheet_body<S: 'static>(t: &'static Tokens, spec: &SheetSpec<'_>, hooks: &SheetHooks<S>) -> SheetBody {
    let p = &spec.selector.projection;
    let depth = spec.routes.len();
    let (title, children) = match spec.routes.last() {
        Some(SheetRoute::Providers) => ("Providers".to_owned(), providers_view(t, spec, hooks)),
        Some(SheetRoute::Install(id)) => {
            let name = tab_of(&p.all_tabs, Some(id)).map_or_else(|| "Install".to_owned(), |tab| tab.name.clone());
            (name, vec![list(t, spec, hooks).0])
        }
        Some(SheetRoute::Setup(id)) => {
            let name = tab_of(&p.all_tabs, Some(id)).map_or_else(|| "Set up".to_owned(), |tab| tab.name.clone());
            let body = spec.selector.setup.as_ref().map(|setup| setup::setup_screen(t, spec, setup, hooks)).into_iter().collect();
            (name, body)
        }
        Some(SheetRoute::Option(id)) => match options_of(spec).into_iter().find(|o| o.id() == id) {
            Some(option @ ChoiceSection::Radio { .. }) => (option.label().to_owned(), vec![choice_list(t, spec, &option, hooks)]),
            _ => ("Select model".to_owned(), Vec::new()),
        },
        Some(SheetRoute::Accounts) => match &spec.selector.account {
            Some(account) => (account.heading.clone(), usage::accounts_view(t, account, hooks)),
            None => ("Select model".to_owned(), Vec::new()),
        },
        None => ("Select model".to_owned(), root_view(t, spec, hooks)),
    };
    SheetBody { title, depth, children }
}

fn refresh_aside<S: 'static>(t: &'static Tokens, spec: &SelectorSpec<'_>, hooks: &SheetHooks<S>) -> Option<El> {
    if !spec.can_refresh_models {
        return None;
    }
    let c = &t.colors;
    let name = spec
        .projection
        .view_tab
        .as_ref()
        .map_or_else(|| "this agent".to_owned(), |tab| tab.name.clone());
    let glyph: El = if spec.models_refreshing {
        Spinner::new().size(16.0).decorative().build(c.muted_foreground, false)
    } else {
        icon(&i::REFRESH_CW, 16.0).color(c.muted_foreground).a11y_hidden()
    };
    let mut button = row()
        .key(format!("{}-provider-refresh", spec.key))
        .role("button")
        .label(format!("Refresh {name} models"))
        .size(44.0, 44.0)
        .center()
        .radius(8.0)
        .disabled(spec.disabled || spec.models_refreshing)
        .child(glyph);
    if !spec.disabled && !spec.models_refreshing {
        let on = hooks.selector.act.clone();
        button = button.hover(c.foreground.alpha(0.06)).focusable(true).on_press(move |s: &mut S, tx: &mut Tx| {
            on(s, SelectorAct::RefreshModels, tx);
        });
    } else {
        button = button.opacity(0.5);
    }
    Some(button)
}

fn root_view<S: 'static>(t: &'static Tokens, spec: &SheetSpec<'_>, hooks: &SheetHooks<S>) -> Vec<El> {
    let c = &t.colors;
    let sel = &spec.selector;
    let p = &sel.projection;
    let mut out = Vec::new();
    let (list_el, model_count) = list(t, spec, hooks);
    let tabs = &p.all_tabs;
    if let Some(view_tab) = &p.view_tab {
        let title = col()
            .min_w(0.0)
            .child(text("Provider").font(TEXT_TOUCH).color(c.muted_foreground))
            .child(title_text(t, &view_tab.name));
        let mut r = Row::new(t, format!("{KEY}-provider"), format!("Provider, {}", view_tab.name));
        r.title = title;
        r.icon = Some((spec.glyph)(view_tab, 18.0));
        r.tall = true;
        if tabs.len() > 1 {
            let value = match &p.view {
                PanelView::Loading { .. } => "Loading…".to_owned(),
                PanelView::Error { status: None, .. } => "Not loaded".to_owned(),
                _ => format!("{} available", tabs.len()),
            };
            r.value = Some(value_text(value, c.muted_foreground));
            r.accessory = Accessory::Chevron;
            r.disabled = sel.disabled;
            out.push(group(t, None, vec![r.build(
                t,
                Some(send(hooks, SheetAct::Push(SheetRoute::Providers))),
                refresh_aside(t, sel, hooks),
            )]));
        } else {
            out.push(group(t, None, vec![r.build::<S>(t, None::<fn(&mut S, &mut Tx)>, refresh_aside(t, sel, hooks))]));
        }
    }
    if p.own_footer && !p.searching {
        let rows = options_card(t, spec, hooks);
        if !rows.is_empty() {
            out.push(group(t, None, rows));
        }
    }
    if p.searching || tabs.len() > 1 || model_count > SEARCH_THRESHOLD {
        let on = hooks.selector.act.clone();
        out.push(search_field(
            t,
            &format!("{KEY}-search"),
            sel.search_edit,
            "Search models…",
            "Search models and agents",
            hooks.selector.search_edit.clone(),
            move |s: &mut S, tx: &mut Tx| on(s, SelectorAct::SearchChanged, tx),
        ));
    }
    out.push(list_el);
    if let Some(other) = &p.other_hint_tab {
        out.push(hint(t, format!("Choose a model to set the options for {}.", other.name)));
    }
    if !p.searching
        && let Some(card) = usage::usage_card(t, spec, hooks)
    {
        out.push(card);
    }
    out
}

/// The model list of the projection's view, and how many models it lists.
fn list<S: 'static>(t: &'static Tokens, spec: &SheetSpec<'_>, hooks: &SheetHooks<S>) -> (El, usize) {
    let sel = &spec.selector;
    let p = &sel.projection;
    let model_value = sel.model_value.as_deref();
    match &p.view {
        PanelView::Search { own, others, agents, count } => {
            if *count == 0 {
                return (message(t, "No models or agents match.", Some("Try another name.")), 0);
            }
            let mut rows = model_rows(t, spec, hooks, p.effective_id.as_deref(), own, model_value, true, None);
            for hit in others {
                rows.extend(model_rows(t, spec, hooks, Some(&hit.config_id), std::slice::from_ref(&hit.model), None, true, None));
            }
            rows.extend(agents.iter().map(|tab| agent_row(t, spec, hooks, tab)));
            (group(t, None, rows), 0)
        }
        PanelView::Install { tab, entry, installing, install_blocked, can_install } => {
            let act = hooks.selector.clone();
            let el = install_state(t, KEY, tab, tab.config_id.clone(), entry_disable_reason(entry), *installing, *install_blocked, *can_install, &act);
            (el, 0)
        }
        PanelView::Effective { catalog, favorites, stale } => {
            let Some(catalog) = catalog else {
                return (message(t, "This agent gives no model choice.", sel.capabilities.as_deref()), 0);
            };
            let mut col_el = col().w_full().gap(16.0);
            if !favorites.is_empty() {
                let rows = favorites
                    .iter()
                    .flat_map(|fav| {
                        model_rows(t, spec, hooks, Some(&fav.config_id), std::slice::from_ref(&fav.model), fav.active.then_some(model_value).flatten(), true, Some(fav))
                    })
                    .collect();
                col_el = col_el.child(group(t, Some("Favorites".to_owned()), rows));
            }
            let label = (!favorites.is_empty()).then(|| name_of(&p.all_tabs, p.effective_id.as_deref()));
            let rows = model_rows(t, spec, hooks, p.effective_id.as_deref(), &catalog.options, model_value, false, None);
            col_el = col_el.child(group(t, label, rows));
            if let Some(status) = stale
                && let Some(error) = &status.error
            {
                let title = format!("{}. These models are from the last session.", error.label);
                col_el = col_el.child(status_actions(t, KEY, title, Some(&error.detail), status, true, &hooks.selector));
            }
            (col_el, catalog.options.len())
        }
        PanelView::Current { catalog } => {
            let view = p.view_id.as_deref();
            let mut col_el = col().w_full().gap(8.0);
            let count = catalog.as_ref().map_or(0, |c| c.options.len());
            col_el = col_el.child(match catalog {
                Some(catalog) => group(t, None, model_rows(t, spec, hooks, view, &catalog.options, None, false, None)),
                None => message(t, &format!("{} gives no model choice.", name_of(&p.all_tabs, view)), None),
            });
            let words = format!("Keeps {} and cancels the switch to {}.", name_of(&p.all_tabs, view), name_of(&p.all_tabs, p.effective_id.as_deref()));
            (col_el.child(hint(t, words)), count)
        }
        PanelView::Other { catalog, confirming } => {
            let view = p.view_id.as_deref();
            let mut col_el = col().w_full().gap(8.0).child(group(t, None, model_rows(t, spec, hooks, view, &catalog.options, None, false, None)));
            col_el = if *confirming {
                col_el.child(busy_block(t, KEY, &sel.current_agent_name, sel.turn_busy, &hooks.selector))
            } else {
                let target = name_of(&p.all_tabs, view);
                col_el.child(hint(t, if sel.empty_chat { format!("Starts this chat on {target}") } else { format!("Switches to {target} on the next send") }))
            };
            (col_el, catalog.options.len())
        }
        PanelView::Error { title, detail, status, can_retry, sign_in_tab } => {
            if let Some(status) = status {
                return (status_actions(t, KEY, title.clone(), detail.as_deref(), status, false, &hooks.selector), 0);
            }
            let mut actions = Vec::new();
            if p.view_id != p.effective_id
                && let Some(fallback) = tab_of(&p.all_tabs, p.effective_id.as_deref())
            {
                actions.push(("fallback", format!("Use {}", fallback.name), false, SheetAct::PickProvider(fallback.config_id.clone())));
            }
            if let Some(tab) = sign_in_tab {
                actions.push(("sign-in", format!("Sign in to {}", tab.name), true, SheetAct::Push(SheetRoute::Setup(tab.config_id.clone()))));
            }
            if *can_retry {
                actions.push(("retry", "Try again".to_owned(), sign_in_tab.is_none(), SheetAct::Selector(SelectorAct::RetryModels)));
            }
            (list_failed(t, title, detail.as_deref(), actions, sel.disabled, hooks), 0)
        }
        PanelView::Loading { title } => (list_loading(t, title), 0),
        PanelView::More { .. } => (col(), 0),
    }
}

/// `PhoneListLoading` (Paper "2.6i"): a status line and four skeleton rows that keep the list's
/// height.
fn list_loading(t: &Tokens, title: &str) -> El {
    let c = &t.colors;
    let line = row()
        .role("status")
        .label(title.to_owned())
        .h(28.0)
        .px(4.0)
        .pb(4.0)
        .gap(8.0)
        .items_end()
        .child(Spinner::new().size(14.0).decorative().build(c.muted_foreground, false))
        .child(text(title.to_owned()).font(TEXT_TOUCH).color(c.muted_foreground));
    let rows = (0..4)
        .map(|n| {
            let (a, b) = if n % 2 == 1 { (80.0, 160.0) } else { (112.0, 192.0) };
            row()
                .a11y_hidden()
                .w_full()
                .h(60.0)
                .pl(14.0)
                .gap(12.0)
                .items_center()
                .child(skeleton(t).size(18.0, 18.0).radius(4.0))
                .child(col().gap(8.0).child(skeleton(t).size(a, 12.0).radius(4.0)).child(skeleton(t).size(b, 10.0).radius(4.0)))
        })
        .collect();
    col().w_full().child(line).child(group(t, None, rows))
}

/// `PhoneListFailed` (Paper "2.6i·2"): a centred title and reason, then the ways on; the one
/// that moves on is raised.
fn list_failed<S: 'static>(
    t: &Tokens,
    title: &str,
    detail: Option<&str>,
    actions: Vec<(&'static str, String, bool, SheetAct)>,
    disabled: bool,
    hooks: &SheetHooks<S>,
) -> El {
    let c = &t.colors;
    let mut out = col()
        .role("alert")
        .items_center()
        .gap(4.0)
        .px(16.0)
        .pt(24.0)
        .pb(16.0)
        .child(text(title.to_owned()).font(TEXT_TOUCH).color(c.foreground).align(rune::Align::Center).wrap());
    if let Some(d) = detail.filter(|d| !d.is_empty()) {
        out = out.child(text(d.to_owned()).font(TEXT_TOUCH).color(c.muted_foreground).align(rune::Align::Center).wrap());
    }
    if !actions.is_empty() {
        let mut bar = row().w_full().mt(12.0).gap(8.0).flex_wrap().items_center().justify_center();
        for (key, label, raised, act) in actions {
            // The raised action is the outlined button, the other a ghost (`Button` touch size).
            let variant = if raised { ButtonVariant::Outline } else { ButtonVariant::Ghost };
            let mut b = Button::new(label).variant(variant).size(ButtonSize::Touch).disabled(disabled).build(t).key(format!("{KEY}-failed-{key}"));
            if !disabled {
                b = b.on_press(send(hooks, act));
            }
            bar = bar.child(b);
        }
        out = out.child(bar);
    }
    sheet_card(t, out)
}

fn starred(spec: &SheetSpec<'_>, config_id: &str, model_id: &str, options: Option<BTreeMap<String, String>>) -> bool {
    spec.selector.starred_ids.contains(&favorite_id(&favorite_key(config_id.to_owned(), model_id.to_owned(), options)))
}

/// The model rows of one agent (`modelRows`), each with the agent's icon and a star. `show_agent`
/// is for rows of more than one agent: their labels name it.
#[allow(clippy::too_many_arguments)]
fn model_rows<S: 'static>(
    t: &'static Tokens,
    spec: &SheetSpec<'_>,
    hooks: &SheetHooks<S>,
    config_id: Option<&str>,
    models: &[CatalogModel],
    selected: Option<&str>,
    show_agent: bool,
    fav: Option<&FavoriteHit>,
) -> Vec<El> {
    let c = &t.colors;
    let sel = &spec.selector;
    let p = &sel.projection;
    let tab = tab_of(&p.all_tabs, config_id);
    models
        .iter()
        .map(|model| {
            let key = match fav {
                Some(fav) => format!("{KEY}-fav-{}", favorite_id(&fav.favorite)),
                None if show_agent && config_id != p.effective_id.as_deref() => {
                    format!("{KEY}-model-{}-{}", config_id.unwrap_or_default(), model.value)
                }
                None => format!("{KEY}-model-{}", model.value),
            };
            let title = match fav {
                Some(fav) => favorite_row_name(&fav.model.name, fav.label.as_deref()),
                None => model.name.trim().to_owned(),
            };
            let agent_name = (show_agent && config_id != p.effective_id.as_deref()).then(|| tab.map(|t| t.name.clone())).flatten();
            let mut r = Row::new(t, key.clone(), title.clone());
            if let Some(agent) = agent_name {
                r.label = format!("{title}, {agent}");
            }
            r.subtitle = model.description.clone();
            r.icon = tab.map(|tab| (spec.glyph)(tab, 16.0));
            r.accessory = Accessory::Check(selected == Some(model.value.as_str()));
            r.disabled = sel.disabled;
            let (fav_config, fav_model, fav_options) = match fav {
                Some(fav) => (fav.favorite.config_id.clone(), fav.favorite.model_id.clone(), fav.favorite.options.clone()),
                None => (config_id.unwrap_or_default().to_owned(), model.value.clone(), None),
            };
            let pick = SheetAct::Selector(SelectorAct::PickModel {
                config_id: config_id.map(str::to_owned),
                model_id: model.value.clone(),
                values: fav.and_then(|f| f.favorite.options.clone()),
            });
            let aside = (!fav_config.is_empty()).then(|| {
                let on = starred(spec, &fav_config, &fav_model, fav_options.clone());
                let toggle = SheetAct::Selector(SelectorAct::ToggleFavorite {
                    config_id: fav_config.clone(),
                    model_id: fav_model.clone(),
                    options: fav_options.clone(),
                    in_favorites: fav.is_some(),
                });
                let mut star = row()
                    .key(format!("{key}-star"))
                    .role("button")
                    .label(if on { "Remove from favorites" } else { "Add to favorites" })
                    .checked(on)
                    .disabled(sel.disabled)
                    .w(44.0)
                    .self_stretch()
                    .center()
                    .child(icon(&i::STAR, 16.0).color(if on { c.foreground } else { c.muted_foreground.alpha(0.6) }));
                if !sel.disabled {
                    star = star.on_press(send(hooks, toggle));
                }
                star
            });
            r.build(t, Some(send(hooks, pick)), aside)
        })
        .collect()
}

/// A search hit on an agent: its models, or its setup when it is not set up.
fn agent_row<S: 'static>(t: &'static Tokens, spec: &SheetSpec<'_>, hooks: &SheetHooks<S>, tab: &AgentTab) -> El {
    let c = &t.colors;
    let sel = &spec.selector;
    let mut r = Row::new(t, format!("{KEY}-agent-{}", tab.config_id), tab.name.clone());
    r.icon = Some((spec.glyph)(tab, 18.0));
    r.value = sel.badges.get(&tab.config_id).map(|b| value_text(b.clone(), c.muted_foreground));
    r.disabled = sel.disabled;
    let act = if sel.not_set_up.contains(&tab.config_id) {
        SheetAct::Push(SheetRoute::Setup(tab.config_id.clone()))
    } else {
        SheetAct::Selector(SelectorAct::SelectTab(tab.config_id.clone()))
    };
    r.build(t, Some(send(hooks, act)), None)
}

/// What a provider row does (`agentGroup`).
fn group_of(spec: &SheetSpec<'_>, tab: &AgentTab) -> AgentGroup {
    if !is_installed_tab(tab) {
        AgentGroup::Install
    } else if spec.selector.not_set_up.contains(&tab.config_id) {
        AgentGroup::Setup
    } else {
        AgentGroup::Ready
    }
}

/// `ProviderList`: every agent grouped by what a tap does, with its own search.
fn providers_view<S: 'static>(t: &'static Tokens, spec: &SheetSpec<'_>, hooks: &SheetHooks<S>) -> Vec<El> {
    let c = &t.colors;
    let p = &spec.selector.projection;
    let on = hooks.act.clone();
    let mut out = vec![search_field(
        t,
        &format!("{KEY}-provider-search"),
        spec.provider_edit,
        "Search providers…",
        "Search providers",
        hooks.provider_edit.clone(),
        move |s: &mut S, tx: &mut Tx| on(s, SheetAct::ProviderSearch, tx),
    )];
    let needle = spec.provider_edit.text.trim().to_lowercase();
    let shown: Vec<AgentTab> = p.all_tabs.iter().filter(|tab| needle.is_empty() || tab.name.to_lowercase().contains(&needle)).cloned().collect();
    if shown.is_empty() {
        out.push(message(t, "No providers match.", Some("Try another name.")));
    }
    for g in group_agent_tabs(&shown, |tab| group_of(spec, tab)) {
        let rows = g
            .tabs
            .iter()
            .map(|tab| {
                let mut r = Row::new(t, format!("{KEY}-provider-{}", tab.config_id), tab.name.clone());
                r.icon = Some((spec.glyph)(tab, 18.0));
                r.value = spec.selector.badges.get(&tab.config_id).map(|b| value_text(b.clone(), c.muted_foreground));
                r.disabled = spec.selector.disabled;
                if g.group == AgentGroup::Ready {
                    r.subtitle = spec.model_counts.get(&tab.config_id).map(|n| format!("{n} {}", if *n == 1 { "model" } else { "models" }));
                    r.accessory = Accessory::Check(agent_tab_selected(tab, p.view_id.as_deref()));
                } else {
                    r.accessory = Accessory::Chevron;
                }
                r.build(t, Some(send(hooks, SheetAct::PickProvider(tab.config_id.clone()))), None)
            })
            .collect();
        out.push(group(t, Some(g.label.clone()), rows));
    }
    out
}

/// `OptionsCard`: a toggle per on/off option, a row per choice option opening its choices.
fn options_card<S: 'static>(t: &'static Tokens, spec: &SheetSpec<'_>, hooks: &SheetHooks<S>) -> Vec<El> {
    let c = &t.colors;
    let disabled = spec.selector.disabled;
    options_of(spec)
        .into_iter()
        .map(|option| match option {
            ChoiceSection::Toggle { id, option_id, label, checked } => {
                let toggle = SheetAct::Selector(SelectorAct::ToggleOption { option_id, checked: !checked });
                let mut r = Row::new(t, format!("{KEY}-option-{id}"), label.clone());
                r.value = Some(Switch::new(checked).size(SwitchSize::Ios).disabled(disabled).decorative().build(t));
                r.disabled = disabled;
                r.build(t, Some(send(hooks, toggle)), None).checked(checked)
            }
            ChoiceSection::Radio { id, label, value, choices, .. } => {
                let current = choices.iter().find(|ch| Some(&ch.value) == value.as_ref());
                let mut r = Row::new(t, format!("{KEY}-option-{id}"), label.clone());
                if let Some(current) = current {
                    let is_mode = id == "mode";
                    let words = if is_mode { chip_label(&current.value, &current.name) } else { current.name.clone() };
                    let ink = if is_mode && mode_kind(&current.value).0 == Risk::Danger { c.warning } else { c.muted_foreground };
                    r.value = Some(value_text(words.clone(), ink).truncate().min_w(0.0));
                    r.label = format!("{label}, {words}");
                }
                r.accessory = Accessory::Chevron;
                r.disabled = disabled;
                r.build(t, Some(send(hooks, SheetAct::Push(SheetRoute::Option(id)))), None)
            }
        })
        .collect()
}

/// `ChoiceList`: an option's choices with a check on the current one; a pick goes back.
fn choice_list<S: 'static>(t: &'static Tokens, spec: &SheetSpec<'_>, option: &ChoiceSection, hooks: &SheetHooks<S>) -> El {
    let c = &t.colors;
    let ChoiceSection::Radio { id, option_id, label, value, choices } = option else { return col() };
    let is_mode = id == "mode";
    let rows = choices
        .iter()
        .map(|choice| {
            let mut r = Row::new(t, format!("{KEY}-choice-{id}-{}", choice.value), choice.name.clone());
            r.subtitle = choice.description.clone();
            if is_mode {
                let (risk, glyph) = mode_kind(&choice.value);
                r.icon = Some(icon(glyph, 16.0).color(if risk == Risk::Danger { c.warning } else { c.muted_foreground }).a11y_hidden());
            }
            r.accessory = Accessory::Check(value.as_ref() == Some(&choice.value));
            r.disabled = spec.selector.disabled || choice.unavailable;
            let pick = (value.as_ref() != Some(&choice.value)).then(|| {
                if is_mode {
                    SheetAct::PickMode(choice.value.clone())
                } else {
                    SheetAct::Selector(SelectorAct::SetOption { option_id: option_id.clone(), value: choice.value.clone() })
                }
            });
            let on = hooks.act.clone();
            r.build(
                t,
                Some(move |s: &mut S, tx: &mut Tx| {
                    if let Some(pick) = pick.clone() {
                        on(s, pick, tx);
                    }
                    on(s, SheetAct::Pop, tx);
                }),
                None,
            )
            .role("radio")
        })
        .collect();
    col().role("radiogroup").label(label.clone()).w_full().child(group(t, None, rows))
}
