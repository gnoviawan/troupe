use client::ws::{Command, Output};
use rune::{Runtime, TextEdit};
use serde_json::{Value, json};
use troupe_protocol::ws::{WsError, WsRequestType};

use super::PAGE;
use crate::State;
use crate::tests::{present, runtime_at, tap};

fn edit(rt: &mut Runtime<State>, f: impl FnOnce(&mut State)) {
    rt.update_if(move |s, _| {
        f(s);
        true
    });
    rt.frame(0.016);
    rt.frame(0.032);
}

fn calls(rt: &Runtime<State>, want: WsRequestType) -> Vec<(u64, Value)> {
    rt.state.session.sync.sent.iter().filter_map(|c| match c {
        Command::Call { call, kind, payload, .. } if *kind == want => Some((*call, payload.clone())),
        _ => None,
    }).collect()
}

fn reply(rt: &mut Runtime<State>, call: u64, result: Result<Value, WsError>) {
    edit(rt, move |s| s.apply(Output::Reply { call, result: result.map(Some) }));
}

fn view() -> Value {
    json!({ "enabled": true, "maxRunning": 3, "maxDepth": 1, "profiles": [
        { "id": "claude", "agentId": "claude-acp", "enabled": true, "model": null, "mode": null, "configOptions": {}, "approvals": "ask", "description": null, "agentName": "Claude Agent", "implicit": true },
        { "id": "codex", "agentId": "codex-acp", "enabled": true, "model": null, "mode": null, "configOptions": {}, "approvals": "allowAll", "description": "Fast", "agentName": "Codex", "implicit": false },
        { "id": "codex-2", "agentId": "codex-acp", "enabled": false, "model": null, "mode": null, "configOptions": {}, "approvals": "ask", "description": null, "agentName": "Codex", "implicit": false }
    ] })
}

fn opened() -> Runtime<State> {
    let mut rt = runtime_at((1280.0, 800.0));
    edit(&mut rt, |s| s.open_settings(Some(PAGE)));
    let (call, _) = calls(&rt, WsRequestType::SubagentSettingsGet).pop().expect("the page reads the settings");
    reply(&mut rt, call, Ok(view()));
    rt
}

#[test]
fn the_page_shows_the_switch_the_caps_and_each_profile() {
    let rt = opened();
    for key in ["subagent-enabled", "max-running", "max-depth", "subagent-profile-claude", "subagent-profile-codex", "subagent-profile-codex-2", "add-profile", "footnote"] {
        assert!(present(&rt, key), "the page shows {key}");
    }
    assert!(present(&rt, "shield"), "Allow everything marks its profile");
}

#[test]
fn changes_go_one_at_a_time_and_show_at_once() {
    let mut rt = opened();
    tap(&mut rt, "max-running-inc");
    tap(&mut rt, "max-running-inc");
    let sets = calls(&rt, WsRequestType::SubagentSettingsSet);
    assert_eq!(sets.len(), 1, "the second change waits for the first answer");
    assert_eq!(sets[0].1, json!({ "maxRunning": 4 }));
    assert_eq!(rt.state.subagents_view().unwrap()["maxRunning"], json!(5), "both show at once");
    let mut answered = view();
    answered["maxRunning"] = json!(4);
    reply(&mut rt, sets[0].0, Ok(answered));
    let sets = calls(&rt, WsRequestType::SubagentSettingsSet);
    assert_eq!(sets.len(), 2);
    assert_eq!(sets[1].1, json!({ "maxRunning": 5 }), "the next change is built on the answer");
}

#[test]
fn a_refused_change_toasts_and_reads_the_host_again() {
    let mut rt = opened();
    tap(&mut rt, "subagent-enabled-switch");
    let (call, input) = calls(&rt, WsRequestType::SubagentSettingsSet).pop().unwrap();
    assert_eq!(input, json!({ "enabled": false }));
    reply(&mut rt, call, Err(WsError { code: "FORBIDDEN".into(), message: "read-only".into(), details: None }));
    assert!(rt.state.toasts.visible().iter().any(|t| t.title == "Could not save the sub-agent setting."));
    assert_eq!(calls(&rt, WsRequestType::SubagentSettingsGet).len(), 2);
    assert_eq!(rt.state.subagents_view().unwrap()["enabled"], json!(true));
}

