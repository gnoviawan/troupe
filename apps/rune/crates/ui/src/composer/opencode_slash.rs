//! The `/` menu's option rows for OpenCode: one `/models` row in place of every model, and the
//! agents as mode rows, so a pick takes the mode chip's path.

use std::collections::BTreeMap;

use model::selector as sel;
use serde_json::Value;
use troupe_fuzzy::command_score;

use super::menu::{self, Item, Row, Section};
use super::opencode_modes;

/// The config id of the `/models` row. It is no option of the agent.
pub const MODELS: &str = "\0models";

fn text<'a>(value: &'a Value, key: &str) -> Option<&'a str> {
    value.get(key).and_then(Value::as_str)
}

fn score(filter: &str, names: &[&str], detail: &str) -> Option<f64> {
    if filter.is_empty() {
        return Some(0.0);
    }
    let best = names.iter().map(|n| command_score(n, filter, &[])).fold(0.0, f64::max);
    if best > 0.0 {
        return Some(best);
    }
    detail.to_lowercase().contains(&filter.to_lowercase()).then_some(0.0)
}

fn section(heading: &str, mut rows: Vec<(f64, Item)>) -> Option<Section> {
    rows.sort_by(|a, b| b.0.total_cmp(&a.0));
    let rank = rows.first()?.0;
    Some(Section { heading: Some(heading.to_owned()), notice: None, items: rows.into_iter().map(|(_, item)| item).collect(), rank })
}

/// Whether `row` opens the model picker.
#[must_use]
pub fn opens_models(row: &Row) -> bool {
    matches!(row, Row::Config { config_id, .. } if config_id == MODELS)
}

/// Whether a whole draft is the `/models` command.
#[must_use]
pub fn is_models_command(draft: &str) -> bool {
    super::js_trim(draft).eq_ignore_ascii_case("/models")
}

fn is_mode(option: &Value) -> bool {
    text(option, "category") == Some(sel::MODE_CATEGORY) || text(option, "id") == Some(model::acp::opencode_controls::MODE)
}

/// [`menu::option_sections`] for OpenCode. `modes` is what the mode chip shows; `model` the
/// name of the model in use, when the agent lists models.
#[must_use]
pub fn option_sections(options: &[Value], live: &BTreeMap<String, String>, modes: Option<&Value>, model: Option<&str>, filter: &str) -> Vec<Section> {
    let filter = super::js_trim(filter);
    let mut out = Vec::new();
    if let Some(model) = model {
        let about = if model.is_empty() { "Choose a model".to_owned() } else { format!("Choose a model. Now: {model}") };
        let row = score(filter, &["models", "model"], "").map(|rank| {
            (rank, Item { label: "/models".to_owned(), description: Some(about), row: Row::Config { config_id: MODELS.to_owned(), value_id: String::new(), selected: false } })
        });
        out.extend(section("Model", row.into_iter().collect()));
    }
    let listed = modes.and_then(|m| m.get("availableModes")).and_then(Value::as_array).filter(|m| !m.is_empty());
    let rest: Vec<Value> = options
        .iter()
        .filter(|o| text(o, "category") != Some(sel::MODEL_CATEGORY) && !(listed.is_some() && is_mode(o)))
        .cloned()
        .collect();
    if !rest.is_empty() {
        out.extend(menu::option_sections(&rest, live, None, filter));
    }
    if let Some(listed) = listed {
        let current = modes.and_then(|m| text(m, "currentModeId"));
        let rows = listed
            .iter()
            .filter_map(|m| {
                let id = text(m, "id")?;
                let label = opencode_modes::name(id, text(m, "name").unwrap_or(id));
                let description = opencode_modes::description(id, text(m, "description"));
                let rank = score(filter, &[&label, "agent", "mode"], description.as_deref().unwrap_or(""))?;
                Some((rank, Item { label, description, row: Row::Mode { mode_id: id.to_owned(), selected: current == Some(id) } }))
            })
            .collect();
        out.extend(section(opencode_modes::HEADING, rows));
    }
    out
}

#[cfg(test)]
#[path = "opencode_slash_tests.rs"]
mod tests;
