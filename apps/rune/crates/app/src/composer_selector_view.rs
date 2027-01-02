//! What the composer's agent and model selector draws (`AgentModelSelector`'s props, then
//! `useSelectorPanelState`): the agent a composer runs and the one its next send runs on, that
//! agent's model list and options, every agent's tab, and the open panel's projection.

use std::collections::{BTreeMap, BTreeSet};

use model::selector::{
    self as sel, AgentGroup, AgentTab, CatalogSource, ChoiceSection, ModelCatalog, ModelStatus, PanelInputs, PrepareError,
    PanelProjection, PanelView, StoredConfig, SupportedEntry,
};
use serde_json::{Value, json};
use ui::composer::selector::SelectorSpec;
use ui::composer::view::Place;

use crate::State;
use crate::composer::Host;

/// The agent a composer's selector shows and the options it advertises.
pub(crate) struct SelectorCtx {
    pub configs: Vec<StoredConfig>,
    pub entries: Vec<SupportedEntry>,
    /// The chat's own agent, or the launcher's pick.
    pub current: Option<String>,
    /// The chat's armed switch target.
    pub armed: Option<String>,
    /// The options of the agent the next send runs on (the armed target's, when warmed).
    pub options: Vec<Value>,
    pub models: Option<Value>,
    pub modes: Option<Value>,
    /// The chat's own list while a switch is armed (`liveCatalog`).
    pub live: Option<ModelCatalog>,
    pub is_draft: bool,
    pub cwd: String,
    /// A pick the armed switch holds, over the target's advertised current values.
    pub pending: Option<Value>,
    /// Option picks not yet the agent's, by option id, in their wire form: a live chat's set
    /// still on its way, or the launcher's or an armed switch's held `configValues`. Read only
    /// through [`SelectorCtx::effective_value`].
    pub picks: serde_json::Map<String, Value>,
    /// `picks` are a live chat's sets still on their way (`useOptimisticSelect`), not values
    /// the selector is handed: favorites read past them ([`SelectorCtx::live_values`]).
    pub picks_unacked: bool,
    /// The (option, value) pairs the agent the next send runs on refused.
    pub rejected: BTreeSet<(String, String)>,
    /// Set where a pick may also be no model (a teammate's).
    pub usual: Option<sel::Usual>,
}

/// A catalog as the `model`-category option the panel lists (`modelOption`).
pub(crate) fn option_of(catalog: &ModelCatalog) -> Value {
    let options: Vec<Value> = catalog
        .options
        .iter()
        .map(|m| json!({ "value": m.value, "name": m.name, "description": m.description }))
        .collect();
    json!({
        "id": catalog.id,
        "name": "Model",
        "category": "model",
        "type": "select",
        "currentValue": catalog.current_value,
        "options": options,
    })
}

impl SelectorCtx {
    /// The agent the next send runs on (`effectiveId`).
    pub fn effective(&self) -> Option<&str> {
        self.armed.as_deref().or(self.current.as_deref())
    }

    /// The name of the row that stands for no model, while it is the one in use.
    fn usual_picked(&self) -> Option<&str> {
        self.usual.as_ref().filter(|usual| usual.picked).map(|usual| usual.name.as_str())
    }

    /// The option controls, each option carrying the value it shows ([`Self::shown_option`]).
    pub fn controls(&self) -> sel::ComposerOptionControls {
        sel::composer_option_controls(self.models.as_ref(), self.modes.as_ref(), &self.shown_options())
    }

    /// The model list of the agent the next send runs on, with the armed pick as current.
    pub fn catalog(&self) -> Option<ModelCatalog> {
        let mut catalog = sel::catalog_from_session_state(self.models.as_ref(), Some(&self.options))?;
        if let Some(model) = self.pending.as_ref().and_then(|p| p.get("modelId")).and_then(Value::as_str) {
            catalog.current_value = Some(model.to_owned());
        }
        Some(catalog)
    }