#[test]
fn a_profiles_model_chip_shows_its_thinking_level_and_saves_a_new_one() {
    let mut rt = opened();
    edit(&mut rt, |s| {
        let mut view = view();
        view["profiles"][0]["model"] = json!("opus");
        s.subagents_ui.host = Some(view);
        s.session.chat.acp.agent_options_cache.insert(
            "claude-acp".into(),
            json!({
                "models": { "currentModelId": "opus", "availableModels": [
                    { "modelId": "opus", "name": "Opus 5.5" },
                    { "modelId": "sonnet", "name": "Sonnet" }
                ] },
                "configOptions": [
                    { "id": "thought_level", "name": "Thinking", "category": "thought_level", "type": "select", "currentValue": "medium",
                      "options": [ { "value": "low", "name": "Low" }, { "value": "medium", "name": "Medium" }, { "value": "high", "name": "High" } ] }
                ]
            }),
        );
    });
    let chip = rt
        .elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some("model-chip"))
        .expect("the model chip");
    assert_eq!(chip.label.as_deref(), Some("Model for claude: Opus 5.5. Medium"));
    let words: Vec<String> = rt.elements().into_iter().filter_map(|e| e.text).collect();
    assert!(words.iter().any(|w| w == "Opus 5.5"), "the model is its own span: {words:?}");
    assert!(words.iter().any(|w| w == "Medium"), "and the effort its own, with no dot: {words:?}");
    assert!(!words.iter().any(|w| w == "Opus 5.5 · Medium"), "no dot between them: {words:?}");

    // The menu's Thinking track picks a level, as React's Effort track does.
    edit(&mut rt, |s| s.subagents_model_menu("claude", true));
    tap(&mut rt, "subagent-option-claude-thought_level-high");
    let set = calls(&rt, WsRequestType::SubagentSettingsSet).pop().expect("the pick saves");
    assert_eq!(set.1["upsertProfiles"][0]["profile"]["configOptions"], json!({ "thought_level": "high" }));
    assert_eq!(set.1["upsertProfiles"][0]["profile"]["model"], json!("opus"), "the model stays");
}

/// React's `ProfileRow` hands the agent's whole option list to the composer picker
/// (`genericOptions={[...picker.modelConfig, ...picker.genericOptions]}`), so a profile can set
/// Context and the agent's other session options, not only Thinking and Fast mode.
#[test]
fn a_profiles_menu_offers_the_agents_other_options_and_saves_them() {
    let mut rt = opened();
    edit(&mut rt, |s| {
        s.session.chat.acp.agent_options_cache.insert(
            "claude-acp".into(),
            json!({
                "configOptions": [
                    { "id": "context", "name": "Context", "category": "model_config", "type": "select", "currentValue": "200k",
                      "options": [ { "value": "200k", "name": "200K" }, { "value": "1m", "name": "1M" } ] },
                    { "id": "web_search", "name": "Web search", "category": "other", "type": "boolean", "currentValue": false }
                ]
            }),
        );
        s.subagents_model_menu("claude", true);
    });
    assert!(present(&rt, "subagent-option-claude-context"), "the Context track shows, as React's footer row does");
    assert!(
        rt.elements().iter().any(|e| e.label.as_deref() == Some("Web search")),
        "an on/off option is a switch row"
    );
    tap(&mut rt, "subagent-option-claude-context-1m");
    let set = calls(&rt, WsRequestType::SubagentSettingsSet).pop().expect("the pick saves");
    assert_eq!(set.1["upsertProfiles"][0]["profile"]["configOptions"], json!({ "context": "1m" }));
    reply(&mut rt, set.0, Ok(rules_applied(&set.1)));

    edit(&mut rt, |s| s.subagents_model_menu("claude", true));
    let toggle = keyed(&rt, "Web search");
    tap(&mut rt, &toggle);
    let set = calls(&rt, WsRequestType::SubagentSettingsSet).pop().expect("the toggle saves");
    assert_eq!(
        set.1["upsertProfiles"][0]["profile"]["configOptions"],
        json!({ "context": "1m", "web_search": "true" }),
        "the saved Context value is kept"
    );
}

