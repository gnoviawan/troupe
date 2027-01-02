//! A sub-agent profile's model chip and Mode row (`use-profile-picker.ts`, `ProfileRow.tsx`):
//! the agent's last known options (a warm prepare in the open project, the options cache, else
//! its saved model list) with the profile's saved model and mode on top. Picks save the
//! profile; another agent's model moves the profile to that agent. Opening the chip or
//! expanding the profile prepares the agent silently, as the launcher does, so its live models
//! and modes load.

use std::collections::{BTreeMap, BTreeSet};
use std::rc::Rc;

use model::acp::{Event, PrepareOptions, PrepareRequest};
use model::selector::{self as sel, ModelStatus, PanelProjection, PrepareError};
use model::settings::subagents::{self as rules, Object};
use rune::{El, TextEdit, Tx, row, text};
use serde_json::{Value, json};
use theme::Tokens;
use ui::composer::controls::{ControlAct, ModeRow, ModeView, OnControl, mode_chip};
use ui::composer::selector::{NavKey, SelectorAct, SelectorHooks, SelectorSpec, pin_panel, selector_chip, ChipRoom};
use ui::overlay::Placement;
use ui::type_::TEXT_XS;
use ui::Button;

use crate::State;
use crate::composer::edit_access;
use crate::composer_selector::{KeyStep, fresh_search, key_step, reveal_highlight};
use crate::composer_selector_view::{SelectorCtx, model_config_id, option_of, option_sections, tab_in};

/// The search takes the keys again after a press in the panel; not for a finger, whose keyboard it
/// would raise.
fn subagent_focus_search(id: &str, tx: &mut Tx) {
    if !ui::pointer::coarse() {
        tx.focus(format!("subagent-profile-{id}-selector-search"), false);
    }
}

/// `NO_PROJECT`.
const NO_PROJECT: &str = "Open a project to load models";
/// A prepare whose agent went away before its session started.
const AGENT_GONE: &str = "The agent stopped while starting";
const AGENT_GONE_DETAIL: &str = "It exited before its session started.";

/// State of the Mode row (`ProfileModeField`).
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum ModeField {
    Ready(Value),
    Loading,
    None,
    /// The label, and whether Try again can help.
    Error(String, bool),
}

impl State {
    /// The open project's folder and id: where a profile's agent is prepared.
    fn subagents_place(&self) -> (String, Option<String>) {
        match self.active_project() {
            Some(p) => (p.path.clone().unwrap_or_default(), Some(p.id.clone())),
            None => (String::new(), None),
        }
    }

    /// The agents a profile's picker offers: the composer's agents, limited to those the host
    /// can start (an installed profile names them), or only its own when it is pinned.
    pub(crate) fn subagent_tabs(&self, profile: &Object, all: &[Object]) -> Vec<(String, String)> {
        let own = profile["agentId"].as_str().unwrap_or_default();
        let pinned = rules::agent_lock_reason(profile, all).is_some();
        let launchable = |id: &str| all.iter().any(|p| p["agentId"] == json!(id) && p.get("agentName").is_some_and(|n| !n.is_null()));
        self.session.composer
            .agents
            .iter()
            .filter(|a| if pinned { a.id == own } else { launchable(&a.id) })
            .map(|a| (a.id.clone(), a.name.clone()))
            .collect()
    }

    /// An agent's known modes: its warm session's, else the options cache's, else its saved list's.
    fn subagent_modes(&self, agent: &str) -> Option<Value> {
        let (cwd, _) = self.subagents_place();
        let acp = &self.session.chat.acp;
        let usable = |m: &&Value| m.get("availableModes").and_then(Value::as_array).is_some_and(|a| !a.is_empty());
        let prepared = (!cwd.is_empty())
            .then(|| acp.prepared_sessions.get(&model::acp::State::prepare_key(agent, &cwd)))
            .flatten()
            .and_then(|sid| acp.sessions.get(sid))
            .and_then(|s| s.rest.get("modes"))
            .filter(usable);
        let cached = || acp.agent_options_cache.get(agent).and_then(|c| c.get("modes")).filter(usable);
        let saved = || self.session.composer.selector.catalogs.by_config.get(agent).and_then(Option::as_ref).and_then(|c| c.get("modes")).filter(usable);
        prepared.or_else(cached).or_else(saved).cloned()
    }

