use client::ws::{Command, Output};
use model::acp::Event;
use rune::Runtime;
use serde_json::{Value, json};
use troupe_protocol::ws::WsRequestType;

use crate::State;
use crate::tests::{present, tap};

fn chat_with_options() -> Runtime<State> {
    let mut s = crate::tests::showing_alpha();
    s.apply(Output::Reply { call: 8, result: Ok(None) });
    s.apply(Output::Reply { call: 9, result: Ok(None) });
    let mut rt = Runtime::new(s, crate::view, (1280.0, 800.0), rune::Env::new(true, 1.0));
    rt.frame(0.0);
    rt.update_if(|s, _| {
        s.install_new_chat("chat-1", "agent-1");
        let created = json!({
            "agentId": "agent-1",
            "sessionId": "chat-1",
            "modes": { "currentModeId": "default", "availableModes": [
                { "id": "default", "name": "Default", "description": "Ask before edits" },
                { "id": "acceptEdits", "name": "Accept edits", "description": "Edit without asking" },
            ] },
            "configOptions": [{ "id": "model", "name": "Model", "category": "model", "type": "select",
                "currentValue": "matrix-large",
                "options": [{ "value": "matrix-large", "name": "Matrix Large" }, { "value": "matrix-fast", "name": "Matrix Fast" }] }],
        });
        s.acp_step(Event::SessionCreated(serde_json::from_value(created).expect("created")));
        s.session.workspace.step(model::workspace::Event::AddAgentChatTab("chat-1".into(), None));
        true
    });
    rt.frame(0.05);
    rt
}

fn sent(s: &State, kind: WsRequestType) -> Vec<Value> {
    s.session.sync
        .sent
        .iter()
        .filter_map(|c| match c {
            Command::Call { kind: k, payload, .. } if *k == kind => Some(payload.clone()),
            _ => None,
        })
        .collect()
}

fn reply(rt: &mut Runtime<State>, result: Value) {
    let call = rt.state.session.sync.last_call();
    rt.update_if(|s, _| {
        s.apply(Output::Reply { call, result: Ok(Some(result.clone())) });
        true
    });
    rt.frame(0.2);
}

#[test]
fn the_mode_chip_switches_the_chat_mode_through_the_model() {
    let mut rt = chat_with_options();
    assert!(present(&rt, "composer-chat-chat-1-mode"), "the chat shows its mode chip");
    tap(&mut rt, "composer-chat-chat-1-mode");
    tap(&mut rt, "composer-chat-chat-1-mode-acceptEdits");
    assert_eq!(
        sent(&rt.state, WsRequestType::SetMode),
        [json!({ "agentId": "agent-1", "sessionId": "chat-1", "modeId": "acceptEdits" })]
    );
    reply(&mut rt, Value::Null);
    let modes = &rt.state.session.chat.acp.sessions["chat-1"].rest["modes"];
    assert_eq!(modes["currentModeId"], "acceptEdits", "the acknowledged mode is the chat's");
}

#[test]
fn the_chat_chip_names_the_model_and_its_menu_picks_another() {
    let mut rt = chat_with_options();
    let host = crate::composer::Host::Chat("chat-1".into());
    assert_eq!(rt.state.agent_label(&host).as_deref(), Some("Matrix Large"));
    rt.update_if(|s, tx| {
        s.composer_pick_agent(&host, "matrix-fast", tx);
        true
    });
    rt.frame(0.1);
    reply(&mut rt, Value::Null);
    assert_eq!(
        sent(&rt.state, WsRequestType::SetConfigOption),
        [json!({ "agentId": "agent-1", "sessionId": "chat-1", "configId": "model", "valueId": "matrix-fast" })],
        "a pick reads the saved picks, then sets the model option"
    );
}

