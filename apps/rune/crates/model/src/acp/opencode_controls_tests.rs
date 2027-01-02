use super::*;
use crate::Ids;
use crate::acp::opencode::CAPABILITY;
use crate::acp::{Event, step};

struct NoIds;
impl Ids for NoIds {
    fn next_id(&mut self) -> String {
        "id".into()
    }
}

fn select(id: &str, category: &str, current: &str, values: &[&str]) -> Value {
    json!({ "id": id, "name": id, "category": category, "type": "select", "currentValue": current,
        "options": values.iter().map(|v| json!({ "value": v, "name": v })).collect::<Vec<_>>() })
}

fn options(model: &str, effort: &str, mode: &str) -> Vec<Value> {
    vec![
        select("model", "model", model, &["p/a", "p/b"]),
        select("effort", "thought_level", effort, &["low", "high", "default"]),
        select("mode", "mode", mode, &["build", "plan"]),
    ]
}

fn chat(opencode: bool) -> State {
    let mut state = State::default();
    let session = json!({ "id": "s1", "agentId": "a1", "status": "active", "title": null, "activeTurn": false, "openTurnId": null,
        "modes": { "currentModeId": "build", "availableModes": [{ "id": "build", "name": "build" }, { "id": "plan", "name": "plan" }] },
        "configOptions": options("p/a", "default", "build"),
        "creationOptionDefaults": { "modeId": "build", "agentId": "a1", "configValues": { "model": "p/a", "effort": "default", "mode": "build" } } });
    state.sessions.insert("s1".into(), serde_json::from_value(session).unwrap());
    state.config_to_live_agent.insert("acp-registry:opencode\0/w".into(), json!("a1"));
    let caps = if opencode { json!({ "_meta": { CAPABILITY: { "version": "2.7.0" } } }) } else { json!({}) };
    state.agents.insert("a1".into(), json!({ "capabilities": caps }));
    state
}

fn apply(state: &mut State, event: Event) -> Vec<Effect> {
    let mut ids = NoIds;
    step(state, event, &mut Env { now: 1_000.0, ids: &mut ids, server_history: true })
}

fn update(state: &mut State, options: Vec<Value>) -> Vec<Effect> {
    apply(state, Event::ConfigOptionsUpdate(ConfigOptionsUpdateEvent { agent_id: "a1".into(), session_id: "s1".into(), config_options: options }))
}

fn mode_update(state: &mut State, mode: &str) -> Vec<Effect> {
    apply(state, Event::ModeUpdate(ModeUpdateEvent { session_id: "s1".into(), current_mode_id: json!(mode), available_modes: None }))
}

fn command(fx: &[Effect]) -> Effect {
    fx.iter()
        .find(|e| matches!(e, Effect::SetMode { .. } | Effect::SetModel { .. } | Effect::SetConfigOption { .. }))
        .cloned()
        .unwrap_or_else(|| panic!("no set command in {fx:?}"))
}

fn sets(fx: &[Effect]) -> Vec<String> {
    fx.iter()
        .filter_map(|e| match e {
            Effect::SetMode { mode_id, .. } => Some(format!("set_mode={mode_id}")),
            Effect::SetConfigOption { config_id, value, .. } => Some(format!("{config_id}={}", value.as_str().unwrap_or_default())),
            _ => None,
        })
        .collect()
}

fn saved(fx: &[Effect]) -> Vec<Value> {
    fx.iter().filter_map(|e| if let Effect::PersistComposerOptions { patch, .. } = e { Some(patch.clone()) } else { None }).collect()
}

fn shown(state: &State, id: &str) -> String {
    let option = config_options(&state.sessions["s1"]).iter().find(|o| o["id"] == id).unwrap();
    option["currentValue"].as_str().unwrap().to_owned()
}

fn chip(state: &State) -> String {
    state.sessions["s1"].rest["modes"]["currentModeId"].as_str().unwrap().to_owned()
}

/// A set as the host answers it: the event first, then the reply.
fn set(state: &mut State, id: &str, value: &str, reply: Vec<Value>) -> Vec<Effect> {
    let fx = apply(state, Event::SetConfigOption("s1".into(), id.into(), json!(value), None));
    answer(state, command(&fx), reply)
}

