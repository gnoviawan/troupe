//! The composer's agent and model selector for a teammate: what somebody thinks with, what somebody
//! being hired will think with, and what one who looks around looks with. `model_picker` holds the
//! open panel; this says what it lists, what a pick changes, and how the fields that open it look.

use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet};

use client::link::Status;
use model::acp::Event;
use model::crew::CrewMemberView;
use model::crew_brain::{Brain, decides_asking};
use model::crew_initiative_settings::Setting;
use model::selector::{self as sel, AgentStatus, ModelStatus, StoredConfig, SupportedEntry, Unlisted};
use model::settings::subagents as rules;
use model::setup::agents::crew_name;
use rune::{El, Tx, row};
use serde_json::{Value, json};
use theme::Tokens;
use ui::composer::selector::{ChipRoom, PicksFor, SelectorAct, SelectorSpec, chip_words, selector_popover};

use super::about::{member_chat_id, usual_label};
use super::about_state::AboutTab;
use super::editor;
use super::hire_form::Editor;
use crate::State;
use crate::composer::AgentConfig;
use crate::composer_selector_view::{SelectorCtx, model_config_id};
use crate::model_picker::{BrainPick, Look, PickFor, picker_hooks};

/// The row that stands for no model.
pub(super) const USUAL: &str = "Its usual model";

/// Whose AI a picker shows.
struct Subject<'a> {
    brain: Brain,
    /// The teammate. None for a hire.
    member: Option<&'a CrewMemberView>,
    /// Code's pages say agent and use the agent's own name. Crew's say AI.
    in_code: bool,
}

impl Editor {
    /// What a hire will think with. Until something is picked, the options are the profile's that
    /// it copies.
    pub(super) fn brain(&self) -> Brain {
        let copied = || self.profile.as_ref().filter(|p| p.agent_id == self.agent).map(|p| p.options.clone());
        let options = self.options.clone().or_else(copied).unwrap_or_default();
        Brain { agent: self.agent.clone(), model: self.model.clone(), options }
    }

    fn take_brain(&mut self, brain: Brain) {
        self.agent = brain.agent;
        self.model = brain.model;
        self.options = Some(brain.options);
        self.agent_picked = true;
    }
}

impl State {
    fn crew_member(&self, id: &str) -> Option<&CrewMemberView> {
        self.crew.members.iter().find(|m| m.id == id)
    }