    /// The value `option` shows (`useOptimisticSelect`'s `displayValue`): the pick not yet the
    /// agent's, else the agent's own current value. The one source of an option's value: the
    /// selected mark, Edit's and the footer's labels, the phone sheet, a toggle's next value
    /// and the same-value skip all read it, for every category (Thinking, Context, Fast mode,
    /// mode and the footer's choices).
    pub fn effective_value(&self, option: &Value) -> Option<String> {
        let id = option.get("id").and_then(Value::as_str)?;
        match self.picks.get(id) {
            Some(Value::String(s)) if !s.is_empty() => Some(s.clone()),
            Some(Value::Bool(b)) => Some(b.to_string()),
            _ => sel::stored_config_value(option),
        }
    }

    /// `option` with its [`Self::effective_value`] as its current value, in the agent's type.
    pub fn shown_option(&self, option: &Value) -> Value {
        let mut shown = option.clone();
        if let Some(wire) = self.effective_value(option).and_then(|v| sel::wire_config_value(option, &v)) {
            shown["currentValue"] = wire;
        }
        shown
    }

    /// Every option as it shows.
    pub fn shown_options(&self) -> Vec<Value> {
        self.options.iter().map(|o| self.shown_option(o)).collect()
    }

    /// The option `id` names.
    pub fn option(&self, id: &str) -> Option<&Value> {
        self.options.iter().find(|o| o.get("id").and_then(Value::as_str) == Some(id))
    }

    /// Every option's [`Self::effective_value`], by id.
    pub fn effective_values(&self) -> BTreeMap<String, String> {
        self.options
            .iter()
            .filter_map(|o| Some((o.get("id")?.as_str()?.to_owned(), self.effective_value(o)?)))
            .collect()
    }

    /// `liveOptionValues` over the selector's option props: the model-scoped ones (not `model`
    /// or `mode` category), as a favorite's options snapshot keys them. A live chat's sets on
    /// their way are not in them (React holds those inside `useOptimisticSelect`), so a
    /// favorite's selected mark and its star key keep the agent's confirmed values; the
    /// launcher's and an armed switch's held picks are (`overlayPendingLauncherOptions`).
    pub fn live_values(&self) -> BTreeMap<String, String> {
        if self.picks_unacked {
            return sel::live_option_values(&self.options);
        }
        sel::live_option_values(&self.shown_options())
    }
}

impl State {
    pub(crate) fn stored_configs(&self) -> Vec<StoredConfig> {
        self.session.composer.agents.iter().filter_map(|a| StoredConfig::from_value(&a.raw)).collect()
    }

    /// The working folder whose prepared session a launcher pick reads.
    pub(crate) fn selector_cwd(&self, host: &Host) -> String {
        match host {
            Host::Launcher(project) => {
                self.session.projects.store.projects.iter().find(|p| &p.id == project).and_then(|p| p.path.clone()).unwrap_or_default()
            }
            Host::Chat(id) => self.session.chat.acp.sessions.get(id).and_then(|s| s.rest.get("cwd")).and_then(Value::as_str).unwrap_or_default().to_owned(),
            Host::Group(_) | Host::Today => String::new(),
        }
    }

