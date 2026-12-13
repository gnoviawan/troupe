//! Option values an agent refused: hidden for that agent, saved over its stored record, read
//! again when the panel opens or its agent changes, and never overwritten after a failed read.

use client::ws::Output;
use model::acp::Event;
use serde_json::{Value, json};
use troupe_protocol::ws::{WsError, WsRequestType};
use ui::composer::selector::SelectorAct;

use crate::composer::Host;
use crate::composer_selector_tests::{live_chat_panel_with, store_calls};

/// A footer option the agent may refuse: Style, Terse (current) or Chatty.
fn style() -> Value {
    json!({ "id": "style", "name": "Style", "type": "select", "currentValue": "terse",
            "options": [{ "value": "terse", "name": "Terse" }, { "value": "chatty", "name": "Chatty" }] })
}

/// The footer's Style choices as (value, unavailable).
fn style_choices(s: &crate::State, host: &Host) -> Vec<(String, bool)> {
    let (_, rest) = crate::composer_selector_view::option_sections(&s.selector_ctx(host));
    rest.iter()
        .find_map(|section| match section {
            model::selector::ChoiceSection::Radio { id, choices, .. } if id == "style" => {
                Some(choices.iter().map(|c| (c.value.clone(), c.unavailable)).collect())
            }
            _ => None,
        })
        .unwrap_or_default()
}

fn set_option(rt: &mut rune::Runtime<crate::State>, host: &Host, option_id: &str, value: &str) -> u64 {
    let act = SelectorAct::SetOption { option_id: option_id.into(), value: value.into() };
    rt.update(|s, tx| s.selector_act(host, act.clone(), tx));
    rt.state.session.sync.last_call()
}

fn fail(rt: &mut rune::Runtime<crate::State>, call: u64, code: &str) {
    let error = WsError { code: code.into(), message: "no".into(), details: None };
    rt.update_if(|s, _| {
        s.apply(Output::Reply { call, result: Err(error.clone()) });
        true
    });
}

#[test]
fn a_value_the_agent_refuses_is_hidden_and_saved_for_its_agent_but_a_lost_set_is_not() {
    let (mut rt, host) = live_chat_panel_with(&[style()]);
    rt.state.session.composer.namespaces.insert("chat-1".into(), "config:agent-1".into());
    let config = rt.state.chat_config_id("chat-1").expect("the chat's agent");
    let key = rt.state.device_key(&format!("agents/rejected-option-values/{config}"));
    let reads_of = |s: &crate::State| store_calls(s, WsRequestType::StoreRead, 0).into_iter().filter(|(_, k, _)| *k == key).count();
    let reads = reads_of(&rt.state);
    assert_eq!(style_choices(&rt.state, &host), [("terse".to_owned(), false), ("chatty".to_owned(), false)]);

    // A dropped socket says nothing about the value: it stays, and nothing is saved.
    let call = set_option(&mut rt, &host, "style", "chatty");
    fail(&mut rt, call, "closed");
    assert_eq!(style_choices(&rt.state, &host), [("terse".to_owned(), false), ("chatty".to_owned(), false)]);
    // Nor is a Thinking refusal recorded (`onEffort` is not `trySet`).
    let call = set_option(&mut rt, &host, "effort", "low");
    fail(&mut rt, call, "INVALID_PARAMS");
    assert_eq!(reads_of(&rt.state), reads, "neither is saved");

    // The agent refuses it: hidden at once, then saved over the stored record.
    let call = set_option(&mut rt, &host, "style", "chatty");
    fail(&mut rt, call, "INVALID_PARAMS");
    assert_eq!(style_choices(&rt.state, &host), [("terse".to_owned(), false)], "the refused value is hidden");
    let (read, _, _) = store_calls(&rt.state, WsRequestType::StoreRead, 0).into_iter().rev().find(|(_, k, _)| *k == key).expect("the record is read first");
    let from = rt.state.session.sync.sent.len();
    rt.state.apply(Output::Reply { call: read, result: Ok(Some(json!({ "revision": 2, "value": { "_version": 1, "data": { "mode": ["x"] } } }))) });
    let writes: Vec<_> = store_calls(&rt.state, WsRequestType::StoreWrite, from).into_iter().filter(|(_, k, _)| *k == key).collect();
    assert_eq!(writes.len(), 1);
    assert_eq!(writes[0].2, json!({ "mode": ["x"], "style": ["chatty"] }), "merged into what is stored");
}

