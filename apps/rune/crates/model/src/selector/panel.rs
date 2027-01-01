//! Pure panel state machine (`use-selector-panel-state.ts`, `provider-setup.ts`):
//! viewed agent, search results, favorites projection, busy confirmation,
//! escape stack, and per-agent setup phases.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::aliases::same_config;
use super::catalog::{CatalogModel, CatalogSource, ModelCatalog, catalog_models};
use super::list::{ListInputs, ListModel, ListRow, ListSection, Unlisted, Usual, list_sections};
use super::favorites::{
    FavoriteKey, FavoriteModel, favorite_key, resolve_favorites, snapshot_matches,
};
use super::tabs::{
    AgentGroup, AgentStatus, AgentTab, AgentTabGroup, AgentTabSource, FAVORITES_VIEW,
    MORE_AGENTS_VIEW, StoredConfig, SupportedEntry, TabSplit, agent_group, agent_tab_selected,
    agent_tab_view_id, group_agent_tabs, is_installed_tab, model_matches, rail_agent_tabs,
    status_badge,
};

/// A model picked on another agent's tab (`SwitchModelPick`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SwitchModelPick {
    pub model_id: String,
    pub model_config_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub values: Option<BTreeMap<String, String>>,
}

/// Saving the agent's config during in-picker setup (`SaveState` in `provider-setup.ts`).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum SaveState {
    #[default]
    Idle,
    Saving,
    Failed {
        message: String,
    },
}

/// Classified prepare error (`PrepareChatError`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PrepareError {
    pub category: String,
    pub label: String,
    pub detail: String,
}

impl PrepareError {
    #[must_use]
    pub fn from_value(v: &Value) -> Option<Self> {
        let obj = v.as_object()?;
        Some(Self {
            category: obj
                .get("category")
                .and_then(Value::as_str)
                .unwrap_or("unknown")
                .to_owned(),
            label: obj
                .get("label")
                .and_then(Value::as_str)
                .unwrap_or("Failed to start")
                .to_owned(),
            detail: obj
                .get("detail")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_owned(),
        })
    }

    #[must_use]
    pub fn is_auth(&self) -> bool {
        matches!(self.category.as_str(), "auth" | "multi-auth")
    }
}

/// Where an agent's in-picker setup stands (`SetupPhase` in `provider-setup.ts`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum SetupPhase {
    Confirm,
    Saving,
    Starting,
    SignIn { error: PrepareError },
    Failed { title: String, detail: String },
    Ready,
}

/// `setupPhase` in `provider-setup.ts`.
#[must_use]
pub fn setup_phase(
    stored: bool,
    save: &SaveState,
    models_known: bool,
    prepare_error: Option<&PrepareError>,
) -> SetupPhase {
    match save {
        SaveState::Saving => return SetupPhase::Saving,
        SaveState::Failed { message } => {
            return SetupPhase::Failed {
                title: "Setup failed".to_owned(),
                detail: message.clone(),
            };
        }
        SaveState::Idle => {}
    }
    if !stored {
        return SetupPhase::Confirm;
    }
    if models_known {
        return SetupPhase::Ready;
    }
    if let Some(err) = prepare_error {
        if err.is_auth() {
            return SetupPhase::SignIn { error: err.clone() };
        }
        return SetupPhase::Failed {
            title: err.label.clone(),
            detail: err.detail.clone(),
        };
    }
    SetupPhase::Starting
}

/// A search hit from another agent (`ModelHit`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelHit {
    pub config_id: String,
    pub model: CatalogModel,
}

/// A row of Favorites (`FavoriteHit`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FavoriteHit {
    pub config_id: String,
    pub catalog: Option<ModelCatalog>,
    pub model: CatalogModel,
    pub favorite: FavoriteKey,
    pub label: Option<String>,
    pub active: bool,
}

/// Status of the composer agent's own model list (`SelectorModelStatus`).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelStatus {
    pub loading: bool,
    pub error: Option<PrepareError>,
    pub stale: bool,
    pub can_sign_in: bool,
    pub sign_in_label: Option<String>,
    pub can_retry: bool,
}

