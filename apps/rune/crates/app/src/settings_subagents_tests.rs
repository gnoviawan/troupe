use client::ws::{Command, Output};
use rune::{Runtime, TextEdit};
use serde_json::{Value, json};
use troupe_protocol::ws::{WsError, WsRequestType};

use super::PAGE;
use crate::State;
use crate::model_picker::PickFor;
use model::selector::ChoiceSection;
use ui::composer::selector::SelectorAct;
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

fn last_upsert(rt: &Runtime<State>) -> Value {
    let set = calls(rt, WsRequestType::SubagentSettingsSet).pop().expect("a save");
    set.1["upsertProfiles"].as_array().unwrap().last().unwrap()["profile"].clone()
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
    act(&mut rt, "claude", SelectorAct::Open(true));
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

/// One act on a profile's selector, as its chip and panel send it.
fn act(rt: &mut Runtime<State>, id: &'static str, act: SelectorAct) {
    rt.update_if(move |s, tx| {
        s.picker_act(&PickFor::Profile(id.to_owned()), act, tx);
        true
    });
    rt.frame(0.016);
    rt.frame(0.032);
}

fn set_option(option_id: &str, value: &str) -> SelectorAct {
    SelectorAct::SetOption { option_id: option_id.into(), value: value.into() }
}

fn pick(config_id: Option<&str>, model_id: &str, values: Option<&[(&str, &str)]>) -> SelectorAct {
    SelectorAct::PickModel {
        config_id: config_id.map(str::to_owned),
        model_id: model_id.into(),
        values: values.map(|v| v.iter().map(|(k, v)| ((*k).to_owned(), (*v).to_owned())).collect()),
    }
}

/// The profile's selector as its chip draws it.
fn spec_sections(rt: &Runtime<State>, id: &str) -> Vec<ChoiceSection> {
    let view = rt.state.subagents_view().unwrap();
    let all = model::settings::subagents::profiles_of(&view);
    let p = all.iter().find(|p| p["id"] == json!(id)).unwrap();
    let spec = rt.state.subagent_selector_spec(p, &all);
    spec.edit_sections.into_iter().chain(spec.rest_sections).collect()
}

/// Claude's options cache: two models and a Thinking level.
fn claude_cache(rt: &mut Runtime<State>, config_options: Value) {
    edit(rt, move |s| {
        s.session.chat.acp.agent_options_cache.insert(
            "claude-acp".into(),
            json!({
                "models": { "currentModelId": "opus", "availableModels": [
                    { "modelId": "opus", "name": "Opus 5.5" },
                    { "modelId": "sonnet", "name": "Sonnet" }
                ] },
                "configOptions": config_options
            }),
        );
    });
}

fn thinking() -> Value {
    json!({ "id": "thought_level", "name": "Thinking", "category": "thought_level", "type": "select", "currentValue": "medium",
            "options": [ { "value": "low", "name": "Low" }, { "value": "medium", "name": "Medium" }, { "value": "high", "name": "High" } ] })
}

#[test]
fn a_profiles_chip_is_the_composer_pill_with_its_model_and_thinking_level() {
    let mut rt = opened();
    with_composer_agents(&mut rt);
    edit(&mut rt, |s| {
        let mut view = view();
        view["profiles"][0]["model"] = json!("opus");
        s.subagents_ui.host = Some(view);
    });
    claude_cache(&mut rt, json!([thinking()]));
    let chip = rt.elements().into_iter().find(|e| e.key.as_deref() == Some("subagent-profile-claude-agent")).expect("the composer's pill");
    assert_eq!(chip.label.as_deref(), Some("Opus 5.5. Medium. Agent and model. Currently Claude Agent"));
    let words: Vec<String> = rt.elements().into_iter().filter_map(|e| e.text).collect();
    assert!(words.iter().any(|w| w == "Opus 5.5"), "the model is its own span: {words:?}");
    assert!(words.iter().any(|w| w == "Medium"), "and the effort its own: {words:?}");

    tap(&mut rt, "subagent-profile-claude-agent");
    assert_eq!(rt.state.model_picker.open, Some(PickFor::Profile("claude".into())), "the pill opens the panel");
    assert!(present(&rt, "subagent-profile-claude-selector-search"), "the panel is the composer's, with its search");
    act(&mut rt, "claude", set_option("thought_level", "high"));
    assert_eq!(
        last_upsert(&rt),
        json!({ "id": "claude", "agentId": "claude-acp", "enabled": true, "model": "opus", "mode": null, "configOptions": { "thought_level": "high" }, "approvals": "ask", "description": null })
    );
}

#[test]
fn a_model_on_the_profiles_own_tab_saves_it_with_its_values() {
    let mut rt = opened();
    with_composer_agents(&mut rt);
    act(&mut rt, "claude", SelectorAct::Open(true));
    act(&mut rt, "claude", pick(None, "opus", None));
    assert_eq!(
        last_upsert(&rt),
        json!({ "id": "claude", "agentId": "claude-acp", "enabled": true, "model": "opus", "mode": null, "configOptions": {}, "approvals": "ask", "description": null })
    );
    assert_eq!(rt.state.model_picker.open, Some(PickFor::Profile("claude".into())), "the panel stays open, as the composer's does");
    act(&mut rt, "claude", pick(Some("claude-acp"), "sonnet", Some(&[("thought_level", "high")])));
    assert_eq!(rt.state.subagents_view().unwrap()["profiles"][0]["model"], json!("sonnet"));
    assert_eq!(rt.state.subagents_view().unwrap()["profiles"][0]["configOptions"], json!({ "thought_level": "high" }), "a favorite's values come with it");
}

#[test]
fn a_config_option_model_is_saved_in_its_option_too() {
    let mut rt = opened();
    with_composer_agents(&mut rt);
    act(&mut rt, "codex-2", SelectorAct::Open(true));
    act(&mut rt, "codex-2", pick(None, "gpt-5", None));
    assert_eq!(
        last_upsert(&rt),
        json!({ "id": "codex-2", "agentId": "codex-acp", "enabled": false, "model": "gpt-5", "mode": null, "configOptions": { "model": "gpt-5" }, "approvals": "ask", "description": null })
    );
}

#[test]
fn another_agents_tab_moves_the_profile_there() {
    let mut rt = opened();
    with_composer_agents(&mut rt);
    act(&mut rt, "codex-2", SelectorAct::Open(true));
    assert!(present(&rt, "subagent-profile-codex-2-tab-claude-acp"), "the panel offers the agents the host can start");
    assert!(!present(&rt, "subagent-profile-codex-2-tab-gemini"), "and not one no profile names");
    act(&mut rt, "codex-2", pick(Some("claude-acp"), "sonnet", Some(&[("thought_level", "low")])));
    assert_eq!(
        last_upsert(&rt),
        json!({ "id": "codex-2", "agentId": "claude-acp", "enabled": false, "model": "sonnet", "mode": null, "configOptions": { "thought_level": "low" }, "approvals": "ask", "description": null })
    );

    let mut rt = opened();
    with_composer_agents(&mut rt);
    act(&mut rt, "codex-2", SelectorAct::Open(true));
    tap(&mut rt, "subagent-profile-codex-2-tab-claude-acp");
    assert_eq!(
        last_upsert(&rt),
        json!({ "id": "codex-2", "agentId": "claude-acp", "enabled": false, "model": null, "mode": null, "configOptions": {}, "approvals": "ask", "description": null }),
        "a tab alone moves the profile with that agent's defaults"
    );
}

/// React's `ProfileRow` hands the agent's whole option list to the composer picker, so a
/// profile sets Context and the agent's other session options too; `onSetConfig` stores a
/// boolean as its string.
#[test]
fn a_profile_saves_context_and_on_off_options() {
    let mut rt = opened();
    with_composer_agents(&mut rt);
    claude_cache(
        &mut rt,
        json!([
            { "id": "context", "name": "Context", "category": "model_config", "type": "select", "currentValue": "200k",
              "options": [ { "value": "200k", "name": "200K" }, { "value": "1m", "name": "1M" } ] },
            { "id": "web_search", "name": "Web search", "category": "other", "type": "boolean", "currentValue": false }
        ]),
    );
    act(&mut rt, "claude", SelectorAct::Open(true));
    act(&mut rt, "claude", set_option("context", "1m"));
    let set = calls(&rt, WsRequestType::SubagentSettingsSet).pop().expect("a save");
    assert_eq!(last_upsert(&rt)["configOptions"], json!({ "context": "1m" }));
    reply(&mut rt, set.0, Ok(rules_applied(&set.1)));
    act(&mut rt, "claude", SelectorAct::ToggleOption { option_id: "web_search".into(), checked: true });
    assert_eq!(last_upsert(&rt)["configOptions"], json!({ "context": "1m", "web_search": "true" }), "the saved Context value is kept");
}

/// React's `oppositeFastModeValue`: a Fast option that is a select of `on`/`off` values saves
/// its own "on", not a boolean string, and reads On afterwards.
#[test]
fn a_select_fast_option_saves_its_on_value_and_reads_on_again() {
    let mut rt = opened();
    with_composer_agents(&mut rt);
    claude_cache(
        &mut rt,
        json!([{ "id": "fast", "name": "Fast mode", "category": "other", "type": "select", "currentValue": "off",
                 "options": [ { "value": "off", "name": "Off" }, { "value": "on", "name": "On" } ] }]),
    );
    let fast = |rt: &Runtime<State>| {
        spec_sections(rt, "claude").into_iter().find_map(|s| match s {
            ChoiceSection::Toggle { option_id, checked, .. } if option_id == "fast" => Some(checked),
            _ => None,
        })
    };
    assert_eq!(fast(&rt), Some(false), "Fast rests off");
    act(&mut rt, "claude", SelectorAct::Open(true));
    act(&mut rt, "claude", SelectorAct::ToggleOption { option_id: "fast".into(), checked: true });
    assert_eq!(last_upsert(&rt)["configOptions"], json!({ "fast": "on" }));
    assert_eq!(fast(&rt), Some(true), "the saved value reads On");
}

#[test]
fn each_installed_profile_has_a_model_chip_naming_its_model() {
    let mut rt = opened();
    with_composer_agents(&mut rt);
    let chip = rt.elements().into_iter().find(|e| e.key.as_deref() == Some("subagent-profile-claude-agent")).expect("the chip");
    assert_eq!(chip.label.as_deref(), Some("Sonnet. Agent and model. Currently Claude Agent"), "the saved list's current model");
}

#[test]
fn a_profiles_flyout_closes_when_focus_leaves_it() {
    let mut rt = opened();
    with_composer_agents(&mut rt);
    act(&mut rt, "claude", SelectorAct::Open(true));
    act(&mut rt, "claude", SelectorAct::ToggleFlyout(Some("web_search".into())));
    let tick = |rt: &mut Runtime<State>, focused: &str| rt.state.selector_flyout_focus_tick(Some(focused));
    assert!(!tick(&mut rt, "subagent-profile-claude-opt-flyout-web_search-on"), "focus inside keeps it open");
    assert!(!tick(&mut rt, "subagent-profile-claude-opt-web_search"), "its own trigger keeps it open");
    assert!(tick(&mut rt, "subagent-profile-claude-selector-search"), "focus elsewhere closes it");
    assert_eq!(rt.state.model_picker.panel.open_flyout, None);
}

#[test]
fn a_cache_with_only_a_thinking_option_keeps_the_saved_model_list() {
    let mut rt = opened();
    with_composer_agents(&mut rt);
    edit(&mut rt, |s| {
        s.session.chat.acp.agent_options_cache.insert("claude-acp".into(), json!({ "configOptions": [thinking()] }));
    });
    act(&mut rt, "claude", SelectorAct::Open(true));
    act(&mut rt, "claude", pick(None, "opus", None));
    assert_eq!(
        last_upsert(&rt),
        json!({ "id": "claude", "agentId": "claude-acp", "enabled": true, "model": "opus", "mode": null, "configOptions": {}, "approvals": "ask", "description": null })
    );
    let chip = rt.elements().into_iter().find(|e| e.key.as_deref() == Some("subagent-profile-claude-agent")).expect("the composer's pill");
    assert_eq!(chip.label.as_deref(), Some("Opus. Medium. Agent and model. Currently Claude Agent"), "the saved list's models and the cached Thinking level both show");
}

/// Audit S6/S7: Add profile is a secondary action like every other settings "Add", and the
/// new profile's editor, at the end of the list, scrolls into view with the caret in Name.
#[test]
fn add_profile_brings_the_new_editor_into_view() {
    let mut rt = runtime_at((1280.0, 520.0));
    edit(&mut rt, |s| s.open_settings(Some(PAGE)));
    let (call, _) = calls(&rt, WsRequestType::SubagentSettingsGet).pop().expect("the page reads the settings");
    reply(&mut rt, call, Ok(view()));
    tap(&mut rt, "add-profile");
    for _ in 0..20 {
        rt.frame(0.1);
    }
    let name = rt
        .elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some("name-input") && !e.exiting)
        .expect("the new profile's editor shows");
    assert!(name.rect[1] >= 0.0 && name.rect[1] + name.rect[3] <= 520.0, "its Name field is on screen: {:?}", name.rect);
    let mut focused = None;
    rt.update(|_, tx| focused = tx.focused().map(str::to_owned));
    assert_eq!(focused.as_deref(), Some("name-input"), "the caret is in the new profile's Name");
}