    /// `m` with the pick that is on its way to the computer.
    pub(super) fn with_brain_pick<'a>(&self, m: &'a CrewMemberView) -> Cow<'a, CrewMemberView> {
        let Some(pick) = self.model_picker.brains.get(&m.id) else { return Cow::Borrowed(m) };
        let mut shown = m.clone();
        shown.rest.insert("brain".to_owned(), pick.want.on(m)["brain"].take());
        Cow::Owned(shown)
    }

    fn pick_subject(&self, of: &PickFor) -> Option<Subject<'_>> {
        let member = match of {
            PickFor::Teammate(id) | PickFor::Looks(id) => Some(self.crew_member(id)?),
            PickFor::Hire => None,
            PickFor::Profile(_) => return None,
        };
        let Some(m) = member else {
            let hire = self.crew_ui.editor.as_ref().filter(|e| e.id.is_none())?;
            return Some(Subject { brain: hire.brain(), member, in_code: hire.in_code });
        };
        let mut brain = Brain::of(&self.with_brain_pick(m));
        if matches!(of, PickFor::Looks(_)) {
            brain.options.clear();
            brain.model = self.member_initiative(&m.id)?.model.unwrap_or_default();
        }
        Some(Subject { brain, member, in_code: false })
    }

    /// What `agent` is known to offer a teammate: their own chat's list while that runs on it, else
    /// what any chat of it showed or this device saved. What decides when it asks is not among it:
    /// that is "Before acting".
    fn offered(&self, agent: &str, member: Option<&CrewMemberView>, cwd: &str) -> (Vec<Value>, Option<Value>) {
        let own = member.and_then(|m| member_chat_id(self, m)).filter(|chat| self.chat_config_id(chat).as_deref() == Some(agent));
        let own = own.and_then(|chat| self.session.chat.acp.sessions.get(&chat));
        let options = own.and_then(|s| s.rest.get("configOptions")).and_then(Value::as_array).filter(|list| !list.is_empty());
        let (mut options, models) = match options {
            Some(options) => {
                let models = own.and_then(|s| s.rest.get("models")).filter(|models| !models.is_null());
                self.with_saved_list(options.clone(), models.cloned(), agent, cwd)
            }
            None => self.agent_known_options(agent, cwd),
        };
        options.retain(|option| {
            let words = |key: &str| option.get(key).and_then(Value::as_str).unwrap_or_default();
            words("category") != "mode" && !decides_asking(words("id"))
        });
        (options, models)
    }

    /// The selector of a teammate, of their looks or of the hire.
    pub(crate) fn teammate_ctx(&self, of: &PickFor) -> Option<SelectorCtx> {
        let Subject { mut brain, member, in_code } = self.pick_subject(of)?;
        let looks = matches!(of, PickFor::Looks(_));
        let agents: Vec<&AgentConfig> = self.session.composer.agents.iter().filter(|a| !looks || a.id == brain.agent).collect();
        let mut configs: Vec<StoredConfig> = agents
            .iter()
            .filter_map(|a| {
                let mut config = StoredConfig::from_value(&a.raw).or_else(|| StoredConfig::from_value(&json!({ "id": a.id })))?;
                config.name = if in_code { a.name.clone() } else { crew_name(&a.id, &a.name) };
                Some(config)
            })
            .collect();
        if looks && configs.is_empty() {
            // Brain says that it is gone, or the list of them is still being read.
            configs.extend(StoredConfig::from_value(&json!({ "id": brain.agent, "name": crew_name(&brain.agent, &brain.agent) })));
        }
        // Every AI here is one the computer has: none is installed or set up from this panel.
        let entries = configs.iter().map(ready).collect();
        let (cwd, _) = self.listing_place();
        let current = configs.iter().any(|config| config.id == brain.agent).then(|| brain.agent.clone());
        if current.is_none() {
            // The model of an AI that is gone is no model of another one.
            brain.model.clear();
        }
        let (mut options, models) = current.as_deref().map(|agent| self.offered(agent, member, &cwd)).unwrap_or_default();
        if looks {
            options.retain(|option| option.get("category").and_then(Value::as_str) == Some("model"));
        }
        let (options, models) = rules::with_saved_model(options, models, Some(&brain.model));
        let viewed = self.model_picker.panel_of(of).viewed_agent().map(str::to_owned).or_else(|| current.clone());
        let unlisted = viewed.and_then(|agent| self.unlisted(&agent, &configs, &cwd));
        let usual = sel::Usual { name: USUAL.to_owned(), picked: current.is_some() && brain.model.is_empty(), unlisted };
        let mut ctx = SelectorCtx {
            configs,
            entries,
            current,
            armed: None,
            options,
            models,
            modes: None,
            live: None,
            is_draft: true,
            cwd,
            pending: (!brain.model.is_empty()).then(|| json!({ "modelId": brain.model })),
            picks: brain.options.into_iter().map(|(id, value)| (id, json!(value))).collect(),
            picks_unacked: false,
            rejected: BTreeSet::new(),
            usual: Some(usual),
        };
        // The model is the brain's own field, and not one of its options too.
        if let Some(option) = model_config_id(ctx.catalog().as_ref()) {
            ctx.picks.remove(&option);
        }
        Some(ctx)
    }

    /// Why there is no list of `agent`'s models, once nothing is reading one.
    fn unlisted(&self, agent: &str, configs: &[StoredConfig], cwd: &str) -> Option<Unlisted> {
        let acp = &self.session.chat.acp;
        let catalogs = &self.session.composer.selector.catalogs;
        let known = sel::known_catalog(acp, catalogs, cwd, agent).is_some();
        if known || catalogs.reading.contains(agent) || acp.listing_models(agent, cwd) {
            return None;
        }
        let name = configs.iter().find(|config| config.id == agent).map(|config| config.name.as_str())?;
        if cwd.is_empty() {
            return Some(Unlisted { words: format!("The models of {name} show here after its first chat."), can_retry: false });
        }
        self.model_picker.asked.contains(agent).then(|| {
            let signed_out = self.sign_in_known(agent, name, None).filter(|known| known.missing.is_some());
            let words = signed_out.map_or_else(|| format!("{name} didn't list any models."), |known| format!("{}.", known.words));
            Unlisted { words, can_retry: true }
        })
    }

    /// Whether a chat of `agent` showed what there is to set, `ctx` being the selector of who uses
    /// it. One that showed only its models has nothing more.
    fn options_seen(&self, ctx: &SelectorCtx, agent: &str) -> bool {
        self.session.chat.acp.agent_options_cache.contains_key(agent)
            || ctx.options.iter().any(|option| option.get("category").and_then(Value::as_str) != Some("model"))
    }

    /// Whether the list of the AI in use is still to come.
    pub(crate) fn listing_status(&self, ctx: &SelectorCtx) -> ModelStatus {
        let has_models = ctx.controls().model_option.is_some() || ctx.catalog().is_some();
        ModelStatus { loading: !has_models && ctx.current.is_some(), ..ModelStatus::default() }
    }

    pub(crate) fn teammate_pick_locked(&self, of: &PickFor) -> bool {
        match of {
            PickFor::Teammate(_) => self.crew.read_only,
            PickFor::Hire => self.crew.read_only || self.crew_ui.editor.as_ref().is_none_or(|e| e.saving),
            PickFor::Looks(_) => self.ideas_locked(),
            PickFor::Profile(_) => false,
        }
    }

    /// The panel opened: the saved lists are read, and with no AI to show it starts on the one
    /// somebody new would get.
    pub(crate) fn teammate_picker_opened(&mut self, of: &PickFor) {
        let Some(ctx) = self.teammate_ctx(of) else { return };
        for config in &ctx.configs {
            self.read_catalog(&config.id);
        }
        if ctx.current.is_none() {
            let first = self.new_hire_agent_id();
            self.model_picker.panel.show(Some(first).filter(|id| !id.is_empty()));
        }
        log::info!("[crew] opened the AI and model picker");
    }

    /// Runs every poll: a pick goes out, a picker whose page went closes, and an AI whose models
    /// nobody knows lists them.
    pub(crate) fn model_picker_tick(&mut self) -> bool {
        let sent = self.brain_picks_tick();
        let Some(of) = self.model_picker.open.clone() else { return sent };
        if !self.picker_on_screen(&of) {
            self.picker_close();
            return true;
        }
        self.list_models_tick(&of) || sent
    }

    fn picker_on_screen(&self, of: &PickFor) -> bool {
        let about = |id: &str, tab: AboutTab| self.about_member_id().as_deref() == Some(id) && self.crew_ui.about_tab == tab;
        match of {
            PickFor::Profile(_) => self.overlays.is_open(crate::settings_view::APP),
            PickFor::Teammate(id) => about(id, AboutTab::Brain),
            PickFor::Looks(id) => about(id, AboutTab::Initiative),
            PickFor::Hire => self.crew_ui.editor.as_ref().is_some_and(|e| e.id.is_none()),
        }
    }

    /// An AI that is looked at for the first time starts once, silently, and lists what it has. So
    /// does the one in use when nobody saw how long it can think.
    fn list_models_tick(&mut self, of: &PickFor) -> bool {
        if matches!(of, PickFor::Profile(_)) || self.session.status != Status::Live {
            return false;
        }
        let Some(ctx) = self.teammate_ctx(of).filter(|ctx| !ctx.cwd.is_empty()) else { return false };
        let viewed = self.model_picker.panel.viewed_agent().map(str::to_owned);
        let Some(agent) = viewed.or_else(|| ctx.current.clone()).filter(|id| ctx.configs.iter().any(|c| c.id == *id)) else { return false };
        let seen = self.options_seen(&ctx, &agent);
        let acp = &self.session.chat.acp;
        let catalogs = &self.session.composer.selector.catalogs;
        let models = sel::known_catalog(acp, catalogs, &ctx.cwd, &agent).is_some();
        let in_use = ctx.current.as_deref() == Some(agent.as_str()) && !matches!(of, PickFor::Looks(_));
        let waits = catalogs.reading.contains(&agent) || acp.listing_models(&agent, &ctx.cwd);
        if (models && (seen || !in_use)) || waits || !self.model_picker.asked.insert(agent.clone()) {
            return false;
        }
        log::info!("[crew] starting an AI silently to list its models");
        let (_, project) = self.listing_place();
        // The panel says so when it can't list them for want of one.
        self.sign_in_read(&agent);
        self.acp_step(Event::ListAgentModels(agent, ctx.cwd, project));
        true
    }

    /// Try again over a list that could not load.
    pub(crate) fn teammate_retry_models(&mut self, of: &PickFor) {
        let Some(ctx) = self.teammate_ctx(of) else { return };
        let viewed = self.model_picker.panel.viewed_agent().map(str::to_owned);
        let Some(agent) = viewed.or(ctx.current) else { return };
        self.model_picker.asked.remove(&agent);
        self.list_models_tick(of);
    }

    /// A model picked, or the usual one: the AI, the model and the options that come with it are
    /// one change.
    pub(crate) fn teammate_pick_model(&mut self, of: &PickFor, config_id: Option<&str>, model: &str, values: Option<BTreeMap<String, String>>) {
        if self.teammate_pick_locked(of) {
            return;
        }
        let Some((ctx, subject)) = self.teammate_ctx(of).zip(self.pick_subject(of)) else { return };
        let Some(agent) = config_id.map(str::to_owned).or_else(|| ctx.current.clone()) else { return };
        let Some(agent) = ctx.configs.iter().find(|c| sel::same_config(Some(&c.id), Some(&agent))).map(|c| c.id.clone()) else { return };
        let mut next = subject.brain.picked(&agent, model, values.unwrap_or_default());
        let known = sel::known_catalog(&self.session.chat.acp, &self.session.composer.selector.catalogs, &ctx.cwd, &agent);
        if let Some(option) = model_config_id(known.as_ref().or(ctx.catalog().as_ref())) {
            next.options.remove(&option);
        }
        self.model_picker.panel.follow_pick();
        self.take_pick(of, next);
    }

    /// A value of one of the AI's options: how long it thinks, or what else it has.
    pub(crate) fn teammate_set_option(&mut self, of: &PickFor, option_id: &str, value: &str) {
        if self.teammate_pick_locked(of) || matches!(of, PickFor::Looks(_)) {
            return;
        }
        let Some((ctx, subject)) = self.teammate_ctx(of).zip(self.pick_subject(of)) else { return };
        if model_config_id(ctx.catalog().as_ref()).as_deref() == Some(option_id) {
            self.teammate_pick_model(of, None, value, None);
            return;
        }
        self.take_pick(of, subject.brain.with_option(option_id, value));
    }

    fn take_pick(&mut self, of: &PickFor, next: Brain) {
        match of {
            PickFor::Hire => {
                if let Some(e) = self.open_hire() {
                    e.take_brain(next);
                }
            }
            PickFor::Looks(id) => self.set_initiative(id, Setting::Model(Some(next.model).filter(|model| !model.is_empty()))),
            PickFor::Teammate(id) => {
                let sent = self.model_picker.brains.remove(id).and_then(|pick| pick.sent);
                self.model_picker.brains.insert(id.clone(), BrainPick { want: next, sent });
                self.brain_picks_tick();
            }
            PickFor::Profile(_) => {}
        }
    }

    /// Sends the newest pick of a teammate as soon as nothing else of the crew is on its way. One
    /// that was answered is over: the teammate shows what the computer has, and a refusal has said
    /// so in a toast.
    fn brain_picks_tick(&mut self) -> bool {
        if self.crew_ui.mutation_pending || self.model_picker.brains.is_empty() {
            return false;
        }
        let live = self.session.status == Status::Live;
        let mut next = None;
        for (id, pick) in std::mem::take(&mut self.model_picker.brains) {
            // The link closed on the one before, and a toast said so.
            let cut_off = pick.sent.is_some() && !live;
            let waits = !self.crew.read_only && !cut_off && pick.sent.as_ref() != Some(&pick.want);
            let record = self.crew_member(&id).filter(|m| waits && Brain::of(m) != pick.want).map(|m| pick.want.on(m));
            let Some(record) = record else { continue };
            if next.is_none() {
                let sent = Some(pick.want.clone());
                next = Some((id.clone(), record));
                self.model_picker.brains.insert(id, BrainPick { want: pick.want, sent });
            } else {
                self.model_picker.brains.insert(id, pick);
            }
        }
        if let Some((id, record)) = next {
            self.upsert_about_member(&id, record);
        }
        true
    }

    /// The chip and the panel of a teammate's picker.
    pub(super) fn teammate_spec(&self, of: &PickFor, phone: bool) -> Option<SelectorSpec<'_>> {
        let ctx = self.teammate_ctx(of)?;
        let Subject { brain, member, in_code } = self.pick_subject(of)?;
        let options_known = !matches!(of, PickFor::Looks(_)) && self.options_seen(&ctx, &brain.agent);
        // The teammate's own chat knows which one the usual model is.
        let named = member.filter(|_| ctx.current.is_some() && brain.model.is_empty() && matches!(of, PickFor::Teammate(_)));
        let look = Look {
            model_words: named.map(|m| usual_label(self, &self.with_brain_pick(m))),
            opens_below: true,
            phone,
            touch: !phone && ui::pointer::coarse(),
            disabled: self.teammate_pick_locked(of),
            picks_for: Some(PicksFor { crew_words: !in_code, options_known }),
            ..Look::default()
        };
        Some(self.picker_spec(of, &ctx, look))
    }

    /// The phone's sheet: its title, and what it lists.
    pub(crate) fn teammate_sheet(&self, of: &PickFor) -> Option<(String, SelectorSpec<'_>)> {
        let name = || self.pick_subject(of).and_then(|subject| subject.member).map(|m| m.name.as_str());
        let title = match of {
            PickFor::Teammate(_) => format!("What {} thinks with", name()?),
            PickFor::Looks(_) => format!("What {} looks with", name()?),
            PickFor::Hire => editor::BRAIN.to_owned(),
            PickFor::Profile(_) => return None,
        };
        Some((title, self.teammate_spec(of, true)?))
    }
}

