//! Pure state and logic for the composer's agent and model selector
//! (`src/renderer/components/chat/agent-model-selector/`).
//!
//! Shared by the desktop `SelectorPanelV2` (in both chat and launcher) and the
//! phone `MobileModelSheet`. Parity vectors recorded from the TypeScript
//! sources are replayed in `tests/selector.rs`.

pub mod aliases;
pub mod catalog;
pub mod entries;
pub mod external;
pub mod favorites;
pub mod list;
pub mod opencode;
pub mod options;
pub mod panel;
pub mod tabs;

#[cfg(test)]
#[path = "selector_tests.rs"]
mod tests;

use serde_json::Value;

pub use aliases::{
    REGISTRY_PREFIX, canonical_agent_display_name, canonical_agent_id, is_legacy_agent_id,
    legacy_agent_ids, registry_agent_id_from_configs, registry_config_id, same_agent_id,
    same_config,
};
pub use catalog::{
    CatalogModel, CatalogSource, ModelCatalog, PersistedCatalogs, catalog_from_persisted,
    catalog_from_session_state, catalog_models, known_catalog, model_catalog_key,
    options_from_persisted,
};
pub use favorites::{
    FAVORITES_STORAGE_KEY, FavoriteKey, FavoriteModel, FavoriteWrite, FavoritesStore,
    ResolvedFavorite, by_added_at, favorite_id, favorite_key, favorite_model_id, favorite_path,
    favorite_row_name, options_signature, parse_favorites, resolve_favorites, same_favorite,
    snapshot_effort_label, snapshot_matches,
};
pub use list::{ListModel, ListRow, ListSection, PROVIDERS, Unlisted, Usual};
pub use options::{
    ChoiceSection, ComposerOptionControls, EffortGrid, FlatConfigValue, MODE_CATEGORY,
    MODEL_CATEGORY, MODEL_CONFIG_CATEGORY, OptionChoice, PartitionedConfigOptions,
    THOUGHT_LEVEL_CATEGORY, composer_option_controls, drop_duplicate_singleton_config_options,
    edit_sections, effort_grid, extract_fast_mode_option, filter_duplicate_mode_config_options,
    flatten_config_option_values, is_binary_on_off_option, is_context_option, is_fast_mode_enabled,
    is_fast_mode_option, is_usable_config_option, live_option_values, opposite_fast_mode_value,
    partition_config_options, resolve_model_option, rest_sections, sections_label, sheet_options,
    split_context_option, split_fast_mode_option, step_effort, stored_config_value, thinking_label,
    wire_config_value,
};
pub use panel::{
    EscapeOutcome, FavoriteHit, ModelHit, ModelStatus, PanelInputs, PanelProjection, PanelUiState,
    PanelView, PrepareError, RailStop, SaveState, SetupPhase, SwitchModelPick, badge_of, favorite_key_for,
    project_panel, setup_phase,
};
pub use entries::resolve_catalog_entries;
pub use tabs::{
    AGENT_GROUPS, AgentGroup, AgentRail, AgentStatus, AgentTab, AgentTabGroup, AgentTabSource,
    FAVORITES_VIEW, MAX_VISIBLE_AGENT_TABS, MORE_AGENTS_VIEW, StoredConfig, SupportedEntry, TabSplit,
    agent_group, agent_tab_selected, agent_tab_view_id, agent_track_capacity, all_agent_tabs,
    armable_config_id, build_agent_tabs, entry_disable_reason, group_agent_tabs, is_installed_tab,
    model_matches, order_agent_tabs, rail_agent_tabs, split_agent_tabs, stable_agent_tabs, status_badge,
    tab_track_capacity,
};

/// `agentInRowName` in `selector-model.ts`.
#[must_use]
pub fn agent_in_row_name(agent_name: Option<&str>) -> bool {
    agent_name.is_some_and(|s| !s.is_empty())
}

/// `rowAccessibleName`: `<name>[ · <agent>]`.
#[must_use]
pub fn row_accessible_name(name: &str, agent_name: Option<&str>) -> String {
    let label = crate::js_trim(name);
    match agent_name.filter(|a| agent_in_row_name(Some(a))) {
        Some(agent) => format!("{label} · {agent}"),
        None => label.to_owned(),
    }
}