/// What the panel's list shows (`PanelView` in `use-selector-panel-state.ts`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum PanelView {
    Search {
        own: Vec<CatalogModel>,
        others: Vec<ModelHit>,
        agents: Vec<AgentTab>,
        count: usize,
    },
    /// The starred models of every agent.
    Favorites {
        favorites: Vec<FavoriteHit>,
    },
    /// The agents that can be added: to set up, then to install.
    More {
        groups: Vec<AgentTabGroup>,
    },
    Install {
        tab: Box<AgentTab>,
        entry: Box<SupportedEntry>,
        installing: bool,
        install_blocked: bool,
        can_install: bool,
    },
    Effective {
        catalog: Option<ModelCatalog>,
        stale: Option<ModelStatus>,
    },
    Current {
        catalog: Option<ModelCatalog>,
    },
    Other {
        catalog: ModelCatalog,
        confirming: bool,
    },
    Error {
        title: String,
        detail: Option<String>,
        status: Option<ModelStatus>,
        can_retry: bool,
        sign_in_tab: Option<Box<AgentTab>>,
    },
    Loading {
        title: String,
    },
    /// Nobody knows the agent's models and nothing reads them ([`Usual::unlisted`]).
    Unlisted(Unlisted),
}

/// Mutable state owned by one open selector panel instance.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PanelUiState {
    pub query: String,
    pub view: Option<String>,
    pub confirm: Option<(String, SwitchModelPick)>,
    pub setup_config_id: Option<String>,
    pub setup_save: SaveState,
    /// Open flyout id in desktop V2 (`edit:<row key>` or a rest-section option id).
    pub open_flyout: Option<String>,
    /// The row the arrows moved to; none until an arrow is pressed.
    pub highlight: Option<usize>,
    /// Whether a section of the list is open, for those the user opened, folded or picked beside.
    pub folds: BTreeMap<String, bool>,
    /// The options that do not fit the strip show in the list's place.
    pub options_open: bool,
    /// The chip's right edge and the window's width as the panel opened, in whole points.
    pub pinned: Option<[i32; 2]>,
    /// The agents this panel started to list their models for a search, in that order. A search
    /// shows their matches last, so a list that arrives moves no row above it.
    pub late: Vec<String>,
}

/// Where Alt+Up and Alt+Down go in the rail.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RailStop {
    Favorites,
    Agent(String),
}

/// Result of pressing Escape inside the selector panel.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EscapeOutcome {
    ClosedFlyout,
    LeftSetup,
    LeftOptions,
    ClearedConfirm,
    ClearedQuery,
    ClosePanel,
}

impl PanelUiState {
    pub fn reset(&mut self) {
        *self = Self::default();
    }

    /// Drops what belonged to the list that was on screen.
    fn leave_list(&mut self) {
        self.confirm = None;
        self.setup_config_id = None;
        self.open_flyout = None;
        self.options_open = false;
        self.highlight = None;
    }

    pub fn set_query(&mut self, query: String) {
        self.leave_list();
        self.query = query;
    }

    /// Shows `view` in the list column, out of any search.
    pub fn show(&mut self, view: Option<String>) {
        self.leave_list();
        self.query.clear();
        self.view = view;
    }

    /// The agent whose tile was pressed, if one was.
    #[must_use]
    pub fn viewed_agent(&self) -> Option<&str> {
        self.view.as_deref().filter(|view| ![FAVORITES_VIEW, MORE_AGENTS_VIEW].contains(view))
    }

    pub fn show_favorites(&mut self) {
        self.show(Some(FAVORITES_VIEW.to_owned()));
    }

    pub fn show_more(&mut self) {
        self.show(Some(MORE_AGENTS_VIEW.to_owned()));
    }

    pub fn open_agent_view(&mut self, tab: &AgentTab, current_config_id: Option<&str>) {
        self.show(Some(agent_tab_view_id(tab, current_config_id)));
    }

    /// Leaving the setup goes back to the view it opened from.
    pub fn open_setup(&mut self, config_id: String) {
        self.leave_list();
        self.query.clear();
        self.setup_config_id = Some(config_id);
        self.setup_save = SaveState::Idle;
    }

    /// A pick was made: the list goes on to the agent the next message runs on. Favorites and a
    /// search stay, for another pick.
    pub fn follow_pick(&mut self) {
        self.confirm = None;
        if self.view.as_deref() != Some(FAVORITES_VIEW) {
            self.view = None;
        }
    }

    pub fn fold_section(&mut self, key: String, open: bool) {
        self.folds.insert(key, open);
        self.highlight = None;
    }

