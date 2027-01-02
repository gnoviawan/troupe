//! The column beside the rail: a heading that says whose models it lists and when a pick there
//! takes effect, and under it the list, or what stands in its place (a setup, an error, the
//! accounts, the options with no room in the strip).

use model::selector::{
    FavoriteKey, ListModel, ListRow, ListSection, PROVIDERS, PanelProjection, PanelView, Unlisted, agent_tab_selected, entry_disable_reason, favorite_id,
    favorite_key, same_config,
};
use rune::{El, Tx, col, icon, row, text};
use theme::Tokens;
use theme::icons as i;

use crate::ThinBar as _;
use super::account::{account_button, account_list};
use super::rows::{ModelRow, ROW_PX, Scale, agent_glyph, agent_row, model_row, section_label, tab_icon_data};
use super::setup::setup_view;
use super::states::{Lead, install, loading, message, other_error, own_error, words};
use super::{SelectorAct, SelectorHooks, SelectorSpec};
use crate::Spinner;
use crate::base::IconActionButton;
use crate::base::button::GHOST_PRESS;
use crate::base::diff_stat_counts::tabular;

/// The column's own edge: with a row's inset, words start 14 px in.
const PAD: f32 = 4.0;

/// The key a row of the open list draws under, for the arrows to bring it into sight.
#[must_use]
pub fn row_key(key: &str, p: &PanelProjection, row: &ListRow) -> String {
    let model = match row {
        ListRow::Agent(tab) if p.searching => return format!("{key}-search-agent-{}", tab.config_id),
        ListRow::Agent(tab) => return format!("{key}-more-{}", tab.config_id),
        ListRow::Model(model) => model,
    };
    let value = &model.model.value;
    if value.is_empty() {
        return format!("{key}-usual");
    }
    match (&p.view, &model.favorite) {
        (_, Some(fav)) => format!("{key}-fav-{}", favorite_id(&fav.favorite)),
        (PanelView::Search { .. }, None) if model.config_id == p.effective_id => format!("{key}-search-own-{value}"),
        (PanelView::Search { .. }, None) => format!("{key}-search-other-{}-{value}", model.config_id.as_deref().unwrap_or_default()),
        (PanelView::Current { .. }, None) => format!("{key}-cur-{value}"),
        (PanelView::Other { .. }, None) => format!("{key}-other-{value}"),
        _ => format!("{key}-model-{value}"),
    }
}

/// `options`: what "More options" shows in the list's place, when it is open.
pub(super) fn column<S: 'static>(t: &'static Tokens, spec: &SelectorSpec<'_>, options: Option<El>, hooks: &SelectorHooks<S>) -> El {
    let key = &spec.key;
    let out = col().key(format!("{key}-selector-column")).grow(1.0).flex_basis(0.0).min_w(0.0).min_h(0.0);
    if let Some(account) = spec.account.as_ref().filter(|a| a.open) {
        return out.child(account_list(t, key, account, Scale::of(spec), hooks));
    }
    if let Some(setup) = &spec.setup {
        return out.child(scroller(format!("{key}-selector-setup")).child(setup_view(t, spec.agent_icons, key, setup, spec.disabled, Scale::of(spec), hooks)).thin_bar(t));
    }
    if let Some(options) = options {
        return out.child(options);
    }
    let Body { rows, below } = body(t, spec, hooks);
    out.child(header(t, spec, hooks)).child(scroller(format!("{key}-selector-list")).gap(1.0).children(rows).thin_bar(t)).children(below).children(super::opencode_connect::row_of(t, spec, hooks))
}

/// A list's viewport. Its caller fills it, then puts the bar on it.
pub(super) fn scroller(key: String) -> El {
    col().key(key).w_full().grow(1.0).shrink().flex_basis(0.0).min_h(0.0).px(PAD).pb(PAD).scroll(rune::ScrollSpec { stick_bottom: false })
}

fn name_of(p: &PanelProjection, config_id: Option<&str>) -> String {
    let tab = config_id.and_then(|id| p.all_tabs.iter().find(|t| agent_tab_selected(t, Some(id))));
    tab.map(|t| t.name.clone()).filter(|n| !n.is_empty()).unwrap_or_else(|| "this agent".to_owned())
}

