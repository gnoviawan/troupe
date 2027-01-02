//! OpenCode's model list in the selector. OpenCode names a model `provider/model` and shows it
//! as `Provider / Model`. The list groups by provider id, puts recent models first, and finds a
//! model by each word of a search.

use std::collections::BTreeMap;

use serde_json::{Value, json};

use super::aliases::same_config;
use super::catalog::{CatalogModel, catalog_models};
use super::list::{ListInputs, ListModel, ListRow, ListSection, list_sections};
use super::panel::{ModelHit, PanelInputs, PanelProjection, PanelView};

/// Where a config's saved picks keep its recent models, newest first.
pub const RECENT_KEY: &str = "recentModels";
const RECENT_CAP: usize = 5;
/// A list shorter than this needs no recent section.
const RECENT_FROM: usize = 10;
const PREFIX: &str = "opencode:";

/// What [`project`] asks about an agent config.
pub struct Source<'a> {
    pub is_opencode: &'a dyn Fn(&str) -> bool,
    pub recent: &'a dyn Fn(&str) -> Vec<String>,
}

/// Whether the list holds OpenCode's models, which can be many: it draws only the rows in sight.
#[must_use]
pub fn virtualized(p: &PanelProjection) -> bool {
    p.list.iter().any(|s| s.key.starts_with(PREFIX))
}

/// The recent models of a saved record. A record from before they were kept has its last pick.
#[must_use]
pub fn recent_of(saved: &Value) -> Vec<String> {
    match saved.get(RECENT_KEY).and_then(Value::as_array) {
        Some(list) => list.iter().filter_map(Value::as_str).map(str::to_owned).take(RECENT_CAP).collect(),
        None => saved.get("modelId").and_then(Value::as_str).filter(|m| !m.is_empty()).map(str::to_owned).into_iter().collect(),
    }
}

/// `patch` for `saved`, with the model it picks first among the recent ones.
#[must_use]
pub fn with_recent(saved: &Value, mut patch: Value) -> Value {
    let Some(model) = patch.get("modelId").and_then(Value::as_str).filter(|m| !m.is_empty()).map(str::to_owned) else {
        return patch;
    };
    let mut recent = recent_of(saved);
    recent.retain(|m| *m != model);
    recent.insert(0, model);
    recent.truncate(RECENT_CAP);
    patch[RECENT_KEY] = json!(recent);
    patch
}

fn provider(model: &CatalogModel) -> &str {
    model.value.split_once('/').map_or("", |(provider, _)| provider)
}

/// The provider's name and the model's own.
fn split(model: &CatalogModel) -> (&str, &str) {
    let name = crate::js_trim(&model.name);
    match name.split_once(" / ") {
        Some((provider, own)) if !provider.trim().is_empty() && !own.trim().is_empty() => (provider.trim(), own.trim()),
        _ => ("", name),
    }
}

/// The model's name without its provider's.
#[must_use]
pub fn short_name(name: &str) -> &str {
    match name.split_once(" / ") {
        Some((provider, own)) if !provider.trim().is_empty() && !own.trim().is_empty() => own.trim(),
        _ => name,
    }
}

fn words(query: &str) -> Vec<String> {
    query.split_whitespace().map(str::to_lowercase).collect()
}

/// How well `model` fits every word; lower is better. `None` when a word is missing.
fn score(model: &CatalogModel, words: &[String]) -> Option<usize> {
    let own = split(model).1.to_lowercase();
    let hay = format!("{} {} {}", model.name, model.value, model.description.as_deref().unwrap_or_default()).to_lowercase();
    let mut total = 0;
    for word in words {
        if !hay.contains(word.as_str()) {
            return None;
        }
        let starts = own.split(|c: char| !c.is_alphanumeric() && c != '.').any(|part| part.starts_with(word.as_str()));
        total += if starts { 0 } else if own.contains(word.as_str()) { 1 } else { 2 };
    }
    Some(total)
}

/// Whether `model` matches each word of `query`.
#[must_use]
pub fn matches(model: &CatalogModel, query: &str) -> bool {
    score(model, &words(query)).is_some()
}

/// The models that match, recent ones first, then the best fit.
fn search(models: Vec<CatalogModel>, query: &str, recent: &[String]) -> Vec<CatalogModel> {
    let words = words(query);
    let mut hits: Vec<(usize, usize, CatalogModel)> = models
        .into_iter()
        .filter_map(|m| Some((recent.iter().position(|r| *r == m.value).unwrap_or(usize::MAX), score(&m, &words)?, m)))
        .collect();
    hits.sort_by_key(|(recent, score, _)| (*recent, *score));
    hits.into_iter().map(|(.., m)| m).collect()
}

fn row(config_id: &str, model: CatalogModel, active: Option<&str>) -> ListRow {
    let active = active == Some(model.value.as_str());
    ListRow::Model(Box::new(ListModel { config_id: Some(config_id.to_owned()), model, favorite: None, active }))
}