    /// `prepare`: start `agent` silently in the open project to read its options, once; a retry
    /// drops the recorded failure first. Its saved model list is read too, here only: the
    /// per-frame [`Self::subagents_tick`] does not ask the store again after a failed read.
    pub(crate) fn subagents_prepare(&mut self, agent: &str, fresh: bool) {
        self.read_catalog(agent);
        self.subagents_start_prepare(agent, fresh);
    }

    fn subagents_start_prepare(&mut self, agent: &str, fresh: bool) {
        let (cwd, project) = self.subagents_place();
        if cwd.is_empty() || !self.session.composer.agents.iter().any(|a| a.id == agent) {
            return;
        }
        let status = self.session.chat.acp.prepare_status(agent, &cwd);
        if fresh {
            self.acp_step(Event::CancelPreparedChat(model::acp::State::prepare_key(agent, &cwd)));
        } else if status.prepared || status.preparing || status.error.is_some() {
            return;
        }
        log::info!("[subagents] starting {agent} silently to read its models");
        self.subagents_ui.preparing.insert(model::acp::State::prepare_key(agent, &cwd), None);
        self.acp_step(Event::PrepareChat(PrepareRequest(agent.to_owned(), cwd, None, project, Some(PrepareOptions { silent: true }))));
    }

    /// Follows a prepare this page started. An agent that went away before its `session/new`
    /// answered leaves no session and no error (the store drops it quietly): that is recorded
    /// as the prepare's error, so the open row offers Try again instead of starting the agent
    /// again every frame. Returns whether the agent may be prepared now.
    fn subagents_watch_prepare(&mut self, agent: &str) -> bool {
        let (cwd, project) = self.subagents_place();
        if cwd.is_empty() {
            return true;
        }
        let key = model::acp::State::prepare_key(agent, &cwd);
        let status = self.session.chat.acp.prepare_status(agent, &cwd);
        let acp = &self.session.chat.acp;
        if status.prepared || status.error.is_some() {
            self.subagents_ui.preparing.remove(&key);
            return true;
        }
        if status.preparing {
            let live = acp.live_agent_for(agent, &cwd, project.as_deref());
            if let Some(slot) = self.subagents_ui.preparing.get_mut(&key) {
                if slot.is_none() {
                    *slot = live;
                }
            }
            return true;
        }
        let Some(started) = self.subagents_ui.preparing.remove(&key) else { return true };
        let died = started.is_some_and(|live| acp.agent_status.get(&live) != Some(&json!("connected")));
        if !died {
            return true;
        }
        log::warn!("[subagents] {agent} went away before its session started");
        self.session.chat.acp.prepare_chat_errors.insert(key, json!({ "category": "exited", "label": AGENT_GONE, "detail": AGENT_GONE_DETAIL }));
        false
    }

    /// While the page shows an expanded profile, or a model chip's menu is open, its agent is
    /// kept prepared: when its prepared session goes away it is prepared again (the
    /// `shouldPrepare` effect, which reruns as `prepared` turns false).
    pub(crate) fn subagents_tick(&mut self) {
        let showing = self.overlays.is_open(crate::settings_view::APP) && self.settings_page().id == crate::settings_subagents::PAGE;
        if !showing {
            return;
        }
        let ui = &self.subagents_ui;
        let ids: Vec<String> = ui.expanded.iter().chain(ui.model_menu.iter()).cloned().collect();
        for id in ids {
            let agent = self
                .subagents_profile(&id)
                .filter(|p| p.get("agentName").is_some_and(|n| !n.is_null()))
                .and_then(|p| p["agentId"].as_str().map(str::to_owned));
            if let Some(agent) = agent
                && self.subagents_watch_prepare(&agent)
            {
                self.subagents_start_prepare(&agent, false);
            }
        }
    }

