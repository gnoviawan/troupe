//! A sub-agent profile's model chip and Mode row (`use-profile-picker.ts`, `ProfileRow.tsx`):
//! the agent's last known options (a warm prepare in the open project, the options cache, else
//! its saved model list) with the profile's saved model and mode on top. Picks save the
//! profile; another agent's model moves the profile to that agent. Opening the chip or
//! expanding the profile prepares the agent silently, as the launcher does, so its live models
//! and modes load.

use std::rc::Rc;

use model::acp::{Event, PrepareOptions, PrepareRequest};
use model::selector::{self as sel, PrepareError};
use model::settings::subagents::{self as rules, Object};
use rune::{El, row, text};
use serde_json::{Value, json};
use theme::Tokens;
use ui::composer::controls::{ControlAct, ModeRow, ModeView, OnControl, mode_chip};
use ui::overlay::{Menu, MenuItem};
use ui::type_::sans;
use ui::Button;

use crate::State;
use crate::composer_selector_view::model_config_id;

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
        self.composer
            .agents
            .iter()
            .filter(|a| if pinned { a.id == own } else { launchable(&a.id) })
            .map(|a| (a.id.clone(), a.name.clone()))
            .collect()
    }

    /// An agent's known model list.
    pub(crate) fn subagent_catalog(&self, agent: &str) -> Option<sel::ModelCatalog> {
        let (cwd, _) = self.subagents_place();
        sel::known_catalog(&self.chat.acp, &self.composer.selector.catalogs, &cwd, agent)
    }

    /// An agent's known modes: its warm session's, else the options cache's, else its saved list's.
    fn subagent_modes(&self, agent: &str) -> Option<Value> {
        let (cwd, _) = self.subagents_place();
        let acp = &self.chat.acp;
        let usable = |m: &&Value| m.get("availableModes").and_then(Value::as_array).is_some_and(|a| !a.is_empty());
        let prepared = (!cwd.is_empty())
            .then(|| acp.prepared_sessions.get(&model::acp::State::prepare_key(agent, &cwd)))
            .flatten()
            .and_then(|sid| acp.sessions.get(sid))
            .and_then(|s| s.rest.get("modes"))
            .filter(usable);
        let cached = || acp.agent_options_cache.get(agent).and_then(|c| c.get("modes")).filter(usable);
        let saved = || self.composer.selector.catalogs.by_config.get(agent).and_then(Option::as_ref).and_then(|c| c.get("modes")).filter(usable);
        prepared.or_else(cached).or_else(saved).cloned()
    }

    /// An agent's known config options (Thinking, Fast mode, …): its warm session's, else the
    /// options cache's, as `composerOptionControls` reads them (`useProfilePicker`'s `effective`).
    fn subagent_options(&self, agent: &str) -> Vec<Value> {
        let (cwd, _) = self.subagents_place();
        let acp = &self.chat.acp;
        let prepared = (!cwd.is_empty())
            .then(|| acp.prepared_sessions.get(&model::acp::State::prepare_key(agent, &cwd)))
            .flatten()
            .and_then(|sid| acp.sessions.get(sid))
            .and_then(|s| s.rest.get("configOptions"))
            .and_then(Value::as_array);
        prepared
            .or_else(|| acp.agent_options_cache.get(agent).and_then(|c| c.get("configOptions")).and_then(Value::as_array))
            .cloned()
            .unwrap_or_default()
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
        if cwd.is_empty() || !self.composer.agents.iter().any(|a| a.id == agent) {
            return;
        }
        let status = self.chat.acp.prepare_status(agent, &cwd);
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
        let status = self.chat.acp.prepare_status(agent, &cwd);
        let acp = &self.chat.acp;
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
        self.chat.acp.prepare_chat_errors.insert(key, json!({ "category": "exited", "label": AGENT_GONE, "detail": AGENT_GONE_DETAIL }));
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
        let status = self.chat.acp.prepare_status(agent, &cwd);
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

    /// A model picked in the chip's menu: on the profile's own agent it saves the model; on
    /// another agent it moves the profile there with that model.
    pub(crate) fn subagents_pick_model(&mut self, id: &str, agent: &str, model: &str) {
        self.subagents_ui.model_menu = None;
        let Some(profile) = self.subagents_profile(id) else { return };
        let option = model_config_id(self.subagent_catalog(agent).as_ref());
        log::info!("[subagents] a profile picked a model");
        if profile["agentId"] == json!(agent) {
            let pairs = rules::with_model(&rules::stored(&profile), model, option.as_deref());
            self.subagents_edit(id, &pairs);
            return;
        }
        let mut values = Object::new();
        if let Some(option) = option {
            values.insert(option, json!(model));
        }
        self.subagents_edit(id, &rules::with_agent(agent, Some((model, values))));
    }

    /// Another agent picked with no model: the profile moves to it with that agent's defaults.
    pub(crate) fn subagents_pick_agent(&mut self, id: &str, agent: &str) {
        self.subagents_ui.model_menu = None;
        if self.subagents_profile(id).is_some_and(|p| p["agentId"] != json!(agent)) {
            log::info!("[subagents] a profile moved to another agent");
            self.subagents_edit(id, &rules::with_agent(agent, None));
        }
    }

    /// A Thinking level or Fast mode picked for the profile (`onSetConfig`): its saved config
    /// values gain this option, the profile's model and mode stay.
    pub(crate) fn subagents_pick_option(&mut self, id: &str, option_id: &str, value: &str) {
        self.subagents_ui.model_menu = None;
        let Some(profile) = self.subagents_profile(id) else { return };
        log::info!("[subagents] a profile picked an option");
        let values = rules::with_option(&profile, option_id, value);
        self.subagents_edit(id, &[("configOptions", Value::Object(values))]);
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

fn models_of(catalog: Option<&sel::ModelCatalog>) -> Vec<(String, String)> {
    catalog.map(|c| c.options.iter().map(|m| (m.value.clone(), m.name.clone())).collect()).unwrap_or_default()
}

/// The profile's model chip (`AgentModelSelector` on the profile row): the saved model with its
/// Thinking level, a menu of its agent's models, the agent's Thinking levels and Fast mode,
/// then each other agent's.
pub(crate) fn model_chip(s: &State, t: &'static Tokens, p: &Object, all: &[Object], agent_name: &str, layer: &mut Vec<El>) -> El {
    let c = &t.colors;
    let id = p["id"].as_str().unwrap_or_default().to_owned();
    let own = p["agentId"].as_str().unwrap_or_default().to_owned();
    let saved = p.get("model").and_then(Value::as_str);
    let own_catalog = s.subagent_catalog(&own);
    let current = saved.map(str::to_owned).or_else(|| own_catalog.as_ref().and_then(|c| c.current_value.clone()));
    let choices = rules::with_saved_model(models_of(own_catalog.as_ref()), saved);
    let name = current.as_deref().map(|m| choices.iter().find(|(v, _)| v == m).map_or(m, |(_, n)| n.as_str()).to_owned());
    // `useProfilePicker`'s `effective`: the agent's options with the profile's saved values on
    // top, so a saved Thinking level or Fast mode shows before the agent lists it again.
    let saved_values = p.get("configOptions").and_then(Value::as_object).cloned().unwrap_or_default();
    let options = rules::with_saved_options(s.subagent_options(&own), &saved_values);
    let controls = sel::composer_option_controls(None, None, &options);
    let thinking = controls.thought_level.as_ref().and_then(|option| {
        let current = sel::stored_config_value(option)?;
        sel::flatten_config_option_values(option).into_iter().find(|choice| choice.value == current).map(|choice| (current, choice.name))
    });
    let open = s.subagents_ui.model_menu.as_deref() == Some(id.as_str());
    let base = name.clone().unwrap_or_else(|| agent_name.to_owned());
    let label = thinking.as_ref().map_or_else(|| base.clone(), |(_, effort)| format!("{base} · {effort}"));
    let aria = thinking.as_ref().map_or_else(|| format!("Model for {id}: {base}"), |(_, effort)| format!("Model for {id}: {base}. Thinking {effort}"));
    let toggle = id.clone();
    let trigger = row()
        .key("model-chip")
        .role("button")
        .label(aria)
        .h(28.0)
        .px(8.0)
        .gap(6.0)
        .items_center()
        .radius(8.0)
        .hover(c.foreground.alpha(0.06))
        .child(text(label).font(sans(12.0, 400.0, 16.0)).color(c.muted_foreground).single_line().truncate())
        .on_press(move |s: &mut State| s.subagents_model_menu(&toggle, !open));
    let mut menu = Menu::new(format!("subagent-model-menu-{id}")).width(260.0).open(open).name(format!("Models for {id}")).on_close(|s: &mut State| s.subagents_ui.model_menu = None);
    if choices.is_empty() {
        let (cwd, _) = s.subagents_place();
        let status = s.chat.acp.prepare_status(&own, &cwd);
        let words = if cwd.is_empty() {
            NO_PROJECT.to_owned()
        } else if let Some(e) = status.error.as_ref() {
            PrepareError::from_value(e).map_or_else(|| "Could not start the agent".to_owned(), |e| e.label)
        } else if status.prepared && !status.preparing {
            "This agent lists no models.".to_owned()
        } else {
            "Loading models…".to_owned()
        };
        menu = menu.item(MenuItem::new(words).disabled(true));
        if status.error.is_some() {
            let agent = own.clone();
            menu = menu.item(MenuItem::new("Try again").on_select(move |s: &mut State| s.subagents_prepare(&agent, true)));
        }
    }
    for (value, model_name) in choices {
        let (pid, agent) = (id.clone(), own.clone());
        let picked = current.as_deref() == Some(value.as_str());
        menu = menu.item(MenuItem::new(model_name).checked(picked).on_select(move |s: &mut State| s.subagents_pick_model(&pid, &agent, &value)));
    }
    if let Some(option) = controls.thought_level.as_ref() {
        let option_id = option.get("id").and_then(Value::as_str).unwrap_or("thought_level").to_owned();
        let current = sel::stored_config_value(option);
        let mut flyout = Menu::new(format!("subagent-thinking-menu-{id}")).width(200.0).name("Thinking");
        for choice in sel::flatten_config_option_values(option) {
            let (pid, oid, value) = (id.clone(), option_id.clone(), choice.value.clone());
            flyout = flyout.item(
                MenuItem::new(choice.name)
                    .checked(current.as_deref() == Some(choice.value.as_str()))
                    .on_select(move |s: &mut State| s.subagents_pick_option(&pid, &oid, &value)),
            );
        }
        let heading = thinking.as_ref().map_or_else(|| "Thinking".to_owned(), |(_, effort)| format!("Thinking · {effort}"));
        menu = menu.separator().item(MenuItem::new(heading).submenu(flyout));
    }
    if let Some(option) = controls.fast_mode.as_ref() {
        let on = sel::is_fast_mode_enabled(option, None);
        if let Some(next) = sel::opposite_fast_mode_value(option, None) {
            let option_id = option.get("id").and_then(Value::as_str).unwrap_or_default().to_owned();
            let (pid, oid) = (id.clone(), option_id);
            menu = menu.item(
                MenuItem::new("Fast mode")
                    .switch(on)
                    .on_select(move |s: &mut State| s.subagents_pick_option(&pid, &oid, &next)),
            );
        }
    }
    for (agent, name) in s.subagent_tabs(p, all).into_iter().filter(|(a, _)| *a != own) {
        menu = menu.separator();
        let (pid, to) = (id.clone(), agent.clone());
        menu = menu.item(MenuItem::new(format!("Use {name}")).on_select(move |s: &mut State| s.subagents_pick_agent(&pid, &to)));
        for (value, model_name) in models_of(s.subagent_catalog(&agent).as_ref()) {
            let (pid, to) = (id.clone(), agent.clone());
            menu = menu.item(MenuItem::new(format!("{name} · {model_name}")).on_select(move |s: &mut State| s.subagents_pick_model(&pid, &to, &value)));
        }
    }
    menu.build(t, layer, trigger)
}

/// The Mode row's body (`ModeFieldControl`).
pub(crate) fn mode_field(s: &State, t: &'static Tokens, p: &Object, agent_name: &str, layer: &mut Vec<El>) -> Vec<El> {
    let c = &t.colors;
    let id = p["id"].as_str().unwrap_or_default().to_owned();
    let note = |words: &str| text(words.to_owned()).key("mode-note").font(sans(12.0, 400.0, 16.0)).color(c.muted_foreground).pt(8.0).wrap();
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
            };
            let on: OnControl<State> = Rc::new(move |s: &mut State, act| s.subagents_mode_act(&id, act));
            vec![row().key("mode-field").child(mode_chip(t, "subagent-profile", &view, false, &on, layer))]
        }
        ModeField::Loading => vec![note("Loading modes…")],
        ModeField::None => vec![note("This agent has no modes.")],
        ModeField::Error(label, retry) => {
            let mut out = row().key("mode-error").gap(8.0).items_center().flex_wrap().child(text(label).font(sans(12.0, 400.0, 16.0)).color(c.destructive));
            if retry {
                let agent = p["agentId"].as_str().unwrap_or_default().to_owned();
                out = out.child(Button::new("Try again").size(ui::ButtonSize::Sm).build(t).key("mode-retry").on_press(move |s: &mut State| s.subagents_prepare(&agent, true)));
            }
            vec![out]
        }
    }
}