fn answer(state: &mut State, command: Effect, reply: Vec<Value>) -> Vec<Effect> {
    update(state, reply.clone());
    apply(state, Event::ControlSet(command, Some(reply)))
}

fn starts_with(state: &mut State, record: Value) {
    apply(state, Event::ChatStartsWith("s1".into(), record));
}

#[test]
fn the_effort_opencode_resets_on_a_model_change_shows() {
    let mut state = chat(true);
    starts_with(&mut state, json!({}));
    set(&mut state, "effort", "high", options("p/a", "high", "build"));
    let fx = apply(&mut state, Event::PickModel("s1".into(), "p/b".into(), Some(Map::new())));
    answer(&mut state, command(&fx), options("p/b", "default", "build"));
    assert_eq!(shown(&state, "effort"), "default");
}

#[test]
fn a_reply_alone_is_trusted_too() {
    let mut state = chat(true);
    set(&mut state, "effort", "high", options("p/a", "high", "build"));
    let fx = apply(&mut state, Event::SetConfigOption("s1".into(), "model".into(), json!("p/b"), None));
    apply(&mut state, Event::ControlSet(command(&fx), Some(options("p/b", "default", "build"))));
    assert_eq!(shown(&state, "effort"), "default");
}

#[test]
fn the_effort_saved_for_the_new_model_is_sent() {
    let mut state = chat(true);
    starts_with(&mut state, json!({}));
    set(&mut state, "effort", "high", options("p/a", "high", "build"));
    let fx = apply(&mut state, Event::PickModel("s1".into(), "p/b".into(), None));
    let read = fx.iter().find(|e| matches!(e, Effect::ReadComposerOptions { .. })).unwrap().clone();
    let fx = apply(&mut state, Event::ComposerOptionsRead(read, json!({ "modelValues": { "p/b": { "effort": "high" } } })));
    let fx = answer(&mut state, command(&fx), options("p/b", "default", "build"));
    assert_eq!(sets(&fx), ["effort=high"]);
}

#[test]
fn a_model_opencode_chose_stays() {
    let mut state = chat(true);
    starts_with(&mut state, json!({ "modelId": "p/a", "modelValues": { "p/b": { "effort": "high" } } }));
    state.sessions.get_mut("s1").unwrap().active_turn = true;
    let fx = update(&mut state, options("p/b", "low", "build"));
    assert_eq!(shown(&state, "model"), "p/b");
    assert_eq!(sets(&fx), Vec::<String>::new());
    state.sessions.get_mut("s1").unwrap().active_turn = false;
    state.sessions.get_mut("s1").unwrap().rest.insert("latestPromptTurnId".into(), json!("t1"));
    // A later pick of a mode does not bring the saved model back either.
    let fx = apply(&mut state, Event::SetMode("s1".into(), "plan".into()));
    let fx = apply(&mut state, Event::ControlSet(command(&fx), None));
    assert_eq!(sets(&fx), Vec::<String>::new());
    assert_eq!(shown(&state, "model"), "p/b");
}

#[test]
fn a_chat_not_in_use_still_takes_its_saved_model() {
    let mut state = chat(true);
    starts_with(&mut state, json!({ "modelId": "p/b" }));
    assert_eq!(sets(&update(&mut state, options("p/a", "default", "build"))), ["model=p/b"]);
}

#[test]
fn a_return_to_the_first_mode_shows() {
    let mut state = chat(true);
    starts_with(&mut state, json!({}));
    let fx = apply(&mut state, Event::SetMode("s1".into(), "plan".into()));
    apply(&mut state, Event::ControlSet(command(&fx), None));
    assert_eq!((chip(&state), shown(&state, "mode")), ("plan".into(), "plan".into()));
    mode_update(&mut state, "build");
    assert_eq!((chip(&state), shown(&state, "mode")), ("build".into(), "build".into()));
}

#[test]
fn the_mode_option_goes_through_the_mode_path() {
    let mut state = chat(true);
    starts_with(&mut state, json!({}));
    let fx = apply(&mut state, Event::SetConfigOption("s1".into(), "mode".into(), json!("plan"), None));
    assert_eq!(sets(&fx), ["set_mode=plan"]);
    let fx = apply(&mut state, Event::ControlSet(command(&fx), None));
    assert_eq!(saved(&fx), [json!({ "modeId": "plan" })]);
    assert_eq!(chip(&state), "plan");
}