    /// The Mode row's state (`modeField`).
    pub(crate) fn subagent_mode_field(&self, profile: &Object) -> ModeField {
        let agent = profile["agentId"].as_str().unwrap_or_default();
        let saved = profile.get("mode").and_then(Value::as_str);
        if let Some(modes) = rules::with_saved_mode(self.subagent_modes(agent).as_ref(), saved) {
            return ModeField::Ready(modes);
        }
        let (cwd, _) = self.subagents_place();
        if cwd.is_empty() {
            return ModeField::Error(NO_PROJECT.into(), false);
        }
        let status = self.session.chat.acp.prepare_status(agent, &cwd);
        if let Some(error) = status.error.as_ref() {
            let label = PrepareError::from_value(error).map_or_else(|| "Could not start the agent".to_owned(), |e| e.label);
            return ModeField::Error(label, true);
        }
        if !status.preparing && status.prepared { ModeField::None } else { ModeField::Loading }
    }

    /// The model chip's menu opened or closed; opening prepares the agent and reads the lists.
    pub(crate) fn subagents_model_menu(&mut self, id: &str, open: bool) {
        self.subagents_ui.model_menu = open.then(|| id.to_owned());
        if !open {
            return;
        }
        let Some(view) = self.subagents_view() else { return };
        let all = rules::profiles_of(&view);
        let Some(profile) = all.iter().find(|p| p["id"] == json!(id)).cloned() else { return };
        for (agent, _) in self.subagent_tabs(&profile, &all) {
            self.read_catalog(&agent);
        }
        if let Some(agent) = profile["agentId"].as_str() {
            self.subagents_prepare(agent, false);
        }
    }

    /// A press on the Mode row's chip or one of its modes.
    pub(crate) fn subagents_mode_act(&mut self, id: &str, act: ControlAct) {
        match act {
            ControlAct::ModeMenu(open) => self.subagents_ui.mode_menu = open.then(|| id.to_owned()),
            ControlAct::Mode(mode) => {
                self.subagents_ui.mode_menu = None;
                log::info!("[subagents] a profile picked a mode");
                self.subagents_edit(id, &[("mode", json!(mode))]);
            }
            ControlAct::Usage(_) | ControlAct::Compact => {}
        }
    }
}