/// Recent models, then one section per provider in OpenCode's order. A recent model is listed
/// once, so each model has one row.
fn sections(config_id: &str, models: &[CatalogModel], active: Option<&str>, recent: &[String], folds: &BTreeMap<String, bool>) -> Vec<ListSection> {
    let mut out = Vec::new();
    let recent: Vec<&CatalogModel> = if models.len() < RECENT_FROM {
        Vec::new()
    } else {
        recent.iter().filter_map(|id| models.iter().find(|m| m.value == *id)).collect()
    };
    if !recent.is_empty() {
        out.push(ListSection {
            key: format!("{PREFIX}{config_id}:recent"),
            label: Some("Recent".to_owned()),
            config_id: None,
            open: None,
            rows: recent.iter().map(|m| row(config_id, (*m).clone(), active)).collect(),
        });
    }
    let mut groups: Vec<(&str, &str, Vec<&CatalogModel>)> = Vec::new();
    for model in models.iter().filter(|m| !recent.iter().any(|r| r.value == m.value)) {
        let id = provider(model);
        match groups.iter_mut().find(|(known, ..)| *known == id) {
            Some((_, _, members)) => members.push(model),
            None => groups.push((id, split(model).0, vec![model])),
        }
    }
    let labels: Vec<String> = groups
        .iter()
        .map(|(id, name, _)| {
            let shared = groups.iter().filter(|(_, other, _)| other == name).count() > 1;
            match *name {
                "" if id.is_empty() => "Other".to_owned(),
                "" => (*id).to_owned(),
                name if shared => format!("{name} ({id})"),
                name => name.to_owned(),
            }
        })
        .collect();
    for ((id, _, members), label) in groups.into_iter().zip(labels) {
        let key = format!("{PREFIX}{config_id}:provider:{id}");
        let rows = members
            .into_iter()
            .map(|m| {
                let mut shown = m.clone();
                shown.name = split(m).1.to_owned();
                row(config_id, shown, active)
            })
            .collect();
        out.push(ListSection { open: Some(folds.get(&key).copied().unwrap_or(true)), key, label: Some(label), config_id: None, rows });
    }
    out
}

/// `p`, projected from `inp`, with OpenCode's models listed and searched its way.
#[must_use]
pub fn project(mut p: PanelProjection, inp: &PanelInputs<'_>, source: &Source<'_>) -> PanelProjection {
    let ours = |id: Option<&str>| id.filter(|id| (source.is_opencode)(id)).map(str::to_owned);
    let confirm = inp.ui.confirm.as_ref().map(|(_, pick)| pick.model_id.as_str());
    let listed = match &p.view {
        PanelView::Effective { catalog: Some(catalog), .. } => ours(p.effective_id.as_deref()).map(|id| (id, catalog, inp.model_value)),
        PanelView::Current { catalog: Some(catalog) } => ours(p.view_id.as_deref()).map(|id| (id, catalog, None)),
        PanelView::Other { catalog, .. } => ours(p.view_id.as_deref()).map(|id| (id, catalog, confirm)),
        _ => None,
    };
    if let Some((id, catalog, active)) = listed {
        let list = sections(&id, &catalog.options, active, &(source.recent)(&id), &inp.ui.folds);
        p.list = list;
    } else if let PanelView::Search { own, others, agents, count } = &mut p.view {
        let query = inp.ui.query.as_str();
        let mine = ours(p.effective_id.as_deref());
        let theirs: Vec<String> = p
            .all_tabs
            .iter()
            .filter(|t| !same_config(Some(&t.config_id), p.effective_id.as_deref()) && (source.is_opencode)(&t.config_id))
            .map(|t| t.config_id.clone())
            .collect();
        if mine.is_none() && theirs.is_empty() {
            return p;
        }
        if let Some(id) = &mine {
            *own = search(inp.model_option.map(catalog_models).unwrap_or_default(), query, &(source.recent)(id));
        }
        if !theirs.is_empty() {
            let mut kept = std::mem::take(others);
            let mut done = Vec::new();
            for tab in &p.all_tabs {
                let id = &tab.config_id;
                if theirs.contains(id) {
                    if done.contains(&id) {
                        continue;
                    }
                    done.push(id);
                    if let Some(catalog) = (inp.known_catalog)(id) {
                        let hits = search(catalog.options, query, &(source.recent)(id));
                        others.extend(hits.into_iter().map(|model| ModelHit { config_id: id.clone(), model }));
                    }
                } else {
                    let (now, rest) = kept.into_iter().partition(|hit| hit.config_id == *id);
                    others.extend(now);
                    kept = rest;
                }
            }
            others.extend(kept);
        }
        *count = own.len() + others.len() + agents.len();
        p.list = list_sections(
            &p.view,
            &ListInputs {
                effective_id: p.effective_id.as_deref(),
                view_id: p.view_id.as_deref(),
                model_value: inp.model_value,
                confirm_model: confirm,
                all_tabs: &p.all_tabs,
                folds: &inp.ui.folds,
                late: &inp.ui.late,
            },
        );
        for section in &mut p.list {
            if section.config_id.is_some() && (section.config_id == mine || section.config_id.as_ref().is_some_and(|id| theirs.contains(id))) {
                section.key = format!("{PREFIX}{}", section.key);
            }
        }
    } else {
        return p;
    }
    let rows: usize = p.list.iter().map(|s| s.shown().len()).sum();
    p.highlight = inp.ui.highlight.or(p.searching.then_some(0)).map(|at| at.min(rows.saturating_sub(1)));
    p
}

#[cfg(test)]
#[path = "opencode_tests.rs"]
mod tests;
