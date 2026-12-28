//! The agent step's Agent and Model pickers (`AgentPicker`, `ModelPicker` in
//! `canvas/inspector/AgentForm.tsx`, `useKnownAgents` and `useAgentModels` in `sources.ts`).
//! The agents are listed from `/api/automation-agents` each time an agent step opens in the
//! inspector; a model list is what the agent's chats last reported, live or saved on this
//! device. Picking another agent clears the model, as React does.

use client::http::HttpError;
use model::automations::agents::{Choice, KnownAgents, Picker, agent_picker, model_picker, models_of, picked_agent, picked_model};
use model::automations::routes::Call;
use model::automations::{KnownAgent, NodeSpec};
use rune::{El, col, row, text};
use serde_json::Value;
use theme::Tokens;
use ui::overlay::Select;
use ui::type_::{TEXT_XS, TEXT_XS_MEDIUM};
use ui::{Button, ButtonSize, ButtonVariant};

use crate::State;
use crate::automation_editor::EditorUi;
use crate::automations::{AutoFetch, decode};

const AGENT_MENU: &str = "automation-agent";
const MODEL_MENU: &str = "automation-model";

/// `useKnownAgents`' result and the request it answers.
#[derive(Debug, Default)]
pub struct AgentsUi {
    pub known: KnownAgents,
    request: u64,
}

impl State {
    /// `useKnownAgents`: list the agents again, as a form that mounts does. The agent's saved
    /// model list is read from this device too, so the model picker has its options.
    pub(crate) fn agents_load(&mut self) {
        self.session.automations.agents.known = KnownAgents::Loading;
        let request = self.session.automations.next();
        self.session.automations.agents.request = request;
        log::info!("[automations] listing the agents");
        self.automation_send(Call::ListAgents, AutoFetch::Agents { request });
    }

    /// The reply to [`Self::agents_load`]; a superseded one is dropped.
    pub(crate) fn agents_replied(&mut self, request: u64, result: Result<Value, HttpError>) {
        if request != self.session.automations.agents.request {
            return;
        }
        self.session.automations.agents.known = match decode::<Vec<KnownAgent>>("list_agents", result) {
            Ok(agents) => {
                log::info!("[automations] listed {} agents", agents.len());
                KnownAgents::Ready(agents)
            }
            Err(error) => KnownAgents::Failed(error),
        };
    }

    /// The models of `agent_id`: its chats' live list when there is one, else the saved one.
    pub(crate) fn agent_models(&self, agent_id: &str) -> Vec<Choice> {
        let live = self.session.chat.acp.agent_options_cache.get(agent_id).and_then(|entry| entry.get("models"));
        let saved = self
            .session.composer
            .selector
            .catalogs
            .by_config
            .get(agent_id)
            .and_then(Option::as_ref)
            .and_then(|record| record.get("models"));
        models_of(live, saved)
    }

    /// Reads the agent's saved model list (once), for the model picker.
    pub(crate) fn agent_models_read(&mut self, agent_id: &str) {
        self.read_catalog(agent_id);
    }

    fn agent_spec(&self) -> Option<(String, Option<String>)> {
        let editor = self.session.automations.editor.as_ref()?;
        let id = editor.inspected.as_deref()?;
        match &editor.draft.doc.graph.node(id)?.spec {
            NodeSpec::Agent { agent_id, model, .. } => Some((agent_id.clone(), model.clone())),
            _ => None,
        }
    }

    /// The Agent picker's pick: another agent, and no model (`commit({ ...spec, agent_id, model: null })`).
    pub(crate) fn agent_pick(&mut self, index: usize) {
        let Some((value, _)) = self.agent_spec() else { return };
        let picker = agent_picker(&self.session.automations.agents.known, &value);
        let Some(picked) = picked_agent(&picker, index, &value).map(str::to_owned) else { return };
        log::info!("[automations] picked another agent for the step");
        self.agent_models_read(&picked);
        let Some(id) = self.session.automations.editor.as_ref().and_then(|e| e.inspected.clone()) else { return };
        self.automation_set_spec(&id, |spec| {
            if let NodeSpec::Agent { agent_id, model, .. } = spec {
                *agent_id = picked;
                *model = None;
            }
        });
    }