/// The Mode row's body (`ModeFieldControl`).
pub(crate) fn mode_field(s: &State, t: &'static Tokens, p: &Object, agent_name: &str, layer: &mut Vec<El>) -> Vec<El> {
    let c = &t.colors;
    let id = p["id"].as_str().unwrap_or_default().to_owned();
    let note = |words: &str| text(words.to_owned()).key("mode-note").font(TEXT_XS).color(c.muted_foreground).pt(8.0).wrap();
    match s.subagent_mode_field(p) {
        ModeField::Ready(modes) => {
            let str_of = |v: &Value, k: &str| v.get(k).and_then(Value::as_str).map(str::to_owned);
            let view = ModeView {
                current: str_of(&modes, "currentModeId").unwrap_or_default(),
                modes: modes["availableModes"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(|m| Some(ModeRow { id: str_of(m, "id")?, name: str_of(m, "name").unwrap_or_default(), description: str_of(m, "description") }))
                    .collect(),
                agent_name: Some(agent_name.to_owned()),
                open: s.subagents_ui.mode_menu.as_deref() == Some(id.as_str()),
                disabled: false,
            };
            let on: OnControl<State> = Rc::new(move |s: &mut State, act| s.subagents_mode_act(&id, act));
            vec![row().key("mode-field").child(mode_chip(t, "subagent-profile", &view, true, Placement::TopStart, &on, layer))]
        }
        ModeField::Loading => vec![note("Loading modes…")],
        ModeField::None => vec![note("This agent has no modes.")],
        ModeField::Error(label, retry) => {
            let mut out = row().key("mode-error").gap(8.0).items_center().flex_wrap().child(text(label).font(TEXT_XS).color(c.destructive));
            if retry {
                let agent = p["agentId"].as_str().unwrap_or_default().to_owned();
                out = out.child(Button::new("Try again").size(ui::ButtonSize::Sm).build(t).key("mode-retry").on_press(move |s: &mut State| s.subagents_prepare(&agent, true)));
            }
            vec![out]
        }
    }
}

/// `useProfilePicker`'s `NO_PROJECT` detail.
const NO_PROJECT_DETAIL: &str = "Troupe starts the agent in the open project to read its models.";

impl State {
    /// A profile's selector (`useProfilePicker`'s `source` and `effective`): its agent's known
    /// options and models with the profile's saved model listed and current, its saved option
    /// values as the panel's picks, its modes with the saved one current, and only the tabs
    /// [`Self::subagent_tabs`] offers.
    /// The agent's options and models as the composer knows them, with its saved catalog
    /// merged in when they list no models (a warm session or cache with only a Thinking
    /// option, say). The catalog keeps its own shape: one the agent listed through `models`
    /// stays a model list, so a pick never saves a config option the agent lacks.
    fn subagent_known_options(&self, agent: &str, cwd: &str) -> (Vec<Value>, Option<Value>) {
        let (mut options, models) = self.known_options(agent, cwd);
        let Some(catalog) = sel::known_catalog(&self.session.chat.acp, &self.session.composer.selector.catalogs, cwd, agent) else {
            return (options, models);
        };
        // With nothing else known, `known_options` hands the saved catalog on as its lone
        // `model` config option; drop that copy. A real option from a session or cache stays.
        let as_option = option_of(&catalog);
        if models.is_none() && options == [as_option.clone()] {
            options.clear();
        }
        if sel::catalog_from_session_state(models.as_ref(), Some(options.as_slice())).is_some() {
            return (options, models);
        }
        match catalog.source {
            sel::CatalogSource::Models => {
                let list: Vec<Value> = catalog.options.iter().map(|m| json!({ "modelId": m.value, "name": m.name, "description": m.description })).collect();
                (options, Some(json!({ "currentModelId": catalog.current_value, "availableModels": list })))
            }
            sel::CatalogSource::Config => {
                options.push(as_option);
                (options, models)
            }
        }
    }

    pub(crate) fn subagent_selector_ctx(&self, profile: &Object, all: &[Object]) -> SelectorCtx {
        let agent = profile["agentId"].as_str().unwrap_or_default();
        let (cwd, _) = self.subagents_place();
        let configs = self.stored_configs();
        let tabs: Vec<String> = self.subagent_tabs(profile, all).into_iter().map(|(id, _)| id).collect();
        let entries = sel::resolve_catalog_entries(self.session.composer.selector.acp_catalog.as_ref(), &configs)
            .into_iter()
            .filter(|e| tabs.contains(&sel::armable_config_id(e, &configs).unwrap_or_else(|| e.config_id.clone())))
            .collect();
        let saved_model = profile.get("model").and_then(Value::as_str).filter(|m| !m.is_empty());
        let (options, models) = self.subagent_known_options(agent, &cwd);
        let (options, models) = rules::with_saved_model(options, models, saved_model);
        let saved_mode = profile.get("mode").and_then(Value::as_str);
        SelectorCtx {
            configs,
            entries,
            current: Some(agent.to_owned()),
            armed: None,
            options,
            models,
            modes: rules::with_saved_mode(self.subagent_modes(agent).as_ref(), saved_mode),
            live: None,
            is_draft: true,
            cwd,
            pending: saved_model.map(|m| json!({ "modelId": m })),
            picks: profile.get("configOptions").and_then(Value::as_object).cloned().unwrap_or_default(),
            picks_unacked: false,
            rejected: BTreeSet::new(),
        }
    }

    /// The profile's model-list state (`useProfilePicker`'s `modelStatus`): loading while its
    /// agent starts with no list known, the start's error with Try again (stale over a known
    /// list), "Open a project to load models" with no project and no list. No sign-in.
    fn subagent_model_status(&self, ctx: &SelectorCtx) -> ModelStatus {
        let agent = ctx.current.as_deref().unwrap_or_default();
        let has_models = ctx.controls().model_option.is_some() || ctx.catalog().is_some();
        let status = (!ctx.cwd.is_empty()).then(|| self.session.chat.acp.prepare_status(agent, &ctx.cwd));
        let prepare_error = status.as_ref().and_then(|s| s.error.as_ref()).and_then(PrepareError::from_value);
        let no_project = (ctx.cwd.is_empty() && !has_models)
            .then(|| PrepareError { category: "unknown".into(), label: NO_PROJECT.into(), detail: NO_PROJECT_DETAIL.into() });
        ModelStatus {
            loading: prepare_error.is_none() && status.as_ref().is_some_and(|s| s.preparing) && !has_models,
            stale: prepare_error.is_some() && has_models,
            can_retry: prepare_error.is_some(),
            can_sign_in: false,
            sign_in_label: None,
            error: prepare_error.or(no_project),
        }
    }

    /// The profile's chip and panel: the composer's selector over [`Self::subagent_selector_ctx`].
    pub(crate) fn subagent_selector_spec(&self, profile: &Object, all: &[Object]) -> SelectorSpec<'_> {
        let id = profile["id"].as_str().unwrap_or_default();
        let ctx = self.subagent_selector_ctx(profile, all);
        let ui = &self.subagents_ui;
        let open = ui.model_menu.as_deref() == Some(id);
        let closed = sel::PanelUiState::default();
        let panel = if open { &ui.panel } else { &closed };
        let status = self.subagent_model_status(&ctx);
        let projection = self.project_selector(&ctx, panel, false, Some(&status));
        let status_text = if status.loading { Some("Loading model…".to_owned()) } else { status.error.as_ref().map(|e| e.label.clone()) };
        let pill = self.selector_pill(&ctx, &projection, status_text);
        let agent = ctx.current.clone().unwrap_or_default();
        let agent_name = profile.get("agentName").and_then(Value::as_str).map(str::to_owned);
        SelectorSpec {
            key: format!("subagent-profile-{id}"),
            open,
            disabled: false,
            touch: false,
            search_edit: &ui.search,
            model_value: pill.model_value,
            effort_name: pill.effort_name,
            pill_label: pill.label,
            pill_aria: pill.aria,
            armed: false,
            armed_name: None,
            current_config_id: ctx.current.clone(),
            opens_below: false,
            pinned: panel.pinned,
            account: None,
            edit_sections: pill.edit_sections,
            rest_sections: pill.rest_sections,
            capabilities: None,
            pinned_name: pill.model_name.unwrap_or_default(),
            starred_ids: pill.starred_ids,
            open_flyout: panel.open_flyout.clone(),
            options_open: panel.options_open,
            setup: None,
            other_sign_in: None,
            badges: pill.badges,
            not_set_up: pill.not_set_up,
            update_agent_ids: BTreeSet::new(),
            can_refresh_models: false,
            models_refreshing: false,
            search_loading: BTreeSet::new(),
            empty_chat: false,
            turn_busy: false,
            current_agent_name: pill.agent_name.or_else(|| agent_name.clone()).unwrap_or_else(|| "The agent".to_owned()),
            phone_sheet: false,
            agent_icons: Some(&self.agent_icons),
            chip_icon: Some(crate::agent_icons::agent_ref_data(self, &agent, agent_name.as_deref())),
            projection,
        }
    }

    /// The profile named `id` and its selector.
    fn subagent_picker_ctx(&self, id: &str) -> Option<(Object, SelectorCtx)> {
        let view = self.subagents_view()?;
        let all = rules::profiles_of(&view);
        let profile = all.iter().find(|p| p["id"] == json!(id))?.clone();
        let ctx = self.subagent_selector_ctx(&profile, &all);
        Some((profile, ctx))
    }

    fn subagents_close_picker(&mut self) {
        self.subagents_ui.model_menu = None;
        self.subagents_ui.panel.reset();
        self.subagents_ui.flyout_focused = None;
        self.subagents_ui.search = fresh_search();
    }

    /// One press, key or edit in a profile's selector (`useProfilePicker`'s source and
    /// callbacks). Install, setup and sign-in are not offered here (`onInstall: noop`,
    /// `canSignIn: false`), and a profile has no turn to wait on or switch to cancel.
    pub(crate) fn subagent_selector_act(&mut self, id: &str, act: SelectorAct, tx: &mut Tx) {
        match act {
            SelectorAct::Open(true) => {
                self.subagents_ui.panel.reset();
                self.subagents_ui.search = fresh_search();
                self.read_favorites();
                self.fetch_acp_catalog();
                self.subagents_model_menu(id, true);
                pin_panel(&format!("subagent-profile-{id}"), tx, |s: &mut State, at| s.subagents_ui.panel.pinned = Some(at));
                tx.focus(format!("subagent-profile-{id}-selector-search"), false);
            }
            SelectorAct::Open(false) => self.subagents_close_picker(),
            SelectorAct::SearchChanged => {
                let query = self.subagents_ui.search.text.clone();
                self.subagents_ui.panel.set_query(query);
                self.subagent_selector_announce(id, tx);
            }
            SelectorAct::SearchKey(key) => self.subagent_selector_key(id, key, tx),
            SelectorAct::SelectTab(config_id) => {
                self.subagent_select_tab(id, &config_id);
                subagent_focus_search(id, tx);
            }
            SelectorAct::ShowFavorites | SelectorAct::ShowMore => {
                self.subagents_ui.search = fresh_search();
                let panel = &mut self.subagents_ui.panel;
                if act == SelectorAct::ShowMore { panel.show_more() } else { panel.show_favorites() }
                subagent_focus_search(id, tx);
            }
            SelectorAct::ToggleSection { key, open } => self.subagents_ui.panel.fold_section(key, open),
            SelectorAct::ShowOptions(open) => {
                self.subagents_ui.panel.open_flyout = None;
                self.subagents_ui.panel.options_open = open;
            }
            SelectorAct::PickModel { config_id, model_id, values } => {
                if let Some((before, _)) = self.subagent_projection(id) {
                    self.subagents_ui.panel.hold_sections(&before);
                }
                self.subagent_pick_model(id, config_id.as_deref(), &model_id, values);
                if let Some((after, _)) = self.subagent_projection(id) {
                    self.subagents_ui.panel.highlight = after.row_of(config_id.as_deref(), &model_id).filter(|_| after.searching);
                }
                subagent_focus_search(id, tx);
            }
            SelectorAct::ToggleFavorite { config_id, model_id, options, in_favorites: _ } => {
                let before = self.subagent_projection(id).map(|(p, _)| p);
                self.toggle_favorite(config_id, model_id, options);
                let after = self.subagent_projection(id).map(|(p, _)| p);
                if let Some(at) = before.zip(after).and_then(|(before, after)| after.highlight_kept(&before)) {
                    self.subagents_ui.panel.highlight = Some(at);
                }
            }
            SelectorAct::ToggleFlyout(flyout) => self.subagents_ui.panel.open_flyout = flyout,
            SelectorAct::SetOption { option_id, value } => {
                self.subagents_ui.panel.open_flyout = None;
                let Some((_, ctx)) = self.subagent_picker_ctx(id) else { return };
                let option = ctx.option(&option_id);
                let context = option.is_some_and(sel::is_context_option);
                if !context && option.and_then(|o| ctx.effective_value(o)).as_deref() == Some(value.as_str()) {
                    return;
                }
                self.subagent_set_option(id, &option_id, &value);
            }
            SelectorAct::ToggleOption { option_id, checked } => {
                let Some((_, ctx)) = self.subagent_picker_ctx(id) else { return };
                // `onSetConfig` stores a boolean as its string (`String(value)`).
                let next = match ctx.option(&option_id) {
                    Some(o) if o.get("type").and_then(Value::as_str) == Some("boolean") => Some(checked.to_string()),
                    Some(o) => sel::opposite_fast_mode_value(o, ctx.effective_value(o).as_deref()),
                    None => None,
                };
                if let Some(next) = next {
                    self.subagent_set_option(id, &option_id, &next);
                }
            }
            SelectorAct::RetryModels => {
                let Some((_, ctx)) = self.subagent_picker_ctx(id) else { return };
                if let Some(agent) = ctx.current.as_deref()
                    && !ctx.cwd.is_empty()
                    && self.session.chat.acp.prepare_status(agent, &ctx.cwd).error.is_some()
                {
                    self.subagents_prepare(agent, true);
                }
            }
            SelectorAct::Guide(act) => self.install_guide_act(act),
            SelectorAct::RefreshModels
            | SelectorAct::OpenSetup(_)
            | SelectorAct::SetupBack
            | SelectorAct::SetupStart
            | SelectorAct::SetupRetry
            | SelectorAct::Install(_)
            | SelectorAct::StatusSignIn
            | SelectorAct::SignInMethod { .. }
            | SelectorAct::SignInApiKey { .. }
            | SelectorAct::SignInGateway { .. }
            | SelectorAct::CancelSignIn { .. }
            | SelectorAct::OpenFactoryKey { .. }
            | SelectorAct::SaveFactoryKey { .. }
            | SelectorAct::CancelFactoryKey
            | SelectorAct::Account { .. }
            | SelectorAct::Wait
            | SelectorAct::CancelTurnAndSwitch
            | SelectorAct::CancelSwitch
            | SelectorAct::OpenSheet => {}
        }
    }

    /// A key of the profile panel's search field.
    fn subagent_selector_key(&mut self, id: &str, key: NavKey, tx: &mut Tx) {
        let Some((projection, ctx)) = self.subagent_projection(id) else { return };
        match key_step(&mut self.subagents_ui.panel, &projection, &option_sections(&ctx).0, key) {
            KeyStep::None => {}
            KeyStep::Moved => {
                if let Some((projection, _)) = self.subagent_projection(id) {
                    reveal_highlight(&format!("subagent-profile-{id}"), &projection, tx);
                }
            }
            KeyStep::Provider(sel::RailStop::Favorites) => self.subagent_selector_act(id, SelectorAct::ShowFavorites, tx),
            // A provider opened here is saved to the profile with its defaults: the keys only
            // reach its tile, and Enter there opens it.
            KeyStep::Provider(sel::RailStop::Agent(agent)) => tx.focus(format!("subagent-profile-{id}-tab-{agent}"), true),
            KeyStep::Act(act, words) => {
                self.subagent_selector_act(id, act, tx);
                tx.announce(words, rune::LiveRegion::Polite);
            }
            KeyStep::Pick(row) => match *row {
                sel::ListRow::Agent(tab) => self.subagent_select_tab(id, &tab.config_id),
                sel::ListRow::Model(model) => {
                    let values = model.favorite.and_then(|fav| fav.favorite.options);
                    self.subagent_pick_model(id, model.config_id.as_deref(), &model.model.value, values);
                    self.subagents_close_picker();
                }
            },
            KeyStep::Close => self.subagents_close_picker(),
            KeyStep::Cleared => self.subagents_ui.search = fresh_search(),
        }
    }

    /// The open picker's projection, and the selector it is over.
    fn subagent_projection(&self, id: &str) -> Option<(PanelProjection, SelectorCtx)> {
        let (_, ctx) = self.subagent_picker_ctx(id)?;
        let status = self.subagent_model_status(&ctx);
        Some((self.project_selector(&ctx, &self.subagents_ui.panel, false, Some(&status)), ctx))
    }

    /// `Enter picks <row>` for a screen reader while the search box has focus.
    fn subagent_selector_announce(&self, id: &str, tx: &mut Tx) {
        let projection = self.subagent_projection(id).map(|(projection, _)| projection);
        if let Some(words) = projection.as_ref().and_then(sel::highlight_announcement) {
            tx.announce(words, rune::LiveRegion::Polite);
        }
    }

    /// A tab or agent row pressed (`onSelectAgent`): the profile moves to that agent with its
    /// defaults, and the panel shows that agent's models, loading them.
    fn subagent_select_tab(&mut self, id: &str, config_id: &str) {
        let Some((profile, ctx)) = self.subagent_picker_ctx(id) else { return };
        let projection = self.project_selector(&ctx, &self.subagents_ui.panel, false, None);
        let Some(tab) = tab_in(&projection, config_id) else { return };
        if sel::agent_group(&tab, &ctx.configs, ctx.current.as_deref()) == sel::AgentGroup::Setup {
            return;
        }
        self.subagents_ui.panel.show(None);
        self.subagents_ui.search = fresh_search();
        if profile["agentId"] != json!(tab.config_id) {
            log::info!("[subagents] a profile moved to another agent");
            self.subagents_edit(id, &rules::with_agent(&tab.config_id, None));
        }
        self.subagents_prepare(&tab.config_id, false);
    }

    /// A model picked (`pick`): on the profile's agent it saves the model with its values
    /// (`onSetModel`); on another agent's tab it moves the profile there with that model and
    /// its values (`onSelectAgentWithModel`). The panel stays open, as the composer's does.
    fn subagent_pick_model(&mut self, id: &str, config_id: Option<&str>, model: &str, values: Option<BTreeMap<String, String>>) {
        let Some((profile, ctx)) = self.subagent_picker_ctx(id) else { return };
        let Some(target) = config_id.map(str::to_owned).or_else(|| ctx.current.clone()) else { return };
        let values: Object = values.unwrap_or_default().into_iter().map(|(k, v)| (k, json!(v))).collect();
        if sel::same_config(Some(&target), ctx.current.as_deref()) {
            log::info!("[subagents] a profile picked a model");
            let option = model_config_id(ctx.catalog().as_ref());
            let pairs = rules::with_model(&rules::stored(&profile), model, values, option.as_deref(), &ctx.options);
            self.subagents_edit(id, &pairs);
            return;
        }
        let known = sel::known_catalog(&self.session.chat.acp, &self.session.composer.selector.catalogs, &ctx.cwd, &target);
        let mut values = values;
        if let Some(option) = model_config_id(known.as_ref()) {
            values.insert(option, json!(model));
        }
        log::info!("[subagents] a profile moved to another agent with a model");
        self.subagents_edit(id, &rules::with_agent(&target, Some((model, values))));
        self.subagents_ui.panel.follow_pick();
        self.subagents_prepare(&target, false);
    }

    /// An option set on the profile (`onSetConfig`): the model's own option saves as the model;
    /// any other joins its saved config values.
    fn subagent_set_option(&mut self, id: &str, option_id: &str, value: &str) {
        let Some((profile, ctx)) = self.subagent_picker_ctx(id) else { return };
        if model_config_id(ctx.catalog().as_ref()).as_deref() == Some(option_id) {
            self.subagent_pick_model(id, None, value, None);
            return;
        }
        log::info!("[subagents] a profile picked an option");
        let values = rules::with_option(&profile, option_id, value);
        self.subagents_edit(id, &[("configOptions", Value::Object(values))]);
    }
}