#[test]
fn the_context_ring_shows_once_the_conversation_uses_the_window() {
    let mut rt = chat_with_options();
    let usage = |used: f64| json!({ "_onUsageUpdate": { "agentId": "agent-1", "sessionId": "chat-1", "used": used, "size": 200000.0 } });
    rt.update_if(|s, _| {
        s.acp_step(serde_json::from_value(json!({ "_onUserPrompt": [{ "agentId": "agent-1", "sessionId": "chat-1", "turnId": "t1", "blocks": [{ "type": "text", "text": "hi" }] }, 3] })).expect("prompt"));
        s.acp_step(serde_json::from_value(usage(18000.0)).expect("usage"));
        true
    });
    rt.frame(0.1);
    assert!(!present(&rt, "composer-chat-chat-1-context"), "the first report is the baseline");
    rt.update_if(|s, _| {
        s.acp_step(serde_json::from_value(usage(66000.0)).expect("usage"));
        true
    });
    rt.frame(0.2);
    tap(&mut rt, "composer-chat-chat-1-context");
    assert!(present(&rt, "composer-chat-chat-1-context-card"), "the ring opens the context card");
}

/// `RollingText`: the card's "N% used" and "N left" are rolling labels, so a new usage report
/// changes the label the card shows and the digits roll to it instead of swapping.
#[test]
fn the_context_card_rolls_its_percent_and_tokens_left() {
    let mut rt = chat_with_options();
    let usage = |used: f64| json!({ "_onUsageUpdate": { "agentId": "agent-1", "sessionId": "chat-1", "used": used, "size": 200000.0 } });
    rt.update_if(|s, _| {
        s.acp_step(serde_json::from_value(json!({ "_onUserPrompt": [{ "agentId": "agent-1", "sessionId": "chat-1", "turnId": "t1", "blocks": [{ "type": "text", "text": "hi" }] }, 3] })).expect("prompt"));
        s.acp_step(serde_json::from_value(usage(18000.0)).expect("usage"));
        s.acp_step(serde_json::from_value(usage(66000.0)).expect("usage"));
        true
    });
    rt.frame(0.2);
    tap(&mut rt, "composer-chat-chat-1-context");
    let label = |rt: &rune::Runtime<State>, key: &str| {
        rt.elements().into_iter().find(|e| e.key.as_deref() == Some(key) && !e.exiting && e.role == "text").and_then(|e| e.label)
    };
    assert_eq!(label(&rt, "composer-chat-chat-1-context-percent").as_deref(), Some("33% used"));
    assert_eq!(label(&rt, "composer-chat-chat-1-context-left").as_deref(), Some("134K left"));
    rt.update_if(|s, _| {
        s.acp_step(serde_json::from_value(usage(70000.0)).expect("usage"));
        true
    });
    rt.frame(0.2);
    assert_eq!(label(&rt, "composer-chat-chat-1-context-percent").as_deref(), Some("35% used"), "the label follows the report");
    assert_eq!(label(&rt, "composer-chat-chat-1-context-left").as_deref(), Some("130K left"));
}

/// `motion-reduce:transition-none`: under reduced motion the card's digits land at once, where
/// they otherwise roll on a spring and are still moving a frame after the report.
#[test]
fn the_context_card_digits_land_at_once_under_reduced_motion() {
    // The reels of the percent label: where each is drawn against where it is headed.
    fn in_flight(reduced: bool) -> bool {
        let mut rt = chat_with_options();
        let usage = |used: f64| json!({ "_onUsageUpdate": { "agentId": "agent-1", "sessionId": "chat-1", "used": used, "size": 200000.0 } });
        rt.update_if(|s, _| {
            s.acp_step(serde_json::from_value(json!({ "_onUserPrompt": [{ "agentId": "agent-1", "sessionId": "chat-1", "turnId": "t1", "blocks": [{ "type": "text", "text": "hi" }] }, 3] })).expect("prompt"));
            s.acp_step(serde_json::from_value(usage(18000.0)).expect("usage"));
            s.acp_step(serde_json::from_value(usage(66000.0)).expect("usage"));
            true
        });
        rt.frame(0.2);
        tap(&mut rt, "composer-chat-chat-1-context");
        rt.frame(1.0);
        rt.set_system_reduced_motion(reduced);
        rt.update_if(|s, _| {
            s.acp_step(serde_json::from_value(usage(110000.0)).expect("usage"));
            true
        });
        rt.frame(0.016);
        let moving = rt
            .elements()
            .into_iter()
            .filter(|e| !e.exiting && e.key.as_deref().is_some_and(|k| k.starts_with("composer-chat-chat-1-context-percent.") && k.ends_with(".t")))
            .any(|e| e.moving);
        moving
    }
    assert!(in_flight(false), "the digits roll by default");
    assert!(!in_flight(true), "reduced motion shows the new value at once");
}