/// `config` as an agent that is installed and set up.
fn ready(config: &StoredConfig) -> SupportedEntry {
    SupportedEntry {
        id: sel::aliases::canonical_agent_id(&config.id).to_owned(),
        config_id: config.id.clone(),
        agent_name: config.name.clone(),
        version: String::new(),
        description: String::new(),
        config: Some(config.clone()),
        status: AgentStatus::Ready,
        installable: false,
        runtime_launcher: None,
        unavailable_reason: None,
        installed_version: None,
        external_version: None,
    }
}

/// What a field that opens the picker says of the pick: the model, the effort and the arrow, in
/// the words of the composer's chip.
pub(super) fn pick_words(t: &Tokens, spec: &SelectorSpec<'_>) -> El {
    row().min_w(0.0).gap(6.0).items_center().justify_end().children(chip_words(t, spec, ChipRoom::ALL))
}

/// "Opus · High": the pick on one line of its own.
pub(super) fn pick_line(spec: &SelectorSpec<'_>) -> String {
    std::iter::once(&spec.pill_label).chain(&spec.effort_name).cloned().collect::<Vec<_>>().join(" · ")
}

/// `line` as the way into the picker of `of`. The whole of it presses: the panel opens under it,
/// and on a phone the sheet does.
pub(super) fn opens(t: &'static Tokens, of: &PickFor, spec: &SelectorSpec<'_>, line: El, label: String, phone: bool) -> El {
    let c = &t.colors;
    let hooks = picker_hooks(of);
    let act = if phone { SelectorAct::OpenSheet } else { SelectorAct::Open(!spec.open) };
    let line = line.role("button").label(label).focusable(!spec.disabled).focus_ring(2.0, -2.0, c.focus_ring);
    let line = if spec.disabled {
        line.disabled(true)
    } else {
        let on = hooks.act.clone();
        line.hover(c.row_hover).press(c.row_hover).on_press(move |s: &mut State, tx: &mut Tx| on(s, act.clone(), tx))
    };
    if phone { line } else { selector_popover(t, spec, line, &hooks, State::picker_close) }
}

#[cfg(test)]
#[path = "ai_pick_tests.rs"]
mod tests;
