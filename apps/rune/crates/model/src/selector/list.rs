//! The rows of the open list, in the order they draw. The panel, the phone's sheet, the arrows
//! and Enter all read this one list, so a highlighted row is always the row Enter picks.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use super::aliases::same_config;
use super::catalog::CatalogModel;
use super::favorites::favorite_row_name;
use super::panel::{FavoriteHit, ModelHit, PanelView};
use super::tabs::AgentTab;

/// A list this long is split into families.
const GROUPED_FROM: usize = 24;
/// A family needs this many models for a heading of its own.
const FAMILY_FROM: usize = 3;
/// A family this long starts folded (Devin lists 152 "Fusion" pairs).
const FOLDED_FROM: usize = 40;

/// The key of the section in which a search lists the agents it found.
pub const PROVIDERS: &str = "search:providers";

/// A model as a row of the list.
#[derive(Clone, Debug, PartialEq)]
pub struct ListModel {
    /// The agent a pick goes to; none for the composer's own agent before it has one.
    pub config_id: Option<String>,
    pub model: CatalogModel,
    /// Set on a row of Favorites: a pick also sets the option values it was starred with.
    pub favorite: Option<FavoriteHit>,
    /// The model in use, or the one a busy chat asks about.
    pub active: bool,
}

impl ListModel {
    /// The row's name: a favorite's says its thinking level too.
    #[must_use]
    pub fn name(&self) -> String {
        match &self.favorite {
            Some(fav) => favorite_row_name(&self.model.name, fav.label.as_deref()),
            None => crate::js_trim(&self.model.name).to_owned(),
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum ListRow {
    Model(Box<ListModel>),
    Agent(AgentTab),
}

/// Rows under one heading.
#[derive(Clone, Debug, PartialEq)]
pub struct ListSection {
    pub key: String,
    /// None: the rows need no heading.
    pub label: Option<String>,
    /// The agent the heading names, for its glyph (a search groups its matches by agent).
    pub config_id: Option<String>,
    /// Whether the section is open, when its heading folds it.
    pub open: Option<bool>,
    pub rows: Vec<ListRow>,
}

impl ListSection {
    fn plain(key: &str, rows: Vec<ListRow>) -> Self {
        Self { key: key.to_owned(), label: None, config_id: None, open: None, rows }
    }

    /// The rows on screen: none while the section is folded.
    #[must_use]
    pub fn shown(&self) -> &[ListRow] {
        if self.open == Some(false) { &[] } else { &self.rows }
    }
}

/// The first row of an agent's list where a pick may also be no model: the agent then takes the
/// one it usually does. Its [`CatalogModel::value`] is empty.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Usual {
    pub name: String,
    /// No model is picked, so this row is the one in use.
    pub picked: bool,
    /// Set where nobody knows the viewed agent's models and nothing reads them.
    pub unlisted: Option<Unlisted>,
}

/// What is said under the row of [`Usual`] in place of a list.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Unlisted {
    pub words: String,
    /// The agent was asked, and asking again may help.
    pub can_retry: bool,
}

/// What [`list_sections`] reads beside the view.
pub(super) struct ListInputs<'a> {
    pub effective_id: Option<&'a str>,
    pub view_id: Option<&'a str>,
    /// The model in use on the agent the next send runs on.
    pub model_value: Option<&'a str>,
    /// The model a busy chat asks about.
    pub confirm_model: Option<&'a str>,
    pub all_tabs: &'a [AgentTab],
    /// The sections the user opened or folded.
    pub folds: &'a BTreeMap<String, bool>,
    /// The agents whose matches go last ([`super::panel::PanelUiState::late`]).
    pub late: &'a [String],
    pub usual: Option<&'a Usual>,
}

fn model_row(config_id: Option<&str>, model: &CatalogModel, active: bool) -> ListRow {
    ListRow::Model(Box::new(ListModel { config_id: config_id.map(str::to_owned), model: model.clone(), favorite: None, active }))
}

/// The leading word of a model's name: `Claude Opus 5.6` and `Claude Sonnet 5.6` are one family.
fn family(name: &str) -> &str {
    let name = name.trim_start();
    let end = name.find(|c: char| !c.is_alphabetic()).unwrap_or(name.len());
    &name[..end]
}

/// One agent's models. A long list is split by family: the models of no large family first, then
/// each family under its name, all in the agent's order.
fn catalog_sections(config_id: Option<&str>, models: &[CatalogModel], active: Option<&str>, folds: &BTreeMap<String, bool>) -> Vec<ListSection> {
    let row = |m: &CatalogModel| model_row(config_id, m, active == Some(m.value.as_str()));
    if models.len() < GROUPED_FROM {
        return vec![ListSection::plain("models", models.iter().map(row).collect())];
    }
    let mut families: Vec<(&str, Vec<&CatalogModel>)> = Vec::new();
    for model in models {
        let name = family(&model.name);
        match families.iter_mut().find(|(known, _)| *known == name) {
            Some((_, members)) => members.push(model),
            None => families.push((name, vec![model])),
        }
    }
    let large = |name: &str, members: &[&CatalogModel]| !name.is_empty() && members.len() >= FAMILY_FROM && members.len() < models.len();
    let loose = models.iter().filter(|m| {
        let name = family(&m.name);
        families.iter().any(|(known, members)| *known == name && !large(known, members))
    });
    let mut out = vec![ListSection::plain("models", loose.map(row).collect())];
    for (name, members) in families.iter().filter(|(name, members)| large(name, members)) {
        let key = format!("{}:{name}", config_id.unwrap_or_default());
        let holds_active = members.iter().any(|m| active == Some(m.value.as_str()));
        let starts_open = members.len() < FOLDED_FROM || holds_active;
        out.push(ListSection {
            open: Some(folds.get(&key).copied().unwrap_or(starts_open)),
            key,
            label: Some((*name).to_owned()),
            config_id: None,
            rows: members.iter().map(|m| row(m)).collect(),
        });
    }
    out.retain(|s| !s.rows.is_empty());
    out
}