/// Whether the accessible node named `name` reads checked.
fn reads_checked(rt: &Runtime<State>, name: &str) -> Option<bool> {
    fn find(node: &Value, name: &str) -> Option<bool> {
        if node["name"].as_str() == Some(name) {
            let states = node["states"].as_array().cloned().unwrap_or_default();
            return Some(states.iter().any(|s| s.as_str() == Some("checked")));
        }
        node["children"].as_array()?.iter().find_map(|child| find(child, name))
    }
    find(&rt.accessibility_json(), name)
}

/// React's `oppositeFastModeValue`: a Fast option that is a select of `on`/`off` values saves
/// its own "on", not a boolean string, so the switch still reads On when the menu opens again.
#[test]
fn a_select_fast_option_saves_its_on_value_and_reads_on_again() {
    let mut rt = opened();
    edit(&mut rt, |s| {
        s.session.chat.acp.agent_options_cache.insert(
            "claude-acp".into(),
            json!({
                "configOptions": [
                    { "id": "fast", "name": "Fast mode", "category": "other", "type": "select", "currentValue": "off",
                      "options": [ { "value": "off", "name": "Off" }, { "value": "on", "name": "On" } ] }
                ]
            }),
        );
        s.subagents_model_menu("claude", true);
    });
    assert_eq!(reads_checked(&rt, "Fast mode"), Some(false), "Fast rests off");
    let toggle = keyed(&rt, "Fast mode");
    tap(&mut rt, &toggle);
    let set = calls(&rt, WsRequestType::SubagentSettingsSet).pop().expect("the toggle saves");
    assert_eq!(set.1["upsertProfiles"][0]["profile"]["configOptions"], json!({ "fast": "on" }));
    reply(&mut rt, set.0, Ok(rules_applied(&set.1)));

    edit(&mut rt, |s| s.subagents_model_menu("claude", true));
    assert_eq!(reads_checked(&rt, "Fast mode"), Some(true), "the saved value reads On");
}

#[test]
fn a_profile_edits_its_switch_approvals_name_and_note() {
    let mut rt = opened();
    edit(&mut rt, |s| s.subagents_toggle("codex-2"));
    assert!(present(&rt, "details"));
    tap(&mut rt, "switch");
    let set = calls(&rt, WsRequestType::SubagentSettingsSet).pop().unwrap();
    assert_eq!(set.1["upsertProfiles"], json!([{ "profile": { "id": "claude", "agentId": "claude-acp", "enabled": false, "model": null, "mode": null, "configOptions": {}, "approvals": "ask", "description": null } }]), "the first row's switch stores its implicit default, turned off");
    reply(&mut rt, set.0, Ok(view()));
    let mut rt = opened();
    edit(&mut rt, |s| s.subagents_toggle("codex-2"));
    edit(&mut rt, |s| {
        s.subagents_ui.name = TextEdit::new("codex-fast");
        s.subagents_ui.note = TextEdit::new("  Quick fixes ");
    });
    edit(&mut rt, |s| s.subagents_toggle("codex-2"));
    let set = calls(&rt, WsRequestType::SubagentSettingsSet).pop().unwrap();
    assert_eq!(set.1["upsertProfiles"], json!([{ "profile": { "id": "codex-2", "agentId": "codex-acp", "enabled": false, "model": null, "mode": null, "configOptions": {}, "approvals": "ask", "description": "Quick fixes" } }]));
    reply(&mut rt, set.0, Ok(rules_applied(&set.1)));
    let rename = calls(&rt, WsRequestType::SubagentSettingsSet).pop().unwrap();
    assert_eq!(rename.1["upsertProfiles"][0]["previousId"], json!("codex-2"));
    assert_eq!(rename.1["upsertProfiles"][0]["profile"]["id"], json!("codex-fast"));
    assert_eq!(rename.1["upsertProfiles"][0]["profile"]["description"], json!("Quick fixes"), "the rename is built on the saved note");
}

fn rules_applied(input: &Value) -> Value {
    model::settings::subagents::apply_input(&view(), input)
}