#[test]
fn the_panel_opens_with_the_agents_saved_refusals_and_a_refused_current_value_disabled() {
    let (mut rt, host) = live_chat_panel_with(&[style()]);
    rt.state.session.composer.namespaces.insert("chat-1".into(), "config:agent-1".into());
    let config = rt.state.chat_config_id("chat-1").expect("the chat's agent");
    let key = rt.state.device_key(&format!("agents/rejected-option-values/{config}"));
    rt.update(|s, tx| s.selector_act(&host, SelectorAct::Open(false), tx));
    let from = rt.state.session.sync.sent.len();
    rt.update(|s, tx| s.selector_act(&host, SelectorAct::Open(true), tx));
    let (read, _, _) = store_calls(&rt.state, WsRequestType::StoreRead, from)
        .into_iter()
        .find(|(_, k, _)| *k == key)
        .expect("opening the panel reads the agent's refusals");
    let stored = json!({ "revision": 2, "value": { "_version": 1, "data": { "style": ["terse", "chatty"] } } });
    rt.state.apply(Output::Reply { call: read, result: Ok(Some(stored)) });
    assert_eq!(style_choices(&rt.state, &host), [("terse".to_owned(), true)], "the current one stays, disabled");
}

/// A second footer option the agent may refuse: Tone, Dry (current) or Warm.
fn tone() -> Value {
    json!({ "id": "tone", "name": "Tone", "type": "select", "currentValue": "dry",
            "options": [{ "value": "dry", "name": "Dry" }, { "value": "warm", "name": "Warm" }] })
}

/// The chat's agent config and the store key of its saved refusals.
fn refusals_key(rt: &mut rune::Runtime<crate::State>) -> String {
    rt.state.session.composer.namespaces.insert("chat-1".into(), "config:agent-1".into());
    let config = rt.state.chat_config_id("chat-1").expect("the chat's agent");
    rt.state.device_key(&format!("agents/rejected-option-values/{config}"))
}

fn reads_since(s: &crate::State, key: &str, from: usize) -> Vec<u64> {
    store_calls(s, WsRequestType::StoreRead, from).into_iter().filter(|(_, k, _)| k == key).map(|(c, _, _)| c).collect()
}

fn writes_since(s: &crate::State, key: &str, from: usize) -> Vec<Value> {
    store_calls(s, WsRequestType::StoreWrite, from).into_iter().filter(|(_, k, _)| k == key).map(|(_, _, v)| v).collect()
}

fn stored(data: Value) -> Result<Option<Value>, WsError> {
    Ok(Some(json!({ "revision": 2, "value": { "_version": 1, "data": data } })))
}

fn poll(rt: &mut rune::Runtime<crate::State>) {
    rt.update_if(|s, tx| crate::poll(s, 1.0, tx));
}

#[test]
fn a_failed_read_before_a_save_writes_nothing_and_the_next_save_keeps_the_stored_record() {
    let (mut rt, host) = live_chat_panel_with(&[style(), tone()]);
    let key = refusals_key(&mut rt);

    let from = rt.state.session.sync.sent.len();
    let call = set_option(&mut rt, &host, "style", "chatty");
    fail(&mut rt, call, "INVALID_PARAMS");
    let read = *reads_since(&rt.state, &key, from).last().expect("the record is read before the save");
    fail(&mut rt, read, "closed");
    assert_eq!(writes_since(&rt.state, &key, from), Vec::<Value>::new(), "a failed read is never written over the stored record");
    assert_eq!(style_choices(&rt.state, &host), [("terse".to_owned(), false)], "the refused value stays hidden");

    // The next refusal saves both waiting values, merged into what is stored.
    let call = set_option(&mut rt, &host, "tone", "warm");
    fail(&mut rt, call, "INVALID_PARAMS");
    let read = *reads_since(&rt.state, &key, from).last().expect("the record is read again");
    rt.state.apply(Output::Reply { call: read, result: stored(json!({ "mode": ["x"] })) });
    assert_eq!(
        writes_since(&rt.state, &key, from),
        [json!({ "mode": ["x"], "style": ["chatty"], "tone": ["warm"] })],
        "one write keeps the stored record and both refusals"
    );
}

#[test]
fn a_save_whose_read_failed_is_tried_again_when_the_panel_opens() {
    let (mut rt, host) = live_chat_panel_with(&[style()]);
    let key = refusals_key(&mut rt);
    let from = rt.state.session.sync.sent.len();
    let call = set_option(&mut rt, &host, "style", "chatty");
    fail(&mut rt, call, "INVALID_PARAMS");
    let read = *reads_since(&rt.state, &key, from).last().expect("the record is read before the save");
    fail(&mut rt, read, "timeout");

    rt.update(|s, tx| s.selector_act(&host, SelectorAct::Open(false), tx));
    let reopened = rt.state.session.sync.sent.len();
    rt.update(|s, tx| s.selector_act(&host, SelectorAct::Open(true), tx));
    let reads = reads_since(&rt.state, &key, reopened);
    assert_eq!(reads.len(), 2, "the panel's own read and the save's read");
    for read in reads {
        rt.state.apply(Output::Reply { call: read, result: stored(json!({ "style": ["loud"] })) });
    }
    assert_eq!(writes_since(&rt.state, &key, from), [json!({ "style": ["loud", "chatty"] })]);
}