/// Adds a search's match under its agent's heading.
fn push_match(out: &mut Vec<ListSection>, name_of: &dyn Fn(&str) -> Option<String>, config_id: Option<&str>, model: &CatalogModel, active: bool) {
    let row = model_row(config_id, model, active);
    match out.last_mut().filter(|s| s.config_id.as_deref() == config_id) {
        Some(section) => section.rows.push(row),
        None => out.push(ListSection {
            key: format!("search:{}", config_id.unwrap_or_default()),
            label: Some(config_id.and_then(name_of).unwrap_or_else(|| "Models".to_owned())),
            config_id: config_id.map(str::to_owned),
            open: None,
            rows: vec![row],
        }),
    }
}

/// The row of [`Usual`], on top of whatever `view` shows of one agent.
fn usual_section(view: &PanelView, inp: &ListInputs<'_>) -> Option<ListSection> {
    let one_agent = matches!(
        view,
        PanelView::Effective { .. } | PanelView::Current { .. } | PanelView::Other { .. } | PanelView::Error { .. } | PanelView::Loading { .. } | PanelView::Unlisted(_)
    );
    let (usual, agent) = inp.usual.filter(|_| one_agent).zip(inp.view_id)?;
    let model = CatalogModel { value: String::new(), name: usual.name.clone(), description: None };
    let active = usual.picked && same_config(Some(agent), inp.effective_id);
    Some(ListSection::plain("usual", vec![model_row(Some(agent), &model, active)]))
}

/// The sections of `view`; for a view that shows a state instead of a list, [`Usual`] at most.
pub(super) fn list_sections(view: &PanelView, inp: &ListInputs<'_>) -> Vec<ListSection> {
    usual_section(view, inp).into_iter().chain(view_sections(view, inp)).collect()
}

fn view_sections(view: &PanelView, inp: &ListInputs<'_>) -> Vec<ListSection> {
    let name_of = |id: &str| inp.all_tabs.iter().find(|t| same_config(Some(&t.config_id), Some(id))).map(|t| t.name.clone());
    match view {
        PanelView::Search { own, others, agents, .. } => {
            let mut out = Vec::new();
            for model in own {
                push_match(&mut out, &name_of, inp.effective_id, model, inp.model_value == Some(model.value.as_str()));
            }
            let late_at = |hit: &ModelHit| inp.late.iter().position(|id| *id == hit.config_id);
            let (mut late, early): (Vec<&ModelHit>, Vec<&ModelHit>) = others.iter().partition(|hit| late_at(hit).is_some());
            late.sort_by_key(|hit| late_at(hit));
            for hit in early {
                push_match(&mut out, &name_of, Some(&hit.config_id), &hit.model, false);
            }
            if !agents.is_empty() {
                let rows = agents.iter().cloned().map(ListRow::Agent).collect();
                out.push(ListSection { label: Some("Providers".to_owned()), ..ListSection::plain(PROVIDERS, rows) });
            }
            for hit in late {
                push_match(&mut out, &name_of, Some(&hit.config_id), &hit.model, false);
            }
            out
        }
        PanelView::Favorites { favorites } => {
            let rows = favorites.iter().map(|fav| {
                ListRow::Model(Box::new(ListModel {
                    config_id: Some(fav.config_id.clone()),
                    model: fav.model.clone(),
                    active: fav.active,
                    favorite: Some(fav.clone()),
                }))
            });
            vec![ListSection::plain("favorites", rows.collect())]
        }
        PanelView::More { groups } => groups
            .iter()
            .map(|g| ListSection {
                label: Some(g.label.clone()),
                ..ListSection::plain(&format!("more:{}", g.label), g.tabs.iter().cloned().map(ListRow::Agent).collect())
            })
            .collect(),
        PanelView::Effective { catalog: Some(catalog), .. } => catalog_sections(inp.effective_id, &catalog.options, inp.model_value, inp.folds),
        PanelView::Current { catalog: Some(catalog) } => catalog_sections(inp.view_id, &catalog.options, None, inp.folds),
        PanelView::Other { catalog, .. } => catalog_sections(inp.view_id, &catalog.options, inp.confirm_model, inp.folds),
        PanelView::Effective { catalog: None, .. }
        | PanelView::Current { catalog: None }
        | PanelView::Install { .. }
        | PanelView::Error { .. }
        | PanelView::Unlisted(_)
        | PanelView::Loading { .. } => Vec::new(),
    }
}

#[cfg(test)]
#[path = "list_tests.rs"]
mod tests;