/// What the column lists, and when a pick there takes effect.
fn heading(spec: &SelectorSpec<'_>) -> (String, Option<&'static str>) {
    let p = &spec.projection;
    // The page a teammate's picker opens from says when a pick counts.
    let next = spec.picks_for.is_none().then_some(if spec.empty_chat { "starts this chat" } else { "from your next message" });
    let when = match &p.view {
        PanelView::Search { count, .. } => return (if *count == 1 { "1 match".to_owned() } else { format!("{count} matches") }, None),
        PanelView::Favorites { .. } => return ("Favorites".to_owned(), Some(if spec.crew_words() { "from every AI" } else { "from every provider" })),
        PanelView::More { .. } => return ("Add provider".to_owned(), None),
        PanelView::Other { .. } => next,
        PanelView::Effective { .. } if spec.armed => next,
        PanelView::Current { .. } => Some("keeps this agent"),
        _ => None,
    };
    if p.view_id.is_none() {
        return ("Models".to_owned(), None);
    }
    (name_of(p, p.view_id.as_deref()), when)
}

fn header<S: 'static>(t: &'static Tokens, spec: &SelectorSpec<'_>, hooks: &SelectorHooks<S>) -> El {
    let c = &t.colors;
    let p = &spec.projection;
    let scale = Scale::of(spec);
    let (title, when) = heading(spec);
    let mut title = text(title).font(scale.heading()).color(c.foreground).single_line().truncate().shrink().min_w(0.0);
    if p.searching {
        title = title.key(format!("{}-selector-count", spec.key)).role("status").font(tabular(scale.heading()));
    }
    let when = when.map(|when| text(format!("· {when}")).key("when").font(scale.words()).color(c.muted_foreground).single_line().truncate().shrink().min_w(0.0));
    let own = !p.searching && same_config(p.view_id.as_deref(), spec.current_config_id.as_deref());
    let account = spec.shown_account().filter(|_| own).map(|a| account_button(t, &spec.key, a, spec.disabled, scale, hooks));
    row()
        .key(format!("{}-selector-heading", spec.key))
        .w_full()
        .h(if scale.touch { 44.0 } else { 32.0 })
        .pl(PAD + ROW_PX)
        .pr(PAD)
        .gap(4.0)
        .items_center()
        .child(row().grow(1.0).shrink().min_w(0.0).gap(4.0).items_center().child(title).children(when))
        .children(account)
        .children(refresh(t, spec, scale, hooks))
}

/// Reads the viewed provider's list again.
fn refresh<S: 'static>(t: &Tokens, spec: &SelectorSpec<'_>, scale: Scale, hooks: &SelectorHooks<S>) -> Option<El> {
    if !spec.can_refresh_models {
        return None;
    }
    let off = spec.disabled || spec.models_refreshing;
    let name = name_of(&spec.projection, spec.projection.view_id.as_deref());
    let mut button = IconActionButton::new(&i::REFRESH_CW, format!("Refresh {name} models")).size(scale.icon_button()).disabled(off);
    if spec.models_refreshing {
        button = button.icon_element(Spinner::new().size(14.0).decorative().build(t.colors.muted_foreground, false));
    }
    let button = button.build(t).key(format!("{}-selector-refresh", spec.key));
    let on = hooks.act.clone();
    Some(if off { button } else { button.on_press(move |s: &mut S, tx: &mut Tx| on(s, SelectorAct::RefreshModels, tx)) })
}

/// What the view shows under the heading.
#[derive(Default)]
struct Body {
    rows: Vec<El>,
    /// What stays in sight under rows that scroll.
    below: Option<El>,
}