#[test]
fn add_and_delete_profiles() {
    let mut rt = opened();
    tap(&mut rt, "add-profile");
    let set = calls(&rt, WsRequestType::SubagentSettingsSet).pop().unwrap();
    let upserts = set.1["upsertProfiles"].as_array().unwrap();
    assert_eq!(upserts.last().unwrap()["profile"]["id"], json!("claude-2"));
    assert_eq!(rt.state.subagents_ui.expanded.as_deref(), Some("claude-2"));
    reply(&mut rt, set.0, Ok(rules_applied(&set.1)));
    edit(&mut rt, |s| s.subagents_change(super::Change::Delete("codex-2".into())));
    let del = calls(&rt, WsRequestType::SubagentSettingsSet).pop().unwrap();
    assert_eq!(del.1, json!({ "deleteProfiles": ["codex-2"] }));
}

#[test]
fn after_a_refusal_the_next_change_waits_for_the_host_to_be_read_again() {
    let mut rt = opened();
    tap(&mut rt, "max-running-inc");
    tap(&mut rt, "max-depth-inc");
    let (call, _) = calls(&rt, WsRequestType::SubagentSettingsSet).pop().unwrap();
    reply(&mut rt, call, Err(WsError { code: "FORBIDDEN".into(), message: "read-only".into(), details: None }));
    assert_eq!(calls(&rt, WsRequestType::SubagentSettingsSet).len(), 1, "the depth change waits for the re-read");
    let (read, _) = calls(&rt, WsRequestType::SubagentSettingsGet).pop().unwrap();
    let mut fresh = view();
    fresh["maxDepth"] = json!(3);
    reply(&mut rt, read, Ok(fresh));
    let sets = calls(&rt, WsRequestType::SubagentSettingsSet);
    assert_eq!(sets.len(), 2);
    assert_eq!(sets[1].1, json!({ "maxDepth": 2 }), "the change is built on what the host holds now");
}

/// The composer's agents: Claude and Codex, plus Gemini, which no profile names yet.
fn with_composer_agents(rt: &mut Runtime<State>) {
    edit(rt, |s| {
        // As the host's agent read lands: the acp model learns the configs too, so it can
        // prepare them.
        s.agents_loaded(Some(json!([
            { "id": "claude-acp", "name": "Claude Agent", "command": "claude-acp" },
            { "id": "codex-acp", "name": "Codex", "command": "codex-acp" },
            { "id": "gemini", "name": "Gemini CLI", "command": "gemini" }
        ])));
        s.session.composer.selector.catalogs.on_read("claude-acp", Some(json!({
            "models": { "currentModelId": "sonnet", "availableModels": [{ "modelId": "sonnet", "name": "Sonnet" }, { "modelId": "opus", "name": "Opus" }] },
            "modes": { "currentModeId": "default", "availableModes": [{ "id": "default", "name": "Default" }, { "id": "plan", "name": "Plan" }] }
        })));
        s.session.composer.selector.catalogs.on_read("codex-acp", Some(json!({
            "modelOption": { "id": "model", "name": "Model", "category": "model", "type": "select", "currentValue": "gpt-5", "options": [{ "value": "gpt-5", "name": "GPT-5" }] }
        })));
    });
}

/// The key of the element labelled `label`.
fn keyed(rt: &Runtime<State>, label: &str) -> String {
    rt.elements().iter().find(|e| e.label.as_deref() == Some(label) && !e.exiting).and_then(|e| e.key.clone()).unwrap_or_else(|| panic!("nothing labelled {label}"))
}

fn last_upsert(rt: &Runtime<State>) -> Value {
    let set = calls(rt, WsRequestType::SubagentSettingsSet).pop().expect("a save");
    set.1["upsertProfiles"].as_array().unwrap().last().unwrap()["profile"].clone()
}

#[test]
fn each_installed_profile_has_a_model_chip_naming_its_model() {
    let mut rt = opened();
    with_composer_agents(&mut rt);
    assert!(present(&rt, "model-chip"));
    assert!(rt.elements().iter().any(|e| e.label.as_deref() == Some("Model for claude: Sonnet")), "the saved list's current model");
}

#[test]
fn a_model_pick_saves_it_on_the_profile() {
    let mut rt = opened();
    with_composer_agents(&mut rt);
    edit(&mut rt, |s| s.subagents_model_menu("claude", true));
    let opus = keyed(&rt, "Opus");
    tap(&mut rt, &opus);
    let profile = last_upsert(&rt);
    assert_eq!(profile["agentId"], json!("claude-acp"));
    assert_eq!(profile["model"], json!("opus"));
    assert_eq!(rt.state.subagents_ui.model_menu, None, "the menu closes");
}