/// `ContextUsageIndicator`: a meaningful reported cost adds "Reported cost" to the card, and the
/// selector's Context row names it in its hover text (`ContextSummary`).
#[test]
fn the_context_card_shows_the_reported_cost() {
    let mut rt = chat_with_options();
    let usage = |used: f64, amount: f64| {
        json!({ "_onUsageUpdate": { "agentId": "agent-1", "sessionId": "chat-1", "used": used, "size": 200000.0,
            "cost": { "amount": amount, "currency": "USD" } } })
    };
    rt.update_if(|s, _| {
        s.acp_step(serde_json::from_value(json!({ "_onUserPrompt": [{ "agentId": "agent-1", "sessionId": "chat-1", "turnId": "t1", "blocks": [{ "type": "text", "text": "hi" }] }, 3] })).expect("prompt"));
        s.acp_step(serde_json::from_value(usage(18000.0, 0.0)).expect("usage"));
        s.acp_step(serde_json::from_value(usage(66000.0, 0.0)).expect("usage"));
        true
    });
    rt.frame(0.2);
    tap(&mut rt, "composer-chat-chat-1-context");
    assert!(present(&rt, "composer-chat-chat-1-context-card"));
    assert!(!present(&rt, "composer-chat-chat-1-context-cost"), "a zero cost is not shown");
    rt.update_if(|s, _| {
        s.acp_step(serde_json::from_value(usage(70000.0, 0.4215)).expect("usage"));
        true
    });
    rt.frame(0.2);
    assert!(present(&rt, "composer-chat-chat-1-context-cost"), "a reported cost shows under the card");
    let texts: Vec<String> = rt.elements().into_iter().filter(|e| !e.exiting).filter_map(|e| e.text).collect();
    assert!(texts.iter().any(|t| t == "Reported cost"));
    assert!(texts.iter().any(|t| t == "$0.4215"), "formatted as Intl en-US with up to 4 digits: {texts:?}");
    let summary = rt.state.usage_view(&crate::composer::Host::Chat("chat-1".into())).expect("usage").summary();
    assert_eq!(summary.title(), "Context window: 200K tokens. 130K remaining. Reported cost: $0.4215.");
}

#[test]
fn picks_merge_into_the_saved_record_like_the_web_client() {
    let saved = json!({ "modelId": "a", "configValues": { "effort": "low", "speed": "fast" }, "modelValues": { "a": { "effort": "low" }, "b": { "effort": "high" } } });
    let patch = json!({ "modeId": "plan", "modelId": null, "configValues": { "effort": "high" }, "modelValues": { "a": { "verbosity": "terse" } } });
    assert_eq!(
        crate::controls::merge_picks(&saved, &patch),
        json!({ "modeId": "plan", "modelId": "a", "configValues": { "effort": "high", "speed": "fast" }, "modelValues": { "a": { "effort": "low", "verbosity": "terse" }, "b": { "effort": "high" } } })
    );
}

#[test]
fn picks_are_saved_once_the_record_is_read() {
    let mut rt = chat_with_options();
    rt.update_if(|s, _| {
        s.save_picks("cfg-1".into(), json!({ "modeId": "acceptEdits" }));
        s.save_picks("cfg-1".into(), json!({ "modelId": "matrix-fast" }));
        true
    });
    let read = sent(&rt.state, WsRequestType::StoreRead).last().and_then(|r| r["key"].as_str().map(str::to_owned));
    assert!(read.is_some_and(|k| k.ends_with("agents/composer-options/cfg-1")), "the first pick reads the saved record");
    assert!(sent(&rt.state, WsRequestType::StoreWrite).iter().all(|w| !w["key"].as_str().unwrap_or("").contains("composer-options")), "nothing is written before the read");
    reply(&mut rt, json!({ "revision": 3, "value": { "modelId": "matrix-large", "configValues": { "effort": "low" } } }));
    let writes: Vec<Value> = sent(&rt.state, WsRequestType::StoreWrite).into_iter().filter(|w| w["key"].as_str().unwrap_or("").contains("composer-options/cfg-1")).collect();
    assert_eq!(writes.len(), 1, "one write for both picks");
    let value = model::persistence::unwrap_stored(writes[0]["value"].clone());
    assert_eq!(value, json!({ "modelId": "matrix-fast", "modeId": "acceptEdits", "configValues": { "effort": "low" } }));
    rt.update_if(|s, _| {
        s.save_picks("cfg-1".into(), json!({ "modeId": "plan" }));
        true
    });
    let writes = sent(&rt.state, WsRequestType::StoreWrite).into_iter().filter(|w| w["key"].as_str().unwrap_or("").contains("composer-options/cfg-1")).count();
    assert_eq!(writes, 2, "a later pick writes at once");
}

