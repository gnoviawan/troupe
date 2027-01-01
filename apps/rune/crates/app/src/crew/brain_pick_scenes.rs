//! Scenes of the picker a teammate's AI and model are picked with, and of the composer's own beside
//! them: both list the same three AIs.

use std::collections::BTreeMap;

use model::acp::types::Session;
use model::crew::WorkspaceMode;
use model::crew_brain::Brain;
use model::settings::accounts::Provider;
use rune::{TextEdit, Tx};
use serde_json::{Value, json};
use ui::composer::selector::SelectorAct;

use super::code_hire::Start;
use crate::State;
use crate::composer::{AgentConfig, Host};
use crate::model_picker::{BrainPick, PickFor, SHEET};

const CLAUDE: &str = "acp-registry:claude-acp";
const CODEX: &str = "acp-registry:codex-acp";
const GEMINI: &str = "acp-registry:gemini";

fn levels(names: &[(&str, &str)], now: &str) -> Value {
    let levels: Vec<Value> = names.iter().map(|(value, name)| json!({"value": value, "name": name})).collect();
    json!({"id": "effort", "name": "Effort", "category": "thought_level", "type": "select", "currentValue": now, "options": levels})
}

fn models(now: &str, names: &[(&str, &str, &str)]) -> Value {
    let list: Vec<Value> = names.iter().map(|(id, name, says)| json!({"modelId": id, "name": name, "description": says})).collect();
    json!({"currentModelId": now, "availableModels": list})
}

/// Claude with three models, ChatGPT with two, and Gemini, which nobody has used yet.
pub(crate) fn three_ais(s: &mut State) {
    let agents = [(CLAUDE, "Claude Code"), (CODEX, "Codex CLI"), (GEMINI, "Gemini CLI")];
    s.session.composer.agents = agents.map(|(id, name)| AgentConfig { id: id.into(), name: name.into(), raw: json!({"id": id, "name": name}) }).into();
    s.session.composer.agents_read = true;
    let claude = json!({
        "models": models("opus", &[
            ("opus", "Opus 5", "Best for hard work"),
            ("sonnet", "Sonnet 5", "Good at most things"),
            ("haiku", "Haiku 5", "Fastest"),
        ]),
        "configOptions": [
            levels(&[("low", "Low"), ("medium", "Medium"), ("high", "High")], "medium"),
            {"id": "permission_mode", "name": "Permissions", "type": "select", "currentValue": "default",
             "options": [{"value": "default", "name": "Ask"}, {"value": "bypassPermissions", "name": "Never ask"}]},
        ],
    });
    let codex = json!({
        "models": models("large", &[("large", "GPT large", ""), ("small", "GPT small", "")]),
        "configOptions": [levels(&[("low", "Low"), ("high", "High")], "low")],
    });
    let cache = &mut s.session.chat.acp.agent_options_cache;
    cache.insert(CLAUDE.into(), claude);
    cache.insert(CODEX.into(), codex);
    let signed_in = json!({"defaultAccountId": "shop", "accounts": [{"id": "shop", "name": "Kopi Arunika", "signedIn": true}]});
    for provider in [Provider::Claude, Provider::Codex] {
        s.account_group_mut(provider).snapshot = Some(signed_in.clone());
    }
}

/// Mia's Brain: Claude with Sonnet, thinking long.
pub(crate) fn mias_brain(s: &mut State) {
    super::about_brain_scene(s);
    three_ais(s);
    thinks_with(s, &json!({"agentId": CLAUDE, "model": "sonnet", "mode": null, "configOptions": {"effort": "high"}}));
    let mut session = s.session.chat.acp.agent_options_cache[CLAUDE].clone();
    for (key, value) in [("id", json!("crew-mia")), ("agentId", json!("claude")), ("status", json!("active")), ("title", Value::Null), ("activeTurn", json!(false))] {
        session[key] = value;
    }
    s.session.chat.acp.sessions.insert("crew-mia".into(), serde_json::from_value::<Session>(session).expect("scene session"));
    s.session.composer.namespaces.insert("crew-mia".into(), format!("config:{CLAUDE}"));
}

fn thinks_with(s: &mut State, brain: &Value) {
    for mia in s.crew.members.iter_mut().filter(|m| m.id == "mia") {
        mia.rest.insert("brain".into(), brain.clone());
        mia.rest.insert("approvals".into(), json!("ask"));
    }
}

/// The panel at its field, and on a phone the sheet.
fn open(s: &mut State, of: &PickFor) {
    s.picker_act(of, SelectorAct::Open(true), &mut Tx::default());
    s.overlays.open(SHEET);
}

fn mia() -> PickFor {
    PickFor::Teammate("mia".into())
}

/// `--scene crew-brain-pick`: a press on Mia's AI opened the picker.
pub fn open_scene(s: &mut State) {
    mias_brain(s);
    open(s, &mia());
}

/// `--scene crew-brain-pick-light`: the same in light mode.
pub fn light_scene(s: &mut State) {
    open_scene(s);
    s.dark = false;
}

/// `--scene crew-brain-pick-usual`: no model is picked, so the first row is the one in use.
pub fn usual_scene(s: &mut State) {
    mias_brain(s);
    thinks_with(s, &json!({"agentId": CLAUDE}));
    open(s, &mia());
}

/// `--scene crew-brain-pick-other`: another AI's models, over Mia's own.
pub fn other_scene(s: &mut State) {
    open_scene(s);
    s.picker_act(&mia(), SelectorAct::SelectTab(CODEX.into()), &mut Tx::default());
}

fn a_project(s: &mut State, path: Option<&str>) {
    super::code_scenes::with_project(s);
    s.session.projects.store.projects[0].path = path.map(str::to_owned);
}