#[test]
fn a_profiles_delete_asks_first() {
    let mut rt = opened();
    edit(&mut rt, |s| s.subagents_ui.menu = Some("codex-2".into()));
    tap(&mut rt, &format!("{}-codex-2-item2", super::MENU));
    assert_eq!(calls(&rt, WsRequestType::SubagentSettingsSet).len(), 0, "the menu row only asks");
    assert!(present(&rt, "subagent-profile-delete-dialog"));
    tap(&mut rt, "cancel");
    assert_eq!(calls(&rt, WsRequestType::SubagentSettingsSet).len(), 0);
    assert_eq!(rt.state.subagents_ui.deleting, None);

    edit(&mut rt, |s| s.subagents_ui.menu = Some("codex-2".into()));
    tap(&mut rt, &format!("{}-codex-2-item2", super::MENU));
    tap(&mut rt, "confirm");
    assert_eq!(calls(&rt, WsRequestType::SubagentSettingsSet).len(), 1);
}

/// Two OpenCode profiles, with the options OpenCode 2.6 reports: modes only as a config option.
fn opencode_opened() -> Runtime<State> {
    let mut rt = runtime_at((1280.0, 1000.0));
    edit(&mut rt, |s| {
        s.agents_loaded(Some(json!([{ "id": "acp-registry:opencode", "name": "OpenCode", "command": "opencode", "args": ["acp"] }])));
        s.open_settings(Some(PAGE));
        s.session.chat.acp.agent_options_cache.insert("acp-registry:opencode".into(), json!({ "configOptions": [
            { "id": "model", "name": "Model", "category": "model", "type": "select", "currentValue": "m/a", "options": [{ "value": "m/a", "name": "Model A" }] },
            { "id": "mode", "name": "Session Mode", "category": "mode", "type": "select", "currentValue": "build", "options": [
                { "value": "build", "name": "Build" }, { "value": "plan", "name": "Plan" }, { "value": "troupe-ask", "name": "Ask first", "description": "Asks before it changes files, runs commands or uses apps." }
            ] }
        ] }));
    });
    let (call, _) = calls(&rt, WsRequestType::SubagentSettingsGet).pop().unwrap();
    let profile = |id: &str, mode: Value| json!({ "id": id, "agentId": "acp-registry:opencode", "enabled": true, "model": null, "mode": mode, "configOptions": {}, "approvals": "ask", "description": null, "agentName": "OpenCode", "implicit": false });
    reply(&mut rt, call, Ok(json!({ "enabled": true, "maxRunning": 3, "maxDepth": 1, "profiles": [profile("opencode", Value::Null), profile("opencode-fast", json!("build"))] })));
    rt
}

