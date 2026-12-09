//! Pure panel state machine (`use-selector-panel-state.ts`, `provider-setup.ts`):
//! viewed agent, search results, favorites projection, busy confirmation,
//! escape stack, and per-agent setup phases.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::aliases::same_config;
use super::catalog::{CatalogModel, CatalogSource, ModelCatalog, catalog_models};
use super::favorites::{
    FavoriteKey, FavoriteModel, favorite_key, resolve_favorites, snapshot_matches,
};
use super::tabs::{
    AgentGroup, AgentStatus, AgentTab, AgentTabGroup, AgentTabSource, MORE_AGENTS_VIEW,
    StoredConfig, SupportedEntry, TabSplit, agent_group, agent_tab_selected, agent_tab_view_id,
    build_agent_tabs, group_agent_tabs, is_installed_tab, model_matches, stable_agent_tabs,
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
    pub catalog: Option<ModelCatalog>,
    pub model: CatalogModel,
}

/// A row of the Favorites section (`FavoriteHit`).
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
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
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
        favorites: Vec<FavoriteHit>,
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
    /// Highlighted row index during keyboard navigation.
    pub highlight: usize,
}

/// Result of pressing Escape inside the selector panel.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EscapeOutcome {
    ClosedFlyout,
    LeftSetup,
    ClearedConfirm,
    ClearedQuery,
    ClosePanel,
}

impl PanelUiState {
    pub fn reset(&mut self) {
        *self = Self::default();
    }

    pub fn set_query(&mut self, query: String) {
        self.query = query;
        self.confirm = None;
        self.setup_config_id = None;
        self.open_flyout = None;
        self.highlight = 0;
    }

    pub fn show_more(&mut self) {
        self.confirm = None;
        self.setup_config_id = None;
        self.open_flyout = None;
        self.view = Some(MORE_AGENTS_VIEW.to_owned());
        self.highlight = 0;
    }

    pub fn open_agent_view(&mut self, tab: &AgentTab, current_config_id: Option<&str>) {
        self.confirm = None;
        self.setup_config_id = None;
        self.open_flyout = None;
        self.view = Some(agent_tab_view_id(tab, current_config_id));
        self.highlight = 0;
    }

    pub fn open_setup(&mut self, config_id: String) {
        self.query.clear();
        self.confirm = None;
        self.open_flyout = None;
        self.view = Some(MORE_AGENTS_VIEW.to_owned());
        self.setup_config_id = Some(config_id);
        self.setup_save = SaveState::Idle;
    }

    /// Escape hierarchy matching `SelectorPanelV2` + `usePanelAgentSetup` + `useSelectorPanelState`:
    /// flyout -> setup -> busy confirm -> search query -> close panel.
    pub fn on_escape(&mut self) -> EscapeOutcome {
        if self.open_flyout.take().is_some() {
            return EscapeOutcome::ClosedFlyout;
        }
        if self.setup_config_id.take().is_some() {
            self.setup_save = SaveState::Idle;
            return EscapeOutcome::LeftSetup;
        }
        if self.confirm.take().is_some() {
            return EscapeOutcome::ClearedConfirm;
        }
        if !self.query.is_empty() {
            self.query.clear();
            self.highlight = 0;
            return EscapeOutcome::ClearedQuery;
        }
        EscapeOutcome::ClosePanel
    }
}

/// Snapshot computed from [`PanelUiState`] + current source/catalog data.
#[derive(Clone, Debug, PartialEq)]
pub struct PanelProjection {
    pub searching: bool,
    pub showing_more: bool,
    pub effective_id: Option<String>,
    pub view_id: Option<String>,
    pub view_tab: Option<AgentTab>,
    pub tabs: TabSplit,
    pub all_tabs: Vec<AgentTab>,
    pub view_in_overflow: bool,
    pub view: PanelView,
    pub effective_catalog: Option<ModelCatalog>,
    pub own_footer: bool,
    pub other_hint_tab: Option<AgentTab>,
}