    /// Before a pick: the sections open now stay open, whichever model is in use after it.
    pub fn hold_sections(&mut self, projection: &PanelProjection) {
        for section in projection.list.iter().filter(|s| s.open == Some(true)) {
            self.folds.insert(section.key.clone(), true);
        }
    }

    /// Whether something else is in the list's place, so its rows are out of sight.
    #[must_use]
    pub fn list_covered(&self) -> bool {
        self.setup_config_id.is_some() || self.options_open
    }

    /// Moves the highlight one row of `projection`'s list, wrapping at the ends. The first press
    /// starts from the model in use.
    pub fn step_highlight(&mut self, projection: &PanelProjection, down: bool) {
        let count = projection.rows().count();
        if count == 0 {
            return;
        }
        let from = projection.highlight.or_else(|| projection.rows().position(|r| matches!(r, ListRow::Model(m) if m.active)));
        self.highlight = Some(match (from, down) {
            (Some(at), true) => (at + 1) % count,
            (Some(at), false) => (at + count - 1) % count,
            (None, true) => 0,
            (None, false) => count - 1,
        });
    }

    /// Escape hierarchy matching `SelectorPanelV2` + `usePanelAgentSetup` + `useSelectorPanelState`:
    /// flyout -> setup -> the strip's other options -> busy confirm -> search query -> close
    /// panel.
    pub fn on_escape(&mut self) -> EscapeOutcome {
        if self.open_flyout.take().is_some() {
            return EscapeOutcome::ClosedFlyout;
        }
        if self.setup_config_id.take().is_some() {
            self.setup_save = SaveState::Idle;
            return EscapeOutcome::LeftSetup;
        }
        if std::mem::take(&mut self.options_open) {
            return EscapeOutcome::LeftOptions;
        }
        if self.confirm.take().is_some() {
            return EscapeOutcome::ClearedConfirm;
        }
        if !self.query.is_empty() {
            self.query.clear();
            self.highlight = None;
            return EscapeOutcome::ClearedQuery;
        }
        EscapeOutcome::ClosePanel
    }
}

/// Snapshot computed from [`PanelUiState`] + current source/catalog data.
#[derive(Clone, Debug, PartialEq)]
pub struct PanelProjection {
    pub searching: bool,
    pub effective_id: Option<String>,
    pub view_id: Option<String>,
    pub view_tab: Option<AgentTab>,
    /// The rail's agents, and those behind "Add provider".
    pub tabs: TabSplit,
    pub all_tabs: Vec<AgentTab>,
    pub view: PanelView,
    /// The rows of `view`.
    pub list: Vec<ListSection>,
    /// The rail's agents a search could not look through: their models are not listed yet.
    pub unsearched: Vec<AgentTab>,
    /// The highlighted row, counted over [`Self::rows`]. A search starts on its first match.
    pub highlight: Option<usize>,
    pub effective_catalog: Option<ModelCatalog>,
}

impl PanelProjection {
    /// The rows on screen, in order.
    pub fn rows(&self) -> impl Iterator<Item = &ListRow> {
        self.list.iter().flat_map(|section| section.shown())
    }

    #[must_use]
    pub fn highlighted_row(&self) -> Option<&ListRow> {
        self.rows().nth(self.highlight?)
    }

    /// Where the row highlighted in `before` is now; none when it is gone, or there was none.
    #[must_use]
    pub fn highlight_kept(&self, before: &Self) -> Option<usize> {
        let row = before.highlighted_row()?;
        self.rows().position(|now| match (now, row) {
            (ListRow::Agent(now), ListRow::Agent(row)) => now.config_id == row.config_id,
            (ListRow::Model(now), ListRow::Model(row)) => {
                let id = |m: &ListModel| (m.config_id.clone(), m.model.value.clone(), m.favorite.as_ref().map(|f| f.favorite.clone()));
                id(now) == id(row)
            }
            _ => false,
        })
    }

    /// The row of `model_id` on the agent `config_id` (the one in use when none).
    #[must_use]
    pub fn row_of(&self, config_id: Option<&str>, model_id: &str) -> Option<usize> {
        let agent = config_id.or(self.effective_id.as_deref());
        self.rows().position(|row| matches!(row, ListRow::Model(m) if m.model.value == model_id && same_config(m.config_id.as_deref().or(self.effective_id.as_deref()), agent)))
    }

