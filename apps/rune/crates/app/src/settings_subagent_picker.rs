//! A sub-agent profile's model chip and Mode row (`use-profile-picker.ts`, `ProfileRow.tsx`):
//! the agent's last known options (a warm prepare in the open project, the options cache, else
//! its saved model list) with the profile's saved model and mode on top. Picks save the
//! profile; another agent's model moves the profile to that agent. Opening the chip or
//! expanding the profile prepares the agent silently, as the launcher does, so its live models
//! and modes load. What the panel itself does is `model_picker`'s.

use std::collections::{BTreeMap, BTreeSet};
use std::rc::Rc;

use model::acp::{Event, PrepareOptions, PrepareRequest};
use model::selector::{self as sel, ModelStatus, PrepareError};
use model::settings::subagents::{self as rules, Object};
use rune::{El, row, text};
use serde_json::{Value, json};
use theme::Tokens;
use ui::composer::controls::{ControlAct, ModeRow, ModeView, OnControl, mode_chip};
use ui::composer::selector::{ChipRoom, SelectorSpec, selector_chip};
use ui::overlay::Placement;
use ui::type_::TEXT_XS;
use ui::Button;

use crate::State;
use crate::composer_selector_view::{SelectorCtx, model_config_id};
use crate::model_picker::{Look, PickFor, picker_hooks};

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
        let (cwd, _) = self.listing_place();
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
        let (cwd, project) = self.listing_place();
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
        let (cwd, project) = self.listing_place();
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
        let open = match &self.model_picker.open {
            Some(PickFor::Profile(id)) => Some(id),
            _ => None,
        };
        let ids: Vec<String> = self.subagents_ui.expanded.iter().chain(open).cloned().collect();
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
        let (cwd, _) = self.listing_place();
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

    /// The model chip's panel opened: it prepares the agent and reads the lists.
    pub(crate) fn subagent_picker_opened(&mut self, id: &str) {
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
    pub(crate) fn subagent_selector_ctx(&self, profile: &Object, all: &[Object]) -> SelectorCtx {
        let agent = profile["agentId"].as_str().unwrap_or_default();
        let (cwd, _) = self.listing_place();
        let configs = self.stored_configs();
        let tabs: Vec<String> = self.subagent_tabs(profile, all).into_iter().map(|(id, _)| id).collect();
        let entries = sel::resolve_catalog_entries(self.session.composer.selector.acp_catalog.as_ref(), &configs)
            .into_iter()
            .filter(|e| tabs.contains(&sel::armable_config_id(e, &configs).unwrap_or_else(|| e.config_id.clone())))
            .collect();
        let saved_model = profile.get("model").and_then(Value::as_str).filter(|m| !m.is_empty());
        let (options, models) = self.agent_known_options(agent, &cwd);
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
            usual: None,
        }
    }

    /// The profile's model-list state (`useProfilePicker`'s `modelStatus`): loading while its
    /// agent starts with no list known, the start's error with Try again (stale over a known
    /// list), "Open a project to load models" with no project and no list. No sign-in.
    pub(crate) fn subagent_model_status(&self, ctx: &SelectorCtx) -> ModelStatus {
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
        let of = PickFor::Profile(profile["id"].as_str().unwrap_or_default().to_owned());
        let agent_name = profile.get("agentName").and_then(Value::as_str).map(str::to_owned);
        self.picker_spec(&of, &self.subagent_selector_ctx(profile, all), Look { agent_name, ..Look::default() })
    }

    /// The profile named `id` and its selector.
    pub(crate) fn subagent_picker_ctx(&self, id: &str) -> Option<(Object, SelectorCtx)> {
        let view = self.subagents_view()?;
        let all = rules::profiles_of(&view);
        let profile = all.iter().find(|p| p["id"] == json!(id))?.clone();
        let ctx = self.subagent_selector_ctx(&profile, &all);
        Some((profile, ctx))
    }

    /// Try again over a list that could not load.
    pub(crate) fn subagent_retry_models(&mut self, id: &str) {
        let Some((_, ctx)) = self.subagent_picker_ctx(id) else { return };
        if let Some(agent) = ctx.current.as_deref()
            && !ctx.cwd.is_empty()
            && self.session.chat.acp.prepare_status(agent, &ctx.cwd).error.is_some()
        {
            self.subagents_prepare(agent, true);
        }
    }

    /// The profile moves to `agent` with its defaults, and the panel shows that agent's models,
    /// loading them.
    pub(crate) fn subagent_move_to(&mut self, id: &str, agent: &str) {
        let Some((profile, _)) = self.subagent_picker_ctx(id) else { return };
        if profile["agentId"] != json!(agent) {
            log::info!("[subagents] a profile moved to another agent");
            self.subagents_edit(id, &rules::with_agent(agent, None));
        }
        self.subagents_prepare(agent, false);
    }

    /// A model picked (`pick`): on the profile's agent it saves the model with its values
    /// (`onSetModel`); on another agent's tab it moves the profile there with that model and
    /// its values (`onSelectAgentWithModel`). The panel stays open, as the composer's does.
    pub(crate) fn subagent_pick_model(&mut self, id: &str, config_id: Option<&str>, model: &str, values: Option<BTreeMap<String, String>>) {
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
        self.model_picker.panel.follow_pick();
        self.subagents_prepare(&target, false);
    }

    /// An option set on the profile (`onSetConfig`): the model's own option saves as the model;
    /// any other joins its saved config values.
    pub(crate) fn subagent_set_option(&mut self, id: &str, option_id: &str, value: &str) {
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

/// The profile's model chip (`AgentModelSelector` on `ProfileRow`): the composer's pill and
/// panel over the profile's selector.
pub(crate) fn profile_chip(s: &State, t: &'static Tokens, p: &Object, all: &[Object]) -> El {
    let of = PickFor::Profile(p["id"].as_str().unwrap_or_default().to_owned());
    selector_chip(t, &s.subagent_selector_spec(p, all), ChipRoom::ALL, &picker_hooks(&of), State::picker_close)
}