    pub(crate) fn selector_ctx(&self, host: &Host) -> SelectorCtx {
        let configs = self.stored_configs();
        let entries = sel::resolve_catalog_entries(self.session.composer.selector.acp_catalog.as_ref(), &configs);
        let cwd = self.selector_cwd(host);
        let text = |v: &Value| v.as_array().cloned().unwrap_or_default();
        let mut ctx = match host {
            Host::Chat(id) => {
                let own = self.session.chat.acp.sessions.get(id);
                let armed = self.armed_config(id);
                let target = armed.as_ref().and_then(|_| self.session.chat.acp.switch_target_session(id));
                let source = target.or(own);
                let rest = |key: &str| source.and_then(|s| s.rest.get(key)).filter(|v| !v.is_null()).cloned();
                let live = armed.as_ref().and(own).and_then(|s| {
                    sel::catalog_from_session_state(
                        s.rest.get("models").filter(|v| !v.is_null()),
                        s.rest.get("configOptions").and_then(Value::as_array).map(Vec::as_slice),
                    )
                });
                let pending = armed
                    .as_ref()
                    .and(own)
                    .and_then(|s| s.rest.get("switching"))
                    .and_then(|sw| sw.get("pendingOptions"))
                    .filter(|p| p.is_object())
                    .cloned();
                // A target not warmed yet: its last known list.
                let (options, models) = match (target, &armed) {
                    (None, Some(cfg)) => self.cached_options(cfg),
                    _ => (rest("configOptions").map(|v| text(&v)).unwrap_or_default(), rest("models")),
                };
                // A pick on its way to the agent shows at once (`useOptimisticSelect`); an armed
                // switch shows the picks it holds for its target.
                let picks = match &armed {
                    Some(_) => config_values(pending.as_ref()),
                    None => self
                        .session.composer
                        .selector
                        .optimistic
                        .iter()
                        .filter(|((sid, _), _)| sid == id)
                        .map(|((_, oid), (v, _))| (oid.clone(), v.clone()))
                        .collect(),
                };
                SelectorCtx {
                    configs,
                    entries,
                    current: self.chat_config_id(id),
                    picks_unacked: armed.is_none(),
                    armed,
                    options,
                    models,
                    modes: rest("modes"),
                    live,
                    is_draft: false,
                    cwd,
                    pending,
                    picks,
                    rejected: BTreeSet::new(),
                    usual: None,
                }
            }
            Host::Launcher(_) | Host::Group(_) | Host::Today => {
                let current = self.shown_agent_id(host);
                let (options, models) = current.as_deref().map(|c| self.known_options(c, &cwd)).unwrap_or_default();
                let pending = self.session.composer.selector.launcher_picks.get(host).map(|(_, p)| p.clone());
                SelectorCtx {
                    configs,
                    entries,
                    current,
                    armed: None,
                    options,
                    models,
                    modes: self.launcher_modes(host),
                    live: None,
                    is_draft: true,
                    cwd,
                    picks: config_values(pending.as_ref()),
                    picks_unacked: false,
                    pending,
                    rejected: BTreeSet::new(),
                    usual: None,
                }
            }
        };
        ctx.rejected = self.session.composer.selector.rejected.of(ctx.effective());
        ctx
    }

    /// A config's last advertised options (`agentOptionsCache`).
    pub(crate) fn cached_options(&self, config_id: &str) -> (Vec<Value>, Option<Value>) {
        let cache = self.session.chat.acp.agent_options_cache.get(config_id);
        let options = cache.and_then(|c| c.get("configOptions")).and_then(Value::as_array).cloned().unwrap_or_default();
        let models = cache.and_then(|c| c.get("models")).filter(|v| !v.is_null()).cloned();
        (options, models)
    }

    /// The launcher agent's modes (`modePreviewSession`): the warm session's, else the options
    /// cache's, else the saved catalog's, with the launcher's own pick as the current mode
    /// (`overlayPendingLauncherOptions`).
    pub(crate) fn launcher_modes(&self, host: &Host) -> Option<Value> {
        let config_id = self.shown_agent_id(host)?;
        let cwd = self.selector_cwd(host);
        let acp = &self.session.chat.acp;
        let listed = |modes: &&Value| modes.get("availableModes").and_then(Value::as_array).is_some_and(|m| !m.is_empty());
        let prepared = (!cwd.is_empty())
            .then(|| acp.prepared_sessions.get(&model::acp::State::prepare_key(&config_id, &cwd)))
            .flatten()
            .and_then(|sid| acp.sessions.get(sid))
            .and_then(|s| s.rest.get("modes"));
        let cached = acp.agent_options_cache.get(&config_id).and_then(|c| c.get("modes"));
        let saved = self.session.composer.selector.catalogs.by_config.get(&config_id).and_then(Option::as_ref).and_then(|c| c.get("modes"));
        let mut modes = prepared.filter(listed).or(cached.filter(listed)).or(saved.filter(listed))?.clone();
        let pick = self
            .session.composer
            .selector
            .launcher_picks
            .get(host)
            .filter(|(cfg, _)| *cfg == config_id)
            .and_then(|(_, picks)| picks.get("modeId"))
            .filter(|m| m.is_string());
        if let Some(pick) = pick {
            modes["currentModeId"] = pick.clone();
        }
        Some(modes)
    }