    /// The rail's stop before or after the open one, if there is one. "Add provider" is not one:
    /// it is a press away and lists nothing to pick.
    #[must_use]
    pub fn rail_step(&self, down: bool) -> Option<RailStop> {
        let on_favorites = matches!(self.view, PanelView::Favorites { .. });
        let agent = self.tabs.visible.iter().position(|t| agent_tab_selected(t, self.view_id.as_deref()));
        let at = if on_favorites { Some(0) } else { agent.map(|n| n + 1) };
        let last = self.tabs.visible.len();
        let next = match (at, down) {
            (Some(at), true) => (at < last).then_some(at + 1)?,
            (Some(at), false) => at.checked_sub(1)?,
            (None, true) => 0,
            (None, false) => last,
        };
        Some(match next.checked_sub(1) {
            None => RailStop::Favorites,
            Some(n) => RailStop::Agent(self.tabs.visible[n].config_id.clone()),
        })
    }
}

/// Inputs to [`project_panel`].
pub struct PanelInputs<'a> {
    pub ui: &'a PanelUiState,
    pub is_draft: bool,
    pub current_config_id: Option<&'a str>,
    pub armed_config_id: Option<&'a str>,
    pub blocked: bool,
    pub installing_config_id: Option<&'a str>,
    pub entries: &'a [SupportedEntry],
    pub agent_configs: &'a [StoredConfig],
    pub model_option: Option<&'a Value>,
    pub model_value: Option<&'a str>,
    pub live_catalog: Option<ModelCatalog>,
    pub live_values: &'a BTreeMap<String, String>,
    pub effective_options: &'a [Value],
    pub model_status: Option<&'a ModelStatus>,
    pub other_catalog: Option<ModelCatalog>,
    pub other_error: Option<&'a PrepareError>,
    pub favorites: &'a [FavoriteModel],
    pub update_agent_ids: &'a BTreeSet<String>,
    pub known_catalog: &'a dyn Fn(&str) -> Option<ModelCatalog>,
    pub cached_options_of: &'a dyn Fn(&str) -> Vec<Value>,
    /// Set where a pick may also be no model.
    pub usual: Option<&'a Usual>,
}