fn body<S: 'static>(t: &'static Tokens, spec: &SelectorSpec<'_>, hooks: &SelectorHooks<S>) -> Body {
    let key = &spec.key;
    let p = &spec.projection;
    let phone = spec.phone_sheet;
    // A state stands under what can be picked all the same.
    let only = |e: El| Body { rows: rows(t, spec, hooks).into_iter().chain([e]).collect(), below: None };
    match &p.view {
        PanelView::Search { count: 0, .. } => {
            let detail = not_searched(spec).unwrap_or_else(|| "Try another name.".to_owned());
            let title = if spec.search_loading.is_empty() { format!("No models or {} match.", spec.providers()) } else { "No matches yet.".to_owned() };
            only(message(t, title, Some(&detail), Lead::None, phone))
        }
        PanelView::Search { .. } => Body {
            rows: rows(t, spec, hooks),
            below: not_searched(spec).map(|note| row().w_full().px(PAD + ROW_PX).py(8.0).child(words(note, t.colors.muted_foreground, phone))),
        },
        PanelView::Favorites { favorites } if favorites.is_empty() => {
            // A favorite is a row once its provider has listed the model.
            let (title, detail) = if spec.starred_ids.is_empty() {
                ("No favorites yet.", "Star a model to keep it here.".to_owned())
            } else {
                ("Your favorites are not available yet.", format!("They show once their {} list their models.", spec.providers()))
            };
            only(message(t, title, Some(&detail), Lead::None, phone))
        }
        PanelView::Install { tab, entry, installing, install_blocked, can_install } => {
            only(install(t, key, tab, entry_disable_reason(entry), *installing, *install_blocked, *can_install, phone, hooks))
        }
        PanelView::Effective { catalog: None, .. } if p.effective_id.is_none() => {
            let (title, detail) = if spec.crew_words() { ("No AI yet.", "Connect one to pick its models.") } else { ("No provider yet.", "Add one to pick its models.") };
            only(message(t, title, Some(detail), Lead::None, phone))
        }
        PanelView::Unlisted(Unlisted { words, can_retry: false }) => only(message(t, words.clone(), None, Lead::None, phone)),
        PanelView::Unlisted(Unlisted { words, can_retry: true }) => only(other_error(t, key, words, None, true, None, phone, hooks)),
        PanelView::Effective { catalog: None, .. } => only(message(t, if spec.crew_words() { "This AI gives no model choice." } else { "This agent gives no model choice." }, spec.capabilities.as_deref(), Lead::None, phone)),
        PanelView::Current { catalog: None } => {
            only(message(t, format!("{} gives no model choice.", name_of(p, p.view_id.as_deref())), spec.capabilities.as_deref(), Lead::None, phone))
        }
        PanelView::Error { title, detail, status: Some(status), .. } => only(own_error(t, key, title.clone(), detail.as_deref(), status, false, phone, hooks)),
        PanelView::Error { title, detail, can_retry, .. } => {
            only(other_error(t, key, title, detail.as_deref(), *can_retry, spec.other_sign_in.as_ref(), phone, hooks))
        }
        PanelView::Loading { title } => only(loading(t, title, Scale::of(spec))),
        view => {
            let stale = match view {
                PanelView::Effective { stale: Some(status), .. } => status.error.as_ref().map(|error| (status, error)),
                _ => None,
            };
            Body {
                rows: rows(t, spec, hooks),
                below: stale.map(|(status, error)| {
                    let title = format!("{}. These models are from the last session.", error.label);
                    own_error(t, key, title, Some(&error.detail), status, true, phone, hooks)
                }),
            }
        }
    }
}

/// The providers whose models a search does not show: those still listing them, and those that
/// could not.
fn not_searched(spec: &SelectorSpec<'_>) -> Option<String> {
    let who = |loading: bool| {
        let names: Vec<&str> =
            spec.projection.unsearched.iter().filter(|tab| spec.search_loading.contains(&tab.config_id) == loading).map(|tab| tab.name.as_str()).collect();
        match names.len() {
            0 => None,
            1..=3 => Some(names.join(", ")),
            many => Some(format!("{many} {}", spec.providers())),
        }
    };
    let loading = who(true).map(|who| format!("Loading models from {who}…"));
    let left = who(false).map(|who| format!("Not searched: {who}. Open {} to load its models.", spec.a_provider()));
    let notes: Vec<String> = loading.into_iter().chain(left).collect();
    (!notes.is_empty()).then(|| notes.join(" "))
}

/// The sections of the open list with their headings.
fn rows<S: 'static>(t: &'static Tokens, spec: &SelectorSpec<'_>, hooks: &SelectorHooks<S>) -> Vec<El> {
    let p = &spec.projection;
    if model::selector::opencode::virtualized(p) {
        return vec![list_virtual::rows(t, spec, hooks)];
    }
    // The arrows move the highlight, and a phone has none.
    let mut at = 0;
    let highlight = p.highlight.filter(|_| !spec.phone_sheet);
    let mut out = Vec::new();
    for section in &p.list {
        out.extend(section_heading(t, spec, section, hooks));
        for row in section.shown() {
            out.push(list_row(t, spec, row, highlight == Some(at), hooks));
            at += 1;
        }
    }
    out
}