/// `rowTooltip`: full model name, then agent, then details.
#[must_use]
pub fn row_tooltip(name: &str, agent_name: Option<&str>, details: Option<&str>) -> String {
    let parts: Vec<&str> = [Some(crate::js_trim(name)), agent_name, details]
        .into_iter()
        .flatten()
        .filter(|s| !s.is_empty())
        .collect();
    parts.join("\n\n")
}

/// `rowTooltipDescription`: everything the row's `aria-label` does not say; `" "` when empty.
#[must_use]
pub fn row_tooltip_description(
    agent_name: Option<&str>,
    agent_in_name: bool,
    details: Option<&str>,
) -> String {
    let parts: Vec<&str> = [if agent_in_name { None } else { agent_name }, details]
        .into_iter()
        .flatten()
        .filter(|s| !s.is_empty())
        .collect();
    if parts.is_empty() {
        " ".to_owned()
    } else {
        parts.join("\n\n")
    }
}

/// `rowHasDescription`.
#[must_use]
pub fn row_has_description(description: &str) -> bool {
    !crate::js_trim(description).is_empty()
}

/// `editButtonAccessibleName`.
#[must_use]
pub fn edit_button_accessible_name(
    name: &str,
    thinking: Option<&str>,
    sections: &str,
    in_favorites: bool,
) -> String {
    let model = crate::js_trim(name);
    let where_ = if in_favorites { " in Favorites" } else { "" };
    match thinking.filter(|s| !s.is_empty()) {
        Some(level) => format!("Edit {model}{where_}, thinking {level}"),
        None => format!("Edit {sections} for {model}{where_}"),
    }
}

/// Whether the host says the agent can use no MCP servers (`capabilities._meta["troupe/noMcp"]`).
#[must_use]
pub fn no_mcp(capabilities: &Value) -> bool {
    capabilities.get("_meta").and_then(|meta| meta.get("troupe/noMcp")) == Some(&Value::Bool(true))
}

/// `capabilitySummary`: what an agent advertised at `initialize`.
#[must_use]
pub fn capability_summary(capabilities: Option<&Value>) -> Option<String> {
    let caps = capabilities.filter(|v| !v.is_null())?;
    let mut lines = Vec::new();
    if let Some(prompt) = caps.get("promptCapabilities").filter(|v| v.is_object()) {
        let mut extras = Vec::new();
        if prompt.get("image").and_then(Value::as_bool) == Some(true) {
            extras.push("Images");
        }
        if prompt.get("audio").and_then(Value::as_bool) == Some(true) {
            extras.push("Audio (cannot attach yet)");
        }
        if prompt.get("embeddedContext").and_then(Value::as_bool) == Some(true) {
            extras.push("Embedded context");
        }
        if extras.is_empty() {
            lines.push("Accepts: Text only".to_owned());
        } else {
            let mut all = vec!["Text"];
            all.extend(extras);
            lines.push(format!("Accepts: {}", all.join(" · ")));
        }
    }
    if no_mcp(caps) {
        lines.push("MCP servers: not available".to_owned());
    } else if let Some(mcp) = caps.get("mcpCapabilities").filter(|v| v.is_object()) {
        let mut extras = Vec::new();
        if mcp.get("http").and_then(Value::as_bool) == Some(true) {
            extras.push("HTTP");
        }
        if mcp.get("sse").and_then(Value::as_bool) == Some(true) {
            extras.push("SSE");
        }
        if extras.is_empty() {
            lines.push("MCP servers: stdio only".to_owned());
        } else {
            let mut all = vec!["stdio"];
            all.extend(extras);
            lines.push(format!("MCP servers: {}", all.join(" · ")));
        }
    }
    (!lines.is_empty()).then(|| lines.join("\n"))
}

/// What a screen reader hears as the arrows move while the search box has focus: `Enter picks
/// <row>` for the highlighted row, in the row's accessible name.
#[must_use]
pub fn highlight_announcement(projection: &PanelProjection) -> Option<String> {
    let name = match projection.highlighted_row()? {
        ListRow::Agent(tab) => tab.name.clone(),
        ListRow::Model(row) => {
            let other = row.config_id.as_deref().filter(|id| !same_config(Some(id), projection.effective_id.as_deref()));
            let agent = other.and_then(|id| projection.all_tabs.iter().find(|t| agent_tab_selected(t, Some(id))));
            row_accessible_name(&row.name(), agent.map(|t| t.name.as_str()))
        }
    };
    let name = crate::js_trim(&name);
    (!name.is_empty()).then(|| format!("Enter picks {name}"))
}