/// Pure projection of `useSelectorPanelState`.
#[must_use]
pub fn project_panel(inp: &PanelInputs<'_>) -> PanelProjection {
    let effective_id = inp
        .armed_config_id
        .or(inp.current_config_id)
        .map(str::to_owned);
    let showing_more = inp.ui.view.as_deref() == Some(MORE_AGENTS_VIEW);
    let showing_favorites = inp.ui.view.as_deref() == Some(FAVORITES_VIEW);
    let view_id = match &inp.ui.view {
        Some(_) => inp.ui.viewed_agent().map(str::to_owned),
        None => effective_id.clone(),
    };
    let searching = !crate::js_trim(&inp.ui.query).is_empty();

    let tab_source = AgentTabSource {
        current_config_id: inp.current_config_id,
        armed_config_id: inp.armed_config_id,
        view_config_id: inp.ui.setup_config_id.as_deref().or(view_id.as_deref()),
        entries: inp.entries,
        agent_configs: inp.agent_configs,
    };
    let tabs = rail_agent_tabs(&tab_source);
    let mut all_tabs = tabs.visible.clone();
    all_tabs.extend(tabs.overflow.clone());

    let tab_of = |config_id: Option<&str>| -> Option<AgentTab> {
        let cid = config_id?;
        all_tabs
            .iter()
            .find(|t| t.config_id == cid)
            .or_else(|| all_tabs.iter().find(|t| agent_tab_selected(t, Some(cid))))
            .cloned()
    };
    let group_of = |tab: &AgentTab| agent_group(tab, inp.agent_configs, inp.current_config_id);
    let view_tab = tab_of(view_id.as_deref());
    let name_of = |cid: Option<&str>| -> String {
        tab_of(cid)
            .map(|t| t.name)
            .filter(|n| !n.is_empty())
            .unwrap_or_else(|| "this agent".to_owned())
    };

    let view_kind = if same_config(view_id.as_deref(), effective_id.as_deref()) {
        "effective"
    } else if same_config(view_id.as_deref(), inp.current_config_id) {
        "current"
    } else {
        "other"
    };
    let view_entry = view_tab.as_ref().and_then(|t| t.entry.clone());

    let model_choices = inp
        .model_option
        .map(catalog_models)
        .unwrap_or_default();
    let effective_catalog = inp.model_option.map(|opt| ModelCatalog {
        id: opt
            .get("id")
            .and_then(Value::as_str)
            .unwrap_or("model")
            .to_owned(),
        source: CatalogSource::Config,
        options: model_choices.clone(),
        current_value: None,
    });

    let unlisted = inp.usual.and_then(|usual| usual.unlisted.clone());

    let install_view = |entry: SupportedEntry, tab: AgentTab, blocked: bool| -> PanelView {
        let installing = inp.installing_config_id == Some(entry.config_id.as_str());
        let other_installing = inp
            .installing_config_id
            .is_some_and(|id| id != entry.config_id);
        PanelView::Install {
            can_install: entry.installable,
            tab: Box::new(tab),
            entry: Box::new(entry),
            installing,
            install_blocked: blocked || other_installing,
        }
    };

    let view = if searching {
        let own: Vec<CatalogModel> = model_choices
            .iter()
            .filter(|m| model_matches(m, &inp.ui.query))
            .cloned()
            .collect();
        let mut others = Vec::new();
        for tab in &all_tabs {
            if same_config(Some(&tab.config_id), effective_id.as_deref()) {
                continue;
            }
            if let Some(catalog) = (inp.known_catalog)(&tab.config_id) {
                for model in catalog
                    .options
                    .into_iter()
                    .filter(|m| model_matches(m, &inp.ui.query))
                {
                    others.push(ModelHit {
                        config_id: tab.config_id.clone(),
                        model,
                    });
                }
            }
        }
        let needle = crate::js_trim(&inp.ui.query).to_lowercase();
        let agents: Vec<AgentTab> = all_tabs
            .iter()
            .filter(|t| {
                !same_config(Some(&t.config_id), effective_id.as_deref())
                    && t.name.to_lowercase().contains(&needle)
            })
            .cloned()
            .collect();
        let count = own.len() + others.len() + agents.len();
        PanelView::Search {
            own,
            others,
            agents,
            count,
        }
    } else if showing_more {
        PanelView::More {
            groups: group_agent_tabs(&tabs.overflow, group_of),
        }
    } else if showing_favorites {
        let catalog_of = |id: &str| -> Option<ModelCatalog> {
            if same_config(Some(id), effective_id.as_deref()) {
                effective_catalog.clone()
            } else {
                (inp.known_catalog)(id)
            }
        };
        let options_of = |id: &str| {
            if same_config(Some(id), effective_id.as_deref()) {
                inp.effective_options.to_vec()
            } else {
                (inp.cached_options_of)(id)
            }
        };
        let installed = |id: &str| tab_of(Some(id)).is_some_and(|t| is_installed_tab(&t));
        let favorites = resolve_favorites(inp.favorites, &catalog_of, installed, options_of)
            .into_iter()
            .map(|rf| {
                let active = same_config(Some(&rf.config_id), effective_id.as_deref())
                    && inp.model_value == Some(rf.model_id.as_str())
                    && snapshot_matches(rf.options.as_ref(), inp.live_values);
                let catalog = catalog_of(&rf.config_id);
                FavoriteHit {
                    favorite: FavoriteKey {
                        config_id: rf.config_id.clone(),
                        model_id: rf.model_id.clone(),
                        options: rf.options,
                    },
                    config_id: rf.config_id,
                    catalog,
                    model: rf.model,
                    label: rf.label,
                    active,
                }
            })
            .collect();
        PanelView::Favorites { favorites }
    } else if view_kind == "effective"
        && let (Some(entry), Some(tab)) = (
            view_entry.clone().filter(|e| e.status != AgentStatus::Ready),
            view_tab.clone(),
        )
    {
        install_view(entry, tab, false)
    } else if view_kind == "effective"
        && inp.model_option.is_none()
        && let Some(unlisted) = &unlisted
    {
        PanelView::Unlisted(unlisted.clone())
    } else if view_kind == "effective" {
        let status = inp.model_status;
        if inp.model_option.is_some()
            || !status.is_some_and(|s| s.loading || s.error.is_some())
        {
            let stale = status.filter(|s| s.stale && s.error.is_some()).cloned();
            PanelView::Effective {
                catalog: effective_catalog.clone(),
                stale,
            }
        } else if status.is_some_and(|s| s.loading) {
            PanelView::Loading {
                title: format!("Loading {} models…", name_of(effective_id.as_deref())),
            }
        } else {
            let err = status.and_then(|s| s.error.as_ref());
            PanelView::Error {
                title: err.map(|e| e.label.clone()).unwrap_or_default(),
                detail: err.map(|e| e.detail.clone()),
                status: status.cloned(),
                can_retry: false,
                sign_in_tab: None,
            }
        }
    } else if view_kind == "current" {
        PanelView::Current {
            catalog: inp.live_catalog.clone(),
        }
    } else if let (Some(entry), Some(tab)) = (
        view_entry.filter(|e| e.status != AgentStatus::Ready),
        view_tab.clone(),
    ) {
        install_view(entry, tab, inp.blocked)
    } else if let Some(catalog) = inp.other_catalog.clone() {
        let confirming = inp
            .ui
            .confirm
            .as_ref()
            .is_some_and(|(cid, _)| Some(cid.as_str()) == view_id.as_deref());
        PanelView::Other {
            catalog,
            confirming,
        }
    } else if let Some(unlisted) = unlisted {
        PanelView::Unlisted(unlisted)
    } else if let Some(err) = inp.other_error {
        let sign_in_tab = if err.is_auth() && !inp.is_draft {
            view_tab.clone().map(Box::new)
        } else {
            None
        };
        PanelView::Error {
            title: format!("Could not load {} models.", name_of(view_id.as_deref())),
            detail: Some(err.label.clone()),
            status: None,
            can_retry: true,
            sign_in_tab,
        }
    } else {
        PanelView::Loading {
            title: format!("Loading {} models…", name_of(view_id.as_deref())),
        }
    };

    let list = list_sections(
        &view,
        &ListInputs {
            effective_id: effective_id.as_deref(),
            view_id: view_id.as_deref(),
            model_value: inp.model_value,
            confirm_model: inp.ui.confirm.as_ref().map(|(_, pick)| pick.model_id.as_str()),
            all_tabs: &all_tabs,
            folds: &inp.ui.folds,
            late: &inp.ui.late,
            usual: inp.usual,
        },
    );
    // A list that lost its last rows (a favorite taken out) keeps the highlight on its last one.
    let rows: usize = list.iter().map(|section| section.shown().len()).sum();
    let highlight = inp.ui.highlight.or(searching.then_some(0)).map(|at| at.min(rows.saturating_sub(1)));
    let listed = |id: &str| {
        if same_config(Some(id), effective_id.as_deref()) {
            // An agent that answered without a list gives no model choice.
            inp.model_option.is_some() || !inp.model_status.is_some_and(|s| s.loading || s.error.is_some())
        } else {
            (inp.known_catalog)(id).is_some()
        }
    };
    let unsearched = tabs.visible.iter().filter(|t| searching && is_installed_tab(t) && !listed(&t.config_id)).cloned().collect();

    PanelProjection {
        searching,
        effective_id,
        view_id,
        view_tab,
        tabs,
        all_tabs,
        view,
        list,
        unsearched,
        highlight,
        effective_catalog,
    }
}