    /// Options known for a config without a live chat: warm session, cache, then saved catalog.
    /// The warm session's own list comes first and whole (`draftSession?.configOptions ??
    /// cachedOptions`): effort and the other options live there, not in the saved catalog.
    pub(crate) fn known_options(&self, config_id: &str, cwd: &str) -> (Vec<Value>, Option<Value>) {
        let acp = &self.session.chat.acp;
        let prepared = (!cwd.is_empty())
            .then(|| acp.prepared_sessions.get(&model::acp::State::prepare_key(config_id, cwd)))
            .flatten()
            .and_then(|sid| acp.sessions.get(sid));
        if let Some(session) = prepared {
            let options = session.rest.get("configOptions").and_then(Value::as_array).cloned().unwrap_or_default();
            let models = session.rest.get("models").filter(|v| !v.is_null()).cloned();
            if !options.is_empty() || models.is_some() {
                return (options, models);
            }
        }
        let (options, models) = self.cached_options(config_id);
        if !options.is_empty() || models.is_some() {
            return (options, models);
        }
        match sel::known_catalog(&self.session.chat.acp, &self.session.composer.selector.catalogs, cwd, config_id) {
            Some(catalog) => (vec![option_of(&catalog)], None),
            None => (Vec::new(), None),
        }
    }

    /// The launcher agent's model-list state (`useLauncherSelectorSource`'s `modelStatus`, from
    /// `AgentLauncher`'s warm prepare): loading while the agent starts with no list known yet,
    /// its start error with Try again (and Sign in for an auth error), stale over a known list.
    /// A chat's own agent has a live list (`modelStatus: null`), and so does a quick chat's
    /// launcher, which has no folder to prepare in.
    pub(crate) fn launcher_model_status(&self, host: &Host, ctx: &SelectorCtx) -> Option<ModelStatus> {
        let Host::Launcher(_) = host else { return None };
        let config_id = ctx.current.as_deref()?;
        if ctx.cwd.is_empty() {
            return None;
        }
        let status = self.session.chat.acp.prepare_status(config_id, &ctx.cwd);
        let error = status.error.as_ref().and_then(PrepareError::from_value);
        let has_models = ctx.catalog().is_some() || ctx.controls().model_option.is_some();
        let can_sign_in = error.as_ref().is_some_and(PrepareError::is_auth);
        Some(ModelStatus {
            // `showModelLoading`; before the warm starts (the saved list is still being read)
            // the panel waits too rather than saying the agent has no models.
            loading: error.is_none() && !status.prepared && !has_models,
            stale: error.is_some() && has_models,
            can_retry: error.is_some(),
            can_sign_in,
            sign_in_label: can_sign_in.then(|| "Sign in".to_owned()),
            error,
        })
    }

    /// The prepare error of another agent's tab (`useOtherAgentCatalog`'s `error`).
    fn other_prepare_error(&self, ctx: &SelectorCtx, config_id: &str) -> Option<PrepareError> {
        if ctx.cwd.is_empty() {
            return None;
        }
        self.session.chat.acp.prepare_status(config_id, &ctx.cwd).error.as_ref().and_then(PrepareError::from_value)
    }

    /// The open panel's projection for `host` (`useSelectorPanelState`).
    pub(crate) fn selector_projection(&self, host: &Host, ctx: &SelectorCtx) -> PanelProjection {
        let empty = sel::PanelUiState::default();
        let ui = self.draft(host).map_or(&empty, |d| &d.selector);
        let model_status = self.launcher_model_status(host, ctx);
        self.project_selector(ctx, ui, self.selector_blocked(host), model_status.as_ref())
    }