#[test]
fn an_opencode_profile_shows_ask_first_and_warns_of_other_modes() {
    use crate::settings_subagent_picker::ModeField;
    let mut rt = opencode_opened();
    assert!(present(&rt, "shield"), "the profile in build is marked");
    edit(&mut rt, |s| s.subagents_toggle("opencode"));
    let p = rt.state.subagents_profile("opencode").unwrap();
    assert!(!rt.state.subagent_skips(&p));
    let ModeField::Ready(modes) = rt.state.subagent_mode_field(&p) else { panic!("modes from the config option") };
    assert_eq!(modes["currentModeId"], "troupe-ask");
    assert!(present(&rt, "mode-field") && !present(&rt, "mode-warning"));
    edit(&mut rt, |s| s.subagents_mode_act("opencode", ui::composer::controls::ControlAct::Mode("plan".into())));
    assert_eq!(last_upsert(&rt)["mode"], json!("plan"));
    assert!(present(&rt, "mode-warning"));
}

/// Not a check: renders the profiles to `opencode-subagents*.png` in the temp dir.
#[test]
#[ignore]
fn opencode_subagents_png() {
    let mut rt = opencode_opened();
    for (id, name) in [("opencode", "opencode-subagents-default"), ("opencode-fast", "opencode-subagents")] {
        edit(&mut rt, move |s| s.subagents_toggle(id));
        rt.frame(rt.state.now + 2.0);
        rt.frame(rt.state.now + 4.0);
        let px = rt.capture_subtree_pixels("profiles-card").unwrap();
        let (w, h) = px.size();
        image::save_buffer(std::env::temp_dir().join(format!("{name}.png")), &px.rgba(), w, h, image::ColorType::Rgba8).unwrap();
    }
}