#[test]
fn arming_a_switch_with_the_panel_open_reads_the_new_agents_refusals() {
    let (mut rt, host) = live_chat_panel_with(&[style()]);
    refusals_key(&mut rt);
    rt.state.agents_loaded(Some(json!([
        { "id": "agent-1", "name": "Agent", "command": "agent", "args": [], "env": {} },
        { "id": "agent-2", "name": "Other", "command": "other", "args": [], "env": {} }
    ])));
    rt.state.session.chat.acp.agent_options_cache.insert("agent-2".into(), json!({ "configOptions": [style()] }));
    let key = rt.state.device_key("agents/rejected-option-values/agent-2");
    let from = rt.state.session.sync.sent.len();
    rt.state.acp_step(Event::ArmAgentSwitch("chat-1".into(), "agent-2".into(), 0));
    assert_eq!(rt.state.selector_ctx(&host).effective(), Some("agent-2"), "the switch is armed");
    assert_eq!(style_choices(&rt.state, &host), [("terse".to_owned(), false), ("chatty".to_owned(), false)]);

    poll(&mut rt);
    let reads = reads_since(&rt.state, &key, from);
    assert_eq!(reads.len(), 1, "the new agent's refusals are read with the panel open");
    rt.state.apply(Output::Reply { call: reads[0], result: stored(json!({ "style": ["chatty"] })) });
    assert_eq!(style_choices(&rt.state, &host), [("terse".to_owned(), false)], "its refused value is hidden");

    poll(&mut rt);
    assert_eq!(reads_since(&rt.state, &key, from).len(), 1, "read once per agent change");
}

/// #2765: React's effect depends on the advertised option list too, so a list the agent newly
/// advertises reads the saved refusals again while the panel stays open.
#[test]
fn a_new_advertised_option_list_reads_the_agents_refusals_again() {
    let (mut rt, _host) = live_chat_panel_with(&[style()]);
    let key = refusals_key(&mut rt);
    let from = rt.state.session.sync.sent.len();

    let options = rt.state.session.chat.acp.sessions.get_mut("chat-1").expect("the chat").rest.get_mut("configOptions").and_then(Value::as_array_mut).expect("its options");
    options.push(tone());

    poll(&mut rt);
    assert_eq!(reads_since(&rt.state, &key, from).len(), 1, "a changed option list reads the refusals again");
}

/// #2765: a failed write must not drop the refusals it carried (`saveQueuedRejections`'
/// requeue). The next save keeps them.
#[test]
fn a_save_whose_write_fails_keeps_its_refusals_for_the_next_save() {
    let (mut rt, host) = live_chat_panel_with(&[style(), tone()]);
    let key = refusals_key(&mut rt);
    let call = set_option(&mut rt, &host, "style", "chatty");
    fail(&mut rt, call, "INVALID_PARAMS");
    let read = reads_since(&rt.state, &key, 0).last().copied().expect("the record is read before the save");
    rt.state.apply(Output::Reply { call: read, result: stored(json!({})) });
    let write = store_calls(&rt.state, WsRequestType::StoreWrite, 0)
        .into_iter()
        .rev()
        .find(|(_, k, _)| k == &key)
        .map(|(call, _, _)| call)
        .expect("the save writes");
    fail(&mut rt, write, "closed");

    // The next refusal reads again and keeps the value the failed write carried.
    let from = rt.state.session.sync.sent.len();
    let call = set_option(&mut rt, &host, "tone", "warm");
    fail(&mut rt, call, "INVALID_PARAMS");
    let read = *reads_since(&rt.state, &key, from).last().expect("the record is read again");
    rt.state.apply(Output::Reply { call: read, result: stored(json!({})) });
    assert_eq!(writes_since(&rt.state, &key, from), [json!({ "style": ["chatty"], "tone": ["warm"] })], "the failed write's value is kept");
}

/// #2765: a refusal queued after a failed write is tried again when the link reconnects.
#[test]
fn a_save_whose_write_failed_is_tried_again_when_the_link_reconnects() {
    let (mut rt, host) = live_chat_panel_with(&[style()]);
    let key = refusals_key(&mut rt);
    let call = set_option(&mut rt, &host, "style", "chatty");
    fail(&mut rt, call, "INVALID_PARAMS");
    let read = reads_since(&rt.state, &key, 0).last().copied().expect("the record is read before the save");
    rt.state.apply(Output::Reply { call: read, result: stored(json!({})) });
    let write = store_calls(&rt.state, WsRequestType::StoreWrite, 0)
        .into_iter()
        .rev()
        .find(|(_, k, _)| k == &key)
        .map(|(call, _, _)| call)
        .expect("the save writes");
    fail(&mut rt, write, "closed");

    let from = rt.state.session.sync.sent.len();
    rt.update_if(|s, _| {
        s.selector_reconnected();
        true
    });
    let reads = reads_since(&rt.state, &key, from);
    assert_eq!(reads.len(), 1, "the new link reads the record again");
    rt.state.apply(Output::Reply { call: reads[0], result: stored(json!({})) });
    assert_eq!(writes_since(&rt.state, &key, from), [json!({ "style": ["chatty"] })], "the queued refusal is written");
}