    /// `useSelectorPanelState` over any selector: a composer's or another picker's (`model_picker`), each
    /// handing its own panel state, switch gate and model-list state.
    pub(crate) fn project_selector(
        &self,
        ctx: &SelectorCtx,
        ui: &sel::PanelUiState,
        blocked: bool,
        model_status: Option<&ModelStatus>,
    ) -> PanelProjection {
        let controls = ctx.controls();
        let catalog = ctx.catalog();
        let model_option = controls.model_option.clone().or_else(|| catalog.as_ref().map(option_of));
        let model_value = catalog.as_ref().and_then(|c| c.current_value.clone()).filter(|_| ctx.usual_picked().is_none());
        let live_values = ctx.live_values();
        let view = ui.viewed_agent();
        let other = view
            .filter(|v| !sel::same_config(Some(v), ctx.effective()) && !sel::same_config(Some(v), ctx.current.as_deref()));
        let known = |id: &str| sel::known_catalog(&self.session.chat.acp, &self.session.composer.selector.catalogs, &ctx.cwd, id);
        let cached = |id: &str| self.cached_options(id).0;
        let favorites = self.session.composer.selector.favorites.list().to_vec();
        let updates = BTreeSet::new();
        let other_catalog = other.and_then(known);
        // A teammate's picker prepares no chat, so an error of one is none of it.
        let other_error = other.filter(|_| other_catalog.is_none() && ctx.usual.is_none()).and_then(|id| self.other_prepare_error(ctx, id));
        let inputs = &PanelInputs {
                ui,
                is_draft: ctx.is_draft,
                current_config_id: ctx.current.as_deref(),
                armed_config_id: ctx.armed.as_deref(),
                blocked,
                installing_config_id: self.session.composer.selector.installing.as_ref().map(|i| i.config_id.as_str()),
                entries: &ctx.entries,
                agent_configs: &ctx.configs,
                model_option: model_option.as_ref(),
                model_value: model_value.as_deref(),
                live_catalog: ctx.live.clone(),
                live_values: &live_values,
                effective_options: &ctx.options,
                model_status,
                other_catalog,
                other_error: other_error.as_ref(),
                favorites: &favorites,
                update_agent_ids: &updates,
                known_catalog: &known,
                cached_options_of: &cached,
                usual: ctx.usual.as_ref(),
            };
        self.opencode_projection(ctx, project(inputs), inputs)
    }

    /// The chat's switch gate (`useSwitchGate`): (blocked, a turn alone blocks).
    pub(crate) fn selector_gate(&self, host: &Host) -> (bool, bool) {
        let Host::Chat(id) = host else { return (false, false) };
        let gate = self.session.chat.acp.switch_gate(id);
        (gate.blocked, gate.turn_running && gate.blocked && self.session.chat.acp.switch_blocked_besides_turn(id).is_none())
    }

    fn selector_blocked(&self, host: &Host) -> bool {
        self.selector_gate(host).0
    }