fn list_row<S: 'static>(t: &'static Tokens, spec: &SelectorSpec<'_>, item: &ListRow, highlighted: bool, hooks: &SelectorHooks<S>) -> El {
    let key = row_key(&spec.key, &spec.projection, item);
    match item {
        ListRow::Agent(tab) => {
            let on = hooks.act.clone();
            let id = tab.config_id.clone();
            // The heading "Not set up" says it for the agents under it.
            let new = spec.not_set_up.contains(&id);
            let badge = spec.badges.get(&id).filter(|_| !new || spec.projection.searching).map(String::as_str);
            let act = if new { SelectorAct::OpenSetup(id) } else { SelectorAct::SelectTab(id) };
            agent_row(t, spec.agent_icons, key, tab, badge, highlighted, spec.disabled, Scale::of(spec), move |s: &mut S, tx: &mut Tx| on(s, act.clone(), tx))
        }
        ListRow::Model(model) => model_row(t, spec, model_args(spec, key, model, highlighted), hooks),
    }
}

fn model_args(spec: &SelectorSpec<'_>, key: String, model: &ListModel, highlighted: bool) -> ModelRow {
    let p = &spec.projection;
    let value = &model.model.value;
    let favorite = match &model.favorite {
        Some(fav) => Some(fav.favorite.clone()),
        None => model.config_id.as_ref().filter(|_| !value.is_empty()).map(|id| favorite_key(id.clone(), value.clone(), None)),
    };
    // Favorites mixes agents; a search has a heading for each.
    let mixed = model.favorite.is_some();
    let tab = model.config_id.as_deref().filter(|_| mixed || p.searching).and_then(|id| p.all_tabs.iter().find(|t| agent_tab_selected(t, Some(id))));
    let values = model.favorite.as_ref().and_then(|fav| fav.favorite.options.clone());
    ModelRow {
        key,
        name: model.name(),
        agent_name: tab.map(|tab| tab.name.clone()),
        glyph: tab.filter(|_| mixed).map(tab_icon_data),
        description: model.model.description.clone(),
        selected: model.active,
        highlighted,
        in_favorites: mixed,
        starred: mixed || favorite.as_ref().is_some_and(|fav| spec.starred_ids.contains(&favorite_id(fav))),
        favorite: favorite.map(|FavoriteKey { config_id, model_id, options }| (config_id, model_id, options)),
        pick: SelectorAct::PickModel { config_id: model.config_id.clone(), model_id: value.clone(), values },
    }
}

/// The heading of `section`: its agent's glyph in a search, and a button where it folds.
fn section_heading<S: 'static>(t: &'static Tokens, spec: &SelectorSpec<'_>, section: &ListSection, hooks: &SelectorHooks<S>) -> Option<El> {
    let c = &t.colors;
    let label = section.label.as_ref()?;
    let label = if section.key == PROVIDERS && spec.crew_words() { "AIs" } else { label.as_str() };
    let scale = Scale::of(spec);
    let heading = row().w_full().h(scale.row()).px(ROW_PX).gap(8.0).items_center();
    let Some(open) = section.open else {
        let tab = section.config_id.as_deref().and_then(|id| spec.projection.all_tabs.iter().find(|t| agent_tab_selected(t, Some(id))));
        let glyph = tab.map(|tab| agent_glyph(t, spec.agent_icons, &tab_icon_data(tab), 14.0, c.muted_foreground));
        return Some(heading.children(glyph).child(section_label(t, scale, label)));
    };
    let count = section.rows.len();
    let (on, act) = (hooks.act.clone(), SelectorAct::ToggleSection { key: section.key.clone(), open: !open });
    let mut heading = heading
        .key(format!("{}-family-{label}", spec.key))
        .role("button")
        .label(format!("{label}, {count} models"))
        .expanded(open)
        .radius(6.0)
        .hover(c.foreground.alpha(0.06))
        .press(c.foreground.alpha(GHOST_PRESS))
        .press_on_return()
        .focusable(!spec.disabled)
        .disabled(spec.disabled)
        .child(icon(if open { &i::CHEVRON_DOWN } else { &i::CHEVRON_RIGHT }, 14.0).color(c.muted_foreground).a11y_hidden())
        .child(section_label(t, scale, label))
        .child(text(count.to_string()).font(tabular(scale.words())).color(c.muted_foreground).single_line().a11y_hidden());
    if !spec.disabled {
        heading = heading.on_press(move |s: &mut S, tx: &mut Tx| on(s, act.clone(), tx));
    }
    Some(heading)
}

#[path = "list_virtual.rs"]
mod list_virtual;