    /// The Model picker's pick: Default (`null`) or a model id.
    pub(crate) fn model_pick(&mut self, index: usize) {
        let Some((agent_id, value)) = self.agent_spec() else { return };
        let picker = model_picker(&agent_id, &self.agent_models(&agent_id), value.as_deref());
        let Some(picked) = picked_model(&picker, index, value.as_deref()).map(|m| m.map(str::to_owned)) else { return };
        let Some(id) = self.session.automations.editor.as_ref().and_then(|e| e.inspected.clone()) else { return };
        self.automation_set_spec(&id, |spec| {
            if let NodeSpec::Agent { model, .. } = spec {
                *model = picked;
            }
        });
    }
}

/// A picker's select with its caption, and the error and help under it (`ChoiceField`).
fn choice_field(
    t: &'static Tokens,
    layer: &mut Vec<El>,
    ed: &EditorUi,
    phone: bool,
    key: &'static str,
    label: &str,
    picker: &Picker,
    pick: fn(&mut State, usize),
) -> El {
    let c = &t.colors;
    let names: Vec<&str> = picker.options.iter().map(|o| o.label.as_str()).collect();
    let shown = picker.selected.map_or(picker.placeholder, |i| names[i]);
    let select = Select::new(key, &names)
        .value(picker.selected)
        .placeholder(picker.placeholder)
        .label(format!("{label}: {shown}"))
        .width(if phone { 280.0 } else { 139.0 })
        .wrap_options(true)
        .touch(phone)
        .disabled(picker.disabled)
        .open(ed.menu == Some(key))
        .on_open(move |s: &mut State| s.automation_toggle_menu(key))
        .on_pick(move |s: &mut State, index| {
            s.automation_close_menu();
            pick(s, index);
        })
        .on_close(|s: &mut State| s.automation_close_menu())
        .build(t, layer);
    let mut field = col()
        .key(format!("{key}-field"))
        .grow(1.0)
        .min_w(0.0)
        .gap(4.0)
        .child(text(label.to_owned()).font(TEXT_XS_MEDIUM).color(c.muted_foreground))
        .child(select);
    if let Some(help) = picker.help {
        field = field.child(text(help).key(format!("{key}-help")).font(TEXT_XS).color(c.muted_foreground));
    }
    if let Some(error) = &picker.error {
        field = field.child(text(error.clone()).key(format!("{key}-error")).font(TEXT_XS).color(c.destructive));
    }
    if picker.retry {
        field = field.child(
            Button::new("Retry")
                .variant(ButtonVariant::Outline)
                .size(ButtonSize::Xs)
                .build(t)
                .key("automation-agents-retry")
                .on_press(|s: &mut State| s.agents_load()),
        );
    }
    field
}

/// The agent step's Agent and Model pickers, side by side (`grid grid-cols-2 gap-2.5`), stacked
/// on a phone.
pub fn pickers(
    s: &State,
    t: &'static Tokens,
    ed: &EditorUi,
    phone: bool,
    layer: &mut Vec<El>,
    agent_id: &str,
    model: Option<&str>,
) -> El {
    let agent = agent_picker(&s.session.automations.agents.known, agent_id);
    let models = model_picker(agent_id, &s.agent_models(agent_id), model);
    let agent = choice_field(t, layer, ed, phone, AGENT_MENU, "Agent", &agent, |s, i| s.agent_pick(i));
    let models = choice_field(t, layer, ed, phone, MODEL_MENU, "Model", &models, |s, i| s.model_pick(i));
    if phone {
        col().key("automation-agent-pickers").w_full().gap(10.0).child(agent).child(models)
    } else {
        row().key("automation-agent-pickers").w_full().gap(10.0).items_start().child(agent).child(models)
    }
}