#[test]
fn another_agents_model_moves_the_profile_with_its_option_value() {
    let mut rt = opened();
    with_composer_agents(&mut rt);
    edit(&mut rt, |s| s.subagents_model_menu("codex-2", true));
    let sonnet = keyed(&rt, "Claude Agent · Sonnet");
    tap(&mut rt, &sonnet);
    let profile = last_upsert(&rt);
    assert_eq!((profile["id"].clone(), profile["agentId"].clone(), profile["model"].clone(), profile["mode"].clone()), (json!("codex-2"), json!("claude-acp"), json!("sonnet"), Value::Null));
    let mut rt = opened();
    with_composer_agents(&mut rt);
    edit(&mut rt, |s| s.subagents_pick_model("codex-2", "codex-acp", "gpt-5"));
    assert_eq!(last_upsert(&rt)["configOptions"], json!({ "model": "gpt-5" }), "a config-option model is saved in its option too");
}

#[test]
fn the_pickers_agents_are_the_composers_that_the_host_can_start() {
    let mut rt = opened();
    with_composer_agents(&mut rt);
    let tabs = |rt: &Runtime<State>, id: &str| {
        let view = rt.state.subagents_view().unwrap();
        let all = model::settings::subagents::profiles_of(&view);
        let p = all.iter().find(|p| p["id"] == json!(id)).unwrap().clone();
        rt.state.subagent_tabs(&p, &all).into_iter().map(|(a, _)| a).collect::<Vec<_>>()
    };
    assert_eq!(tabs(&rt, "codex-2"), ["claude-acp", "codex-acp"], "Gemini has no profile, so the host cannot start it");
    assert_eq!(tabs(&rt, "claude"), ["claude-acp"], "an agent's only profile stays on it");
    edit(&mut rt, |s| s.session.composer.agents.retain(|a| a.id != "claude-acp"));
    assert_eq!(tabs(&rt, "codex-2"), ["codex-acp"], "an agent gone from the composer is gone here");
}

#[test]
fn the_mode_row_shows_the_agents_modes_and_saves_a_pick() {
    let mut rt = opened();
    with_composer_agents(&mut rt);
    edit(&mut rt, |s| s.subagents_toggle("claude"));
    assert!(present(&rt, "mode-field"), "the saved list's modes show at once");
    edit(&mut rt, |s| s.subagents_mode_act("claude", ui::composer::controls::ControlAct::Mode("plan".into())));
    assert_eq!(last_upsert(&rt)["mode"], json!("plan"));
}

#[test]
fn an_agent_with_no_known_modes_loads_them_when_its_row_opens() {
    let mut rt = opened();
    with_composer_agents(&mut rt);
    // The agent is prepared in the open project.
    edit(&mut rt, |s| s.select_project("p-a"));
    edit(&mut rt, |s| s.subagents_toggle("codex"));
    assert!(present(&rt, "mode-note"), "Loading modes… while the agent starts");
    let cwd = rt.state.active_project().and_then(|p| p.path.clone()).unwrap_or_default();
    let status = rt.state.session.chat.acp.prepare_status("codex-acp", &cwd);
    assert!(status.preparing || status.prepared || status.error.is_some(), "opening the row prepares the agent");
}

#[test]
fn an_open_rows_agent_is_prepared_again_when_its_prepared_chat_goes_away() {
    let mut rt = opened();
    with_composer_agents(&mut rt);
    // The agent is prepared in the open project.
    edit(&mut rt, |s| s.select_project("p-a"));
    edit(&mut rt, |s| s.subagents_toggle("codex"));
    let cwd = rt.state.active_project().and_then(|p| p.path.clone()).unwrap_or_default();
    let key = model::acp::State::prepare_key("codex-acp", &cwd);
    let busy = |rt: &Runtime<State>| {
        let status = rt.state.session.chat.acp.prepare_status("codex-acp", &cwd);
        status.preparing || status.prepared
    };
    assert!(busy(&rt), "opening the row prepares the agent");
    edit(&mut rt, |s| s.acp_step(model::acp::Event::CancelPreparedChat(key.clone())));
    assert!(!busy(&rt), "the prepared chat went away");
    edit(&mut rt, State::subagents_tick);
    assert!(busy(&rt), "the open row prepares its agent again");
    edit(&mut rt, |s| s.subagents_toggle("codex"));
    edit(&mut rt, |s| s.acp_step(model::acp::Event::CancelPreparedChat(key.clone())));
    edit(&mut rt, State::subagents_tick);
    assert!(!busy(&rt), "a closed row prepares nothing");
}