/// The profile selector's hooks: its acts, and its search field. Setup and sign-in are never
/// shown here, so their fields point at one unused field.
fn subagent_selector_hooks(id: &str) -> SelectorHooks<State> {
    let pid = id.to_owned();
    let field = |f: fn(&mut State) -> &mut TextEdit| Rc::new(edit_access(f)) as Rc<dyn for<'a> Fn(&'a mut State) -> &'a mut TextEdit>;
    let unused = field(|s| &mut s.subagents_ui.unused_field);
    SelectorHooks {
        act: Rc::new(move |s: &mut State, act, tx: &mut Tx| s.subagent_selector_act(&pid, act, tx)),
        search_edit: field(|s| &mut s.subagents_ui.search),
        api_key_edit: unused.clone(),
        gateway_url_edit: unused.clone(),
        gateway_key_edit: unused.clone(),
        factory_key_edit: unused,
    }
}

/// The profile's model chip (`AgentModelSelector` on `ProfileRow`): the composer's pill and
/// panel over the profile's selector.
pub(crate) fn profile_chip(s: &State, t: &'static Tokens, p: &Object, all: &[Object]) -> El {
    let id = p["id"].as_str().unwrap_or_default();
    let spec = s.subagent_selector_spec(p, all);
    selector_chip(t, &spec, ChipRoom::ALL, &subagent_selector_hooks(id), State::subagents_close_picker)
}