#[test]
fn a_failed_read_writes_nothing_and_the_next_pick_reads_again() {
    let mut rt = chat_with_options();
    let writes = |rt: &Runtime<State>| sent(&rt.state, WsRequestType::StoreWrite).into_iter().filter(|w| w["key"].as_str().unwrap_or("").contains("composer-options/cfg-1")).collect::<Vec<_>>();
    let reads = |rt: &Runtime<State>| sent(&rt.state, WsRequestType::StoreRead).into_iter().filter(|r| r["key"].as_str().unwrap_or("").contains("composer-options/cfg-1")).count();
    rt.update_if(|s, _| {
        s.save_picks("cfg-1".into(), json!({ "modeId": "acceptEdits" }));
        true
    });
    let call = rt.state.session.sync.last_call();
    rt.update_if(|s, _| {
        let error = troupe_protocol::ws::WsError { code: "internal".into(), message: "store down".into(), details: None };
        s.apply(Output::Reply { call, result: Err(error) });
        true
    });
    assert!(writes(&rt).is_empty(), "a failed read never writes over the saved record");
    rt.update_if(|s, _| {
        s.save_picks("cfg-1".into(), json!({ "modelId": "matrix-fast" }));
        true
    });
    assert_eq!(reads(&rt), 2, "the next pick reads again");
    assert!(writes(&rt).is_empty());
    reply(&mut rt, json!({ "revision": 2, "value": { "modelValues": { "matrix-large": { "effort": "high" } } } }));
    let written = writes(&rt);
    assert_eq!(written.len(), 1);
    assert_eq!(
        model::persistence::unwrap_stored(written[0]["value"].clone()),
        json!({ "modelValues": { "matrix-large": { "effort": "high" } }, "modeId": "acceptEdits", "modelId": "matrix-fast" }),
        "both picks merge into the saved record, which keeps its model values"
    );
}

/// `AgentChatPanel`'s `olderReadOnly`: an older chat's composer is off and says why.
#[test]
fn an_older_chats_composer_is_disabled_and_reads_read_only() {
    let mut rt = chat_with_options();
    // Until a host is set every composer is disabled.
    rt.update_if(|s, _| {
        s.session.host = Some(crate::host::Host::quiet());
        true
    });
    rt.frame(0.05);
    let field = "composer-chat-chat-1-field";
    let info = |rt: &Runtime<State>| rt.elements().into_iter().find(|e| e.key.as_deref() == Some(field) && !e.exiting).expect("the composer field");
    assert!(info(&rt).focusable, "a project chat's field takes focus");
    rt.update_if(|s, _| {
        let session = s.session.chat.acp.sessions.get_mut("chat-1").expect("the chat");
        session.rest.insert("projectId".into(), json!("__unassigned__"));
        true
    });
    rt.frame(0.1);
    assert!(!info(&rt).focusable, "an older chat's field is disabled");
    // The placeholder outranks a stopped chat's and the launcher's.
    use ui::composer::view::Place;
    for place in [Place::Chat, Place::Phone] {
        assert_eq!(crate::composer_view::placeholder(true, true, Some(true), place), "This older chat is read-only");
    }
    assert_ne!(crate::composer_view::placeholder(false, false, None, Place::Chat), "This older chat is read-only");
}
