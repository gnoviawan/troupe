//! A sub-agent profile's model chip and Mode row (`use-profile-picker.ts`, `ProfileRow.tsx`):
//! the agent's last known options (a warm prepare in the open project, the options cache, else
//! its saved model list) with the profile's saved model and mode on top. Picks save the
//! profile; another agent's model moves the profile to that agent. Opening the chip or
//! expanding the profile prepares the agent silently, as the launcher does, so its live models
//! and modes load.

use std::rc::Rc;

use model::acp::{Event, PrepareOptions, PrepareRequest};
use model::selector::{self as sel, ChoiceSection, PrepareError};
use model::settings::subagents::{self as rules, Object};
use rune::{El, col, row, text};
use serde_json::{Value, json};
use theme::Tokens;
use ui::composer::controls::{ControlAct, ModeRow, ModeView, OnControl, mode_chip};
use ui::overlay::{Menu, MenuItem};
use ui::type_::sans;
use ui::Button;

use crate::State;
use crate::composer_selector_view::{SelectorCtx, model_config_id, option_sections};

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

    /// An agent's known model list.
    pub(crate) fn subagent_catalog(&self, agent: &str) -> Option<sel::ModelCatalog> {
        let (cwd, _) = self.subagents_place();
        sel::known_catalog(&self.session.chat.acp, &self.session.composer.selector.catalogs, &cwd, agent)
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

    /// An agent's known config options (Thinking, Fast mode, …): its warm session's, else the
    /// options cache's, as `composerOptionControls` reads them (`useProfilePicker`'s `effective`).
    fn subagent_options(&self, agent: &str) -> Vec<Value> {
        let (cwd, _) = self.subagents_place();
        let acp = &self.session.chat.acp;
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

/// One of an agent's session options as React's footer draws it (`SegmentedTrack`): its name,
/// then a segment per value with the current one raised. The profile's rows live inside the
/// model menu, which draws `Menu::custom` content as given.
///
/// More than four values do not fit one track (React switches to `SelectTrack`), so those list
/// their values under the name instead.
fn option_track(t: &'static Tokens, profile: &str, section: &ChoiceSection) -> Option<El> {
    let ChoiceSection::Radio { option_id, label, value, choices, .. } = section else { return None };
    if choices.is_empty() {
        return None;
    }
    let c = &t.colors;
    let key = format!("subagent-option-{profile}-{option_id}");
    let current = |choice: &sel::OptionChoice| value.as_deref() == Some(choice.value.as_str());
    if choices.len() > 4 {
        let mut list = col()
            .key(key.clone())
            .role("radiogroup")
            .label(label.clone())
            .w_full()
            .gap(2.0)
            .child(text(label.clone()).font(sans(12.0, 500.0, 16.0)).color(c.muted_foreground).single_line().truncate().px(6.0).py(2.0));
        for choice in choices {
            let picked = current(choice);
            let (pid, oid, val) = (profile.to_owned(), option_id.clone(), choice.value.clone());
            let mut item = row()
                .key(format!("{key}-{}", choice.value))
                .role("radio")
                .label(choice.name.clone())
                .checked(picked)
                .w_full()
                .min_h(28.0)
                .px(8.0)
                .gap(8.0)
                .items_center()
                .radius(6.0)
                .hover(c.foreground.alpha(0.06))
                .focusable(true)
                .child(text(choice.name.clone()).font(sans(12.0, 400.0, 16.0)).color(c.foreground).single_line().truncate());
            if picked {
                item = item.fill(c.foreground.alpha(0.10));
            }
            list = list.child(item.on_press(move |s: &mut State| s.subagents_pick_option(&pid, &oid, &val)));
        }
        return Some(list);
    }
    let mut track = row()
        .key(key.clone())
        .role("radiogroup")
        .label(label.clone())
        .w_full()
        .h(32.0)
        .gap(2.0)
        .padding(2.0)
        .radius(8.0)
        .fill(c.muted.alpha(0.6))
        .items_center()
        .child(text(label.clone()).font(sans(12.0, 400.0, 16.0)).color(c.muted_foreground).single_line().truncate().px(6.0));
    for choice in choices {
        let picked = current(choice);
        let (pid, oid, val) = (profile.to_owned(), option_id.clone(), choice.value.clone());
        let mut segment = row()
            .key(format!("{key}-{}", choice.value))
            .role("radio")
            .label(choice.name.clone())
            .checked(picked)
            .h_full()
            .grow(1.0)
            .min_w(0.0)
            .center()
            .radius(6.0)
            .focusable(true)
            .child(text(choice.name.clone()).font(sans(12.0, 400.0, 16.0)).color(if picked { c.foreground } else { c.muted_foreground }).single_line().truncate());
        if picked {
            segment = segment.fill(c.foreground.alpha(0.10));
        }
        track = track.child(segment.on_press(move |s: &mut State| s.subagents_pick_option(&pid, &oid, &val)));
    }
    Some(track)
}

/// An on/off session option as a switch row (`BooleanOptionRow`) whose pick saves `next`.
fn option_switch(profile: &str, section: &ChoiceSection, next: Option<String>) -> Option<MenuItem> {
    let ChoiceSection::Toggle { option_id, label, checked, .. } = section else { return None };
    let next = next?;
    let (pid, oid) = (profile.to_owned(), option_id.clone());
    Some(MenuItem::new(label.clone()).switch(*checked).on_select(move |s: &mut State| s.subagents_pick_option(&pid, &oid, &next)))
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
    // The composer's own option sections, over a profile that has no session: its agent's
    // options with its saved values on top, its modes (which hide a mode-kind option the Mode
    // row already offers), and nothing rejected.
    let ctx = SelectorCtx {
        configs: Vec::new(),
        entries: Vec::new(),
        current: Some(own.clone()),
        armed: None,
        options,
        models: None,
        modes: s.subagent_modes(&own),
        live: None,
        is_draft: true,
        cwd: String::new(),
        pending: None,
        picks: serde_json::Map::new(),
        picks_unacked: false,
        rejected: std::collections::BTreeSet::new(),
    };
    let controls = ctx.controls();
    let (edit, rest) = option_sections(&ctx);
    let thinking = controls.thought_level.as_ref().and_then(|option| {
        let current = sel::stored_config_value(option)?;
        sel::flatten_config_option_values(option).into_iter().find(|choice| choice.value == current).map(|choice| (current, choice.name))
    });
    let open = s.subagents_ui.model_menu.as_deref() == Some(id.as_str());
    let base = name.clone().unwrap_or_else(|| agent_name.to_owned());
    // `AgentModelSelector`'s pill: the model, then the effort in its own span and no dot, and
    // both in the accessible name (`[modelName, effortName, agent.aria].join('. ')`).
    let aria = thinking.as_ref().map_or_else(|| format!("Model for {id}: {base}"), |(_, effort)| format!("Model for {id}: {base}. {effort}"));
    let mut words = row()
        .gap(6.0)
        .items_center()
        .min_w(0.0)
        .child(text(base.clone()).font(sans(12.0, 400.0, 16.0)).color(c.muted_foreground).single_line().truncate().min_w(0.0));
    // The effort sits in its own span beside a model name, as the pill's `modelName && effortName` does.
    if name.is_some()
        && let Some((_, effort)) = thinking.as_ref()
    {
        words = words.child(text(effort.clone()).font(sans(12.0, 400.0, 16.0)).color(c.muted_foreground).single_line());
    }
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
        .child(words)
        .on_press(move |s: &mut State| s.subagents_model_menu(&toggle, !open));
    // React's panel is `w-80`: its footer tracks need the room.
    let mut menu = Menu::new(format!("subagent-model-menu-{id}")).width(320.0).open(open).name(format!("Models for {id}")).on_close(|s: &mut State| s.subagents_ui.model_menu = None);
    if choices.is_empty() {
        let (cwd, _) = s.subagents_place();
        let status = s.session.chat.acp.prepare_status(&own, &cwd);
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
    // React's footer rows (`SelectorFooter`): the options that are not the model or the effort
    // come first, each a track of its values (an on/off option is a switch row), then the
    // Thinking levels and Fast mode.
    let mut generic = col().key(format!("subagent-options-{id}")).w_full().gap(4.0);
    let mut any_generic = false;
    for section in edit.iter().filter(|section| section.id() == "context").chain(rest.iter()) {
        if let Some(track) = option_track(t, &id, section) {
            generic = generic.child(track);
            any_generic = true;
        }
    }
    if any_generic {
        menu = menu.separator().custom(generic);
    }
    // A rest toggle is a boolean-typed option, so its other value is the other boolean.
    for section in rest.iter() {
        let next = match section {
            ChoiceSection::Toggle { checked, .. } => Some((!*checked).to_string()),
            _ => None,
        };
        if let Some(item) = option_switch(&id, section, next) {
            menu = menu.item(item);
        }
    }
    if let Some(section) = edit.iter().find(|section| section.id() == "thinking")
        && let Some(track) = option_track(t, &id, section)
    {
        menu = menu.separator().custom(track);
    }
    // Fast mode may be a select of on/off values (`oppositeFastModeValue`), not only a boolean.
    for section in edit.iter().filter(|section| section.id() == "fast") {
        let next = controls.fast_mode.as_ref().and_then(|option| sel::opposite_fast_mode_value(option, None));
        if let Some(item) = option_switch(&id, section, next) {
            menu = menu.item(item);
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