/// An AI nobody has used yet is looked at.
fn gemini(s: &mut State) {
    open_scene(s);
    a_project(s, Some("/home/rani/kopi-arunika-web"));
    s.picker_act(&mia(), SelectorAct::SelectTab(GEMINI.into()), &mut Tx::default());
    s.session.composer.selector.catalogs.reading.clear();
}

/// `--scene crew-brain-pick-loading`: it lists its models.
pub fn loading_scene(s: &mut State) {
    gemini(s);
    s.session.composer.selector.catalogs.reading.insert(GEMINI.into());
}

/// `--scene crew-brain-pick-failed`: it listed none.
pub fn failed_scene(s: &mut State) {
    gemini(s);
    s.model_picker.asked.insert(GEMINI.into());
}

/// `--scene crew-brain-pick-unlisted`: no project is open in which it could start.
pub fn unlisted_scene(s: &mut State) {
    gemini(s);
    s.session.projects.store.projects.clear();
}

/// `--scene crew-brain-pick-search`: a search over every AI.
pub fn search_scene(s: &mut State) {
    open_scene(s);
    s.model_picker.search = TextEdit::new("5");
    s.picker_act(&mia(), SelectorAct::SearchChanged, &mut Tx::default());
}

/// `--scene crew-brain-pick-favorites`: starred models of two AIs.
pub fn favorites_scene(s: &mut State) {
    open_scene(s);
    let star = |config: &str, model: &str, effort: Option<&str>| {
        let options = effort.map(|effort| json!({"effort": effort}));
        serde_json::from_value(json!({"configId": config, "modelId": model, "options": options, "addedAt": "2026-12-01T08:00:00.000Z"})).expect("scene favorite")
    };
    s.session.composer.selector.favorites.reload(vec![star(CLAUDE, "opus", None), star(CLAUDE, "sonnet", Some("high")), star(CODEX, "small", None)]);
    s.picker_act(&mia(), SelectorAct::ShowFavorites, &mut Tx::default());
}

/// `--scene crew-brain-pick-effort`: the picker closed after Opus was picked with a short think.
pub fn effort_scene(s: &mut State) {
    mias_brain(s);
    thinks_with(s, &json!({"agentId": CLAUDE, "model": "opus", "configOptions": {"effort": "low"}}));
}

/// `--scene crew-brain-pick-saving`: another model was picked and its save is on its way. The row
/// has it already.
pub fn saving_scene(s: &mut State) {
    open_scene(s);
    let want = Brain { agent: CODEX.into(), model: "small".into(), options: BTreeMap::new() };
    s.model_picker.brains.insert("mia".into(), BrainPick { sent: Some(want.clone()), want });
    s.crew_ui.mutation_pending = true;
}

/// `--scene crew-brain-pick-read-only`: a device that only looks. Nothing presses.
pub fn read_only_scene(s: &mut State) {
    mias_brain(s);
    s.crew.read_only = true;
}

/// `--scene crew-brain-pick-gone`: the AI Mia had is gone, so the picker starts on the one somebody
/// new would get.
pub fn gone_scene(s: &mut State) {
    mias_brain(s);
    thinks_with(s, &json!({"agentId": "gone", "model": "old"}));
    s.session.composer.namespaces.remove("crew-mia");
    open(s, &mia());
}

/// `--scene crew-hire-pick`: the picker of the hire form.
pub fn hire_scene(s: &mut State) {
    super::hire_scene(s);
    three_ais(s);
    hires_with_opus(s);
}

/// `--scene code-crew-hire-pick`: the same over Code's form.
pub fn code_hire_scene(s: &mut State) {
    super::code_hire_profile_scene(s);
    three_ais(s);
    s.hire_start(Start::Job);
    hires_with_opus(s);
}

fn hires_with_opus(s: &mut State) {
    let e = s.crew_ui.editor.as_mut().expect("the form");
    e.pick_agent(CLAUDE);
    open(s, &PickFor::Hire);
    s.picker_act(&PickFor::Hire, SelectorAct::PickModel { config_id: None, model_id: "opus".into(), values: None }, &mut Tx::default());
}

/// `--scene crew-initiative-pick`: the model Leo looks around with. It is one of Leo's own AI.
pub fn looks_scene(s: &mut State) {
    super::initiative_limits_scene(s);
    three_ais(s);
    for leo in s.crew.members.iter_mut().filter(|m| m.id == "leo") {
        leo.rest.insert("brain".into(), json!({"agentId": CLAUDE}));
    }
    open(s, &PickFor::Looks("leo".into()));
}

/// `--scene code-model-picker`: the composer's own picker on the same AIs, to hold the others
/// against.
pub fn composer_scene(s: &mut State) {
    let host = composer(s);
    s.selector_act(&host, SelectorAct::Open(true), &mut Tx::default());
}

/// `--scene code-model-sheet`: the same on a phone.
pub fn composer_sheet_scene(s: &mut State) {
    let host = composer(s);
    s.open_model_sheet(&host);
}

fn composer(s: &mut State) -> Host {
    a_project(s, None);
    super::code_expanded_scene(s);
    s.crew.mode = WorkspaceMode::Code;
    three_ais(s);
    s.session.composer.picked = Some(CLAUDE.into());
    let ready = [("claude-acp", "Claude Code"), ("codex-acp", "Codex CLI"), ("gemini", "Gemini CLI")]
        .map(|(id, name)| json!({"id": id, "name": name, "status": "ready", "installed": {"command": id, "args": []}}));
    s.session.composer.selector.acp_catalog = Some(json!({ "agents": ready }));
    Host::Launcher("shop".into())
}