    /// The selector a composer draws; none until the agent configs are read. With none
    /// configured it still shows, so its Needs setup list can install one (`AgentModelSelector`).
    pub(crate) fn selector_spec<'a>(&'a self, host: &Host, place: Place) -> Option<SelectorSpec<'a>> {
        if !self.session.composer.agents_read && self.session.composer.agents.is_empty() {
            return None;
        }
        let draft = self.draft(host).unwrap_or(&self.session.composer.empty);
        let phone = place == Place::Phone;
        let ctx = self.selector_ctx(host);
        let projection = self.selector_projection(host, &ctx);
        let pill = self.selector_pill(&ctx, &projection, None);
        let (_, turn_busy) = self.selector_gate(host);
        let capabilities = match host {
            Host::Chat(id) => self
                .session.chat
                .acp
                .sessions
                .get(id)
                .and_then(|s| self.session.chat.acp.agents.get(&s.agent_id))
                .and_then(|a| sel::capability_summary(a.get("capabilities"))),
            Host::Launcher(_) | Host::Group(_) | Host::Today => None,
        };
        let empty_chat = match host {
            Host::Chat(id) => !self.session.chat.acp.messages.get(id).is_some_and(|m| !m.is_empty()),
            Host::Launcher(_) | Host::Group(_) | Host::Today => true,
        };
        let disabled = self.composer_locked(host);
        let refresh_target = self.selector_refresh_target(&ctx, &projection);
        let models_refreshing = refresh_target
            .as_ref()
            .is_some_and(|target| self.session.chat.acp.prepare_status(target, &ctx.cwd).preparing);
        let search_loading = self.selector_search_waits(&ctx, &draft.selector, &projection).into_iter().collect();
        // Another agent asks for a sign-in: the panel opens its setup.
        let other_sign_in = match &projection.view {
            PanelView::Error { sign_in_tab: Some(tab), .. } => {
                self.sign_in_view(host, &tab.config_id, &tab.name, &ctx.cwd, draft)
            }
            _ => None,
        };
        Some(SelectorSpec {
            key: host.key(),
            open: draft.agent_open,
            disabled,
            touch: phone || ui::pointer::coarse(),
            search_edit: &draft.selector_search,
            model_value: pill.model_value,
            effort_name: pill.effort_name,
            pill_label: pill.label,
            pill_aria: pill.aria,
            armed: pill.armed_name.is_some(),
            armed_name: pill.armed_name,
            current_config_id: ctx.current.clone(),
            opens_below: place == Place::Start,
            pinned: draft.selector.pinned,
            account: self.account_view(host),
            connect: self.opencode_connect_offer(&projection),
            edit_sections: pill.edit_sections,
            rest_sections: pill.rest_sections,
            capabilities,
            pinned_name: pill.model_name.unwrap_or_default(),
            starred_ids: pill.starred_ids,
            open_flyout: draft.selector.open_flyout.clone(),
            options_open: draft.selector.options_open,
            setup: self.selector_setup_view(host, draft),
            other_sign_in,
            badges: pill.badges,
            not_set_up: pill.not_set_up,
            update_agent_ids: BTreeSet::new(),
            can_refresh_models: refresh_target.is_some(),
            models_refreshing,
            search_loading,
            empty_chat,
            turn_busy,
            current_agent_name: pill.agent_name.unwrap_or_else(|| "The agent".to_owned()),
            // `AgentModelSelector` on a phone: the chat's and the launcher's pill open the sheet.
            phone_sheet: phone,
            agent_icons: Some(&self.agent_icons),
            chip_icon: crate::agent_icons::shown_data(self, host),
            picks_for: None,
            projection,
        })
    }

    /// What the pill and the panel's rows read from a selector (`AgentModelSelector`): the
    /// model and its effort, the pill's words and accessible name, the option sections, the
    /// starred favorites and each tab's badge. `status` is the model list's state words, shown
    /// and announced when no model is named (`statusText`).
    pub(crate) fn selector_pill(&self, ctx: &SelectorCtx, projection: &PanelProjection, status: Option<String>) -> SelectorPill {
        let catalog = ctx.catalog();
        let usual = ctx.usual_picked().map(str::to_owned);
        let model_value = catalog.as_ref().and_then(|c| c.current_value.clone()).filter(|_| usual.is_none());
        let model_name = usual.or_else(|| Some(catalog.as_ref()?.options.iter().find(|m| Some(&m.value) == model_value.as_ref())?.name.clone()));
        let (edit_sections, rest_sections) = option_sections(ctx);
        let effort_name = sel::thinking_label(&edit_sections);
        let name_of = |cid: Option<&str>| -> Option<String> {
            let cid = cid?;
            projection.all_tabs.iter().find(|t| sel::agent_tab_selected(t, Some(cid))).map(|t| t.name.clone())
        };
        let agent_name = name_of(ctx.current.as_deref());
        let armed_name = name_of(ctx.armed.as_deref());
        let named = model_name.clone().or(status);
        let label = match (&armed_name, &named) {
            (Some(armed), model) => format!("→ {}", model.clone().unwrap_or_else(|| armed.clone())),
            (None, Some(model)) => model.clone(),
            (None, None) => agent_name.clone().unwrap_or_else(|| "Agent".to_owned()),
        };
        let label = self.opencode_pill(ctx, label);
        let agent_aria = match (&armed_name, &agent_name) {
            (Some(armed), _) => format!("Agent and model. Switching to {armed} on the next send"),
            (None, Some(name)) => format!("Agent and model. Currently {name}"),
            (None, None) => "Agent and model. Currently no agent".to_owned(),
        };
        let aria = [named, effort_name.clone(), Some(agent_aria)].into_iter().flatten().collect::<Vec<_>>().join(". ");
        let starred_ids = self.session.composer.selector.favorites.list().iter().map(sel::favorite_model_id).collect();
        let mut badges = BTreeMap::new();
        let mut not_set_up = BTreeSet::new();
        for tab in &projection.all_tabs {
            if let Some(badge) = sel::badge_of(tab, &ctx.configs, ctx.current.as_deref(), self.session.composer.selector.installing.as_ref().map(|i| i.config_id.as_str()), &BTreeSet::new()) {
                badges.insert(tab.config_id.clone(), badge.to_owned());
            }
            if sel::agent_group(tab, &ctx.configs, ctx.current.as_deref()) == AgentGroup::Setup {
                not_set_up.insert(tab.config_id.clone());
            }
        }
        SelectorPill { model_value, model_name, effort_name, label, aria, agent_name, armed_name, edit_sections, rest_sections, starred_ids, badges, not_set_up }
    }
}