/// Lookup for a config+model's saved composer option values.
pub type SavedModelValuesLookup<'a> = &'a dyn Fn(&str, &str) -> Option<BTreeMap<String, String>>;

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
    pub stable_tab_capacity: Option<usize>,
    pub reserve_more_tab: bool,
    pub update_agent_ids: &'a BTreeSet<String>,
    pub known_catalog: &'a dyn Fn(&str) -> Option<ModelCatalog>,
    pub saved_model_values: SavedModelValuesLookup<'a>,
    pub cached_options_of: &'a dyn Fn(&str) -> Vec<Value>,
}

/// Pure projection of `useSelectorPanelState`.
#[must_use]
pub fn project_panel(inp: &PanelInputs<'_>) -> PanelProjection {
    let effective_id = inp
        .armed_config_id
        .or(inp.current_config_id)
        .map(str::to_owned);
    let showing_more = inp.ui.view.as_deref() == Some(MORE_AGENTS_VIEW);
    let view_id = if showing_more {
        None
    } else {
        inp.ui.view.clone().or_else(|| effective_id.clone())
    };
    let searching = !crate::js_trim(&inp.ui.query).is_empty();

    let tab_source = AgentTabSource {
        current_config_id: inp.current_config_id,
        armed_config_id: inp.armed_config_id,
        view_config_id: view_id.as_deref(),
        entries: inp.entries,
        agent_configs: inp.agent_configs,
    };
    let tabs = match inp.stable_tab_capacity {
        Some(cap) => stable_agent_tabs(&tab_source, cap),
        None => {
            let first = build_agent_tabs(&tab_source, super::tabs::MAX_VISIBLE_AGENT_TABS);
            if inp.reserve_more_tab && !first.overflow.is_empty() {
                build_agent_tabs(&tab_source, 3)
            } else {
                first
            }
        }
    };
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
    let view_in_overflow = view_id
        .as_deref()
        .is_some_and(|vid| tabs.overflow.iter().any(|t| agent_tab_selected(t, Some(vid))));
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

    let show_favorites = !searching && view_kind == "effective" && !inp.favorites.is_empty();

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
                    .iter()
                    .filter(|m| model_matches(m, &inp.ui.query))
                {
                    others.push(ModelHit {
                        config_id: tab.config_id.clone(),
                        catalog: Some(catalog.clone()),
                        model: model.clone(),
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
    } else if view_kind == "effective"
        && let (Some(entry), Some(tab)) = (
            view_entry.clone().filter(|e| e.status != AgentStatus::Ready),
            view_tab.clone(),
        )
    {
        install_view(entry, tab, false)
    } else if view_kind == "effective" {
        let status = inp.model_status;
        if inp.model_option.is_some()
            || !status.is_some_and(|s| s.loading || s.error.is_some())
        {
            let catalog_of = |id: &str| -> Option<ModelCatalog> {
                if same_config(Some(id), effective_id.as_deref()) {
                    effective_catalog.clone()
                } else {
                    (inp.known_catalog)(id)
                }
            };
            let favorites = if inp.model_option.is_some() && show_favorites {
                resolve_favorites(
                    inp.favorites,
                    &catalog_of,
                    |id| tab_of(Some(id)).is_some_and(|t| is_installed_tab(&t)),
                    |id| {
                        if same_config(Some(id), effective_id.as_deref()) {
                            inp.effective_options.to_vec()
                        } else {
                            (inp.cached_options_of)(id)
                        }
                    },
                )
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
                .collect()
            } else {
                Vec::new()
            };
            let stale = status.filter(|s| s.stale && s.error.is_some()).cloned();
            PanelView::Effective {
                catalog: effective_catalog.clone(),
                favorites,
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

    let own_footer =
        searching || (!showing_more && same_config(view_id.as_deref(), effective_id.as_deref()));
    let other_hint_tab = if !own_footer
        && !showing_more
        && (view_kind == "current" || inp.other_catalog.is_some())
    {
        view_tab.clone()
    } else {
        None
    };

    PanelProjection {
        searching,
        showing_more,
        effective_id,
        view_id,
        view_tab,
        tabs,
        all_tabs,
        view_in_overflow,
        view,
        effective_catalog,
        own_footer,
        other_hint_tab,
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