/// `favoriteKeyFor` helper matching `use-selector-panel-state.ts`.
#[must_use]
pub fn favorite_key_for(
    config_id: &str,
    model_id: &str,
    effective_id: Option<&str>,
    confirmed_model: Option<&str>,
    live_values: &BTreeMap<String, String>,
    saved_for_model: Option<BTreeMap<String, String>>,
) -> FavoriteKey {
    let options = if same_config(Some(config_id), effective_id) && confirmed_model == Some(model_id)
    {
        Some(live_values.clone())
    } else {
        saved_for_model
    };
    favorite_key(config_id, model_id, options)
}

/// `badgeOf` helper matching `use-selector-panel-state.ts`.
#[must_use]
pub fn badge_of(
    tab: &AgentTab,
    agent_configs: &[StoredConfig],
    current_config_id: Option<&str>,
    installing_config_id: Option<&str>,
    update_agent_ids: &BTreeSet<String>,
) -> Option<&'static str> {
    let not_set_up = agent_group(tab, agent_configs, current_config_id) == AgentGroup::Setup;
    let installing = installing_config_id == Some(tab.config_id.as_str());
    status_badge(tab.entry.as_ref(), installing, !not_set_up).or_else(|| {
        tab.entry
            .as_ref()
            .is_some_and(|e| update_agent_ids.contains(&e.id))
            .then_some("Update")
    })
}