/// [`State::selector_pill`]'s parts.
pub(crate) struct SelectorPill {
    pub model_value: Option<String>,
    pub model_name: Option<String>,
    pub effort_name: Option<String>,
    pub label: String,
    pub aria: String,
    pub agent_name: Option<String>,
    pub armed_name: Option<String>,
    pub edit_sections: Vec<ChoiceSection>,
    pub rest_sections: Vec<ChoiceSection>,
    pub starred_ids: BTreeSet<String>,
    pub badges: BTreeMap<String, String>,
    pub not_set_up: BTreeSet<String>,
}

/// `SelectorFooter`'s two groups: the active model's Thinking, Context and Fast mode,
/// and the remaining session options, each showing its [`SelectorCtx::effective_value`].
pub(crate) fn option_sections(ctx: &SelectorCtx) -> (Vec<ChoiceSection>, Vec<ChoiceSection>) {
    let rejected = |option: &str, value: &str| ctx.rejected.contains(&(option.to_owned(), value.to_owned()));
    let controls = ctx.controls();
    let mut generic = controls.model_config.clone();
    generic.extend(controls.generic_options.iter().cloned());
    let (context, rest) = sel::split_context_option(&generic);
    let effort = controls.thought_level.as_ref().and_then(sel::stored_config_value);
    let fast_value = controls.fast_mode.as_ref().and_then(sel::stored_config_value);
    let fast_on = controls.fast_mode.as_ref().is_some_and(|f| sel::is_fast_mode_enabled(f, fast_value.as_deref()));
    let has_toggle =
        controls.fast_mode.as_ref().is_some_and(|f| sel::opposite_fast_mode_value(f, fast_value.as_deref()).is_some());
    let edit = sel::edit_sections(
        controls.thought_level.as_ref(),
        effort.as_deref(),
        context.as_ref(),
        controls.fast_mode.as_ref(),
        fast_on,
        has_toggle,
        &rejected,
    );
    (edit, sel::rest_sections(&rest, &rejected))
}

/// The `configValues` a held pick carries.
fn config_values(pending: Option<&Value>) -> serde_json::Map<String, Value> {
    pending.and_then(|p| p.get("configValues")).and_then(Value::as_object).cloned().unwrap_or_default()
}

fn project(inputs: &PanelInputs<'_>) -> PanelProjection {
    sel::project_panel(inputs)
}

/// The tab a config id names, in the projection's tabs.
pub(crate) fn tab_in(projection: &PanelProjection, config_id: &str) -> Option<AgentTab> {
    projection
        .all_tabs
        .iter()
        .find(|t| t.config_id == config_id)
        .or_else(|| projection.all_tabs.iter().find(|t| sel::agent_tab_selected(t, Some(config_id))))
        .cloned()
}

/// Whether a catalog came from a config option (its id is the option a pick sets).
pub(crate) fn model_config_id(catalog: Option<&ModelCatalog>) -> Option<String> {
    catalog.filter(|c| c.source == CatalogSource::Config).map(|c| c.id.clone())
}