/// The store reads of `config`'s saved model list sent so far.
fn catalog_reads(rt: &Runtime<State>, config: &str) -> Vec<u64> {
    let key = model::selector::model_catalog_key(config);
    calls(rt, WsRequestType::StoreRead).into_iter().filter(|(_, p)| p["key"].as_str().is_some_and(|k| k.ends_with(&key))).map(|(c, _)| c).collect()
}

#[test]
fn a_failed_model_list_read_is_not_asked_again_every_frame() {
    let mut rt = opened();
    edit(&mut rt, |s| s.select_project("p-a"));
    edit(&mut rt, |s| s.subagents_toggle("claude"));
    let reads = catalog_reads(&rt, "claude-acp");
    assert_eq!(reads.len(), 1, "opening the row reads the saved list");
    reply(&mut rt, reads[0], Err(WsError { code: "STORE".into(), message: "unreadable".into(), details: None }));
    for _ in 0..5 {
        edit(&mut rt, State::subagents_tick);
    }
    assert_eq!(catalog_reads(&rt, "claude-acp").len(), 1, "the open row does not read the store again each frame");
    edit(&mut rt, |s| s.subagents_model_menu("claude", true));
    assert_eq!(catalog_reads(&rt, "claude-acp").len(), 2, "opening the model menu asks again");
}

#[test]
fn an_agent_that_dies_before_its_session_starts_shows_an_error_not_a_respawn() {
    let mut rt = opened();
    with_composer_agents(&mut rt);
    edit(&mut rt, |s| s.select_project("p-a"));
    edit(&mut rt, |s| s.subagents_toggle("codex"));
    let spawns = calls(&rt, WsRequestType::SpawnAgent);
    assert_eq!(spawns.len(), 1, "opening the row starts the agent");
    reply(&mut rt, spawns[0].0, Ok(json!({ "agentId": "agent-c", "capabilities": {} })));
    // The page's tick sees the agent the prepare runs on.
    edit(&mut rt, State::subagents_tick);
    edit(&mut rt, |s| {
        s.flush_chat();
    });
    let (create, _) = calls(&rt, WsRequestType::CreateSession).pop().expect("the agent's session is asked for");
    edit(&mut rt, |s| {
        let gone = serde_json::from_value(json!({ "agentId": "agent-c", "reason": "killed" })).expect("event");
        s.acp_step(model::acp::Event::AgentDisconnected(gone));
    });
    reply(&mut rt, create, Ok(json!({ "sessionId": "warm-c" })));
    for _ in 0..5 {
        edit(&mut rt, State::subagents_tick);
    }
    assert_eq!(calls(&rt, WsRequestType::SpawnAgent).len(), 1, "the agent is not started again every frame");
    let cwd = rt.state.active_project().and_then(|p| p.path.clone()).unwrap_or_default();
    let status = rt.state.session.chat.acp.prepare_status("codex-acp", &cwd);
    assert!(!status.prepared && !status.preparing);
    let error = status.error.expect("the prepare records the error");
    assert_eq!(error["label"], json!("The agent stopped while starting"));
    assert!(present(&rt, "mode-retry"), "the row offers Try again");
    tap(&mut rt, "mode-retry");
    assert_eq!(calls(&rt, WsRequestType::SpawnAgent).len(), 2, "Try again starts the agent again");
}

/// `subagent-settings-group.tsx:123,167`: each group says what it holds.
#[test]
fn each_group_has_its_description() {
    let rt = opened();
    let texts: Vec<String> = rt.elements().into_iter().filter(|e| !e.exiting).filter_map(|e| e.text).collect();
    for words in ["Concurrency and nesting limits for sub-agents.", "Agent presets available to calling chats."] {
        assert!(texts.iter().any(|t| t == words), "missing {words:?}");
    }
}