#[test]
fn agents_added_later_reach_the_chip() {
    let mut state = chat(true);
    starts_with(&mut state, json!({}));
    let mut next = options("p/a", "default", "writer");
    next[2] = select("mode", "mode", "writer", &["build", "plan", "writer"]);
    update(&mut state, next);
    assert_eq!(chip(&state), "writer");
    assert_eq!(state.sessions["s1"].rest["modes"]["availableModes"][2]["id"], "writer");
}

#[test]
fn an_old_saved_mode_moves_to_mode_id() {
    assert_eq!(migrate(&json!({ "configValues": { "mode": "plan", "effort": "low" } })), json!({ "modeId": "plan", "configValues": { "effort": "low" } }));
    assert_eq!(migrate(&json!({ "modeId": "build", "configValues": { "mode": "plan" } })), json!({ "modeId": "build", "configValues": {} }));
    let old = json!({ "modelValues": { "p/a": { "mode": "plan" } } });
    assert!(needs_migration(&old));
    assert!(!needs_migration(&migrate(&old)));
}

#[test]
fn a_heal_migrates_the_old_key_and_does_not_apply_it() {
    let mut state = chat(true);
    let fx = update(&mut state, options("p/a", "default", "build"));
    let read = fx.iter().find(|e| matches!(e, Effect::ReadComposerOptions { .. })).unwrap().clone();
    let fx = apply(&mut state, Event::ComposerOptionsRead(read, json!({ "modeId": "build", "configValues": { "mode": "plan" } })));
    assert_eq!(sets(&fx), Vec::<String>::new());
    assert_eq!(saved(&fx), [json!({})], "the app writes the record without the old key");
}

#[test]
fn launcher_picks_set_the_mode_once() {
    let mut state = chat(true);
    let picks = |v: Value| Some(serde_json::from_value(v).unwrap());
    let fx = apply(&mut state, Event::ApplyPendingLauncherOptions("s1".into(), picks(json!({ "modeId": "build", "configValues": { "mode": "plan" } })), 1));
    assert_eq!(sets(&fx), Vec::<String>::new());
    let fx = apply(&mut state, Event::ApplyPendingLauncherOptions("s1".into(), picks(json!({ "configValues": { "mode": "plan" } })), 2));
    assert_eq!(sets(&fx), ["set_mode=plan"]);
}

#[test]
fn other_agents_keep_the_guard_and_the_option_path() {
    let mut state = chat(false);
    set(&mut state, "effort", "high", options("p/a", "high", "build"));
    set(&mut state, "model", "p/b", options("p/b", "default", "build"));
    assert_eq!(shown(&state, "effort"), "high");
    let fx = apply(&mut state, Event::SetConfigOption("s1".into(), "mode".into(), json!("plan"), None));
    assert_eq!(sets(&fx), ["mode=plan"]);
}

#[test]
fn the_config_tells_only_while_no_agent_runs() {
    assert!(chat(true).opencode_runs("acp-registry:opencode"));
    assert!(!chat(false).opencode_runs("acp-registry:opencode"));
    assert!(!chat(false).opencode_chat("s1", Some("acp-registry:opencode")));
    assert!(State::default().opencode_runs("acp-registry:opencode"));
    assert!(State::default().opencode_chat("gone", Some("acp-registry:opencode")));
}

/// OpenCode 2.6 sends the `mode` option alone.
#[test]
fn a_chat_with_the_mode_option_alone_gets_the_chip() {
    let mut state = chat(true);
    state.sessions.get_mut("s1").unwrap().rest.insert("modes".into(), Value::Null);
    starts_with(&mut state, json!({}));
    let picks = serde_json::from_value(json!({ "configValues": { "mode": "plan" } })).unwrap();
    let fx = apply(&mut state, Event::ApplyPendingLauncherOptions("s1".into(), Some(picks), 1));
    assert_eq!(chip(&state), "build");
    assert_eq!(sets(&fx), ["set_mode=plan"]);
    apply(&mut state, Event::ControlSet(command(&fx), None));
    assert_eq!((chip(&state), shown(&state, "mode")), ("plan".into(), "plan".into()));
    update(&mut state, options("p/a", "default", "build"));
    assert_eq!(chip(&state), "build");
    assert_eq!(state.agent_options_cache["acp-registry:opencode"]["modes"]["currentModeId"], "build");
}
