//! Restore paths the recorder cannot time: its clock stands still within a
//! step, so the re-advertise poll and an interleaved read never settle there.

use serde_json::{Value, json};

use super::{Effect, Env, Event, State, step};
use crate::Ids;

struct NoIds;

impl Ids for NoIds {
    fn next_id(&mut self) -> String {
        unreachable!("these steps draw no ids")
    }
}

fn select(id: &str, category: &str, current: &str, values: &[&str]) -> Value {
    json!({
        "id": id,
        "name": id,
        "category": category,
        "type": "select",
        "currentValue": current,
        "options": values.iter().map(|v| json!({ "value": v, "name": v })).collect::<Vec<_>>(),
    })
}

/// A live chat on `m1` whose agent config is `cfg-1`.
fn chat(models: Value, options: Value) -> State {
    let mut value = serde_json::to_value(State::default()).expect("a state");
    value["sessions"] = json!({ "s1": {
        "id": "s1",
        "agentId": "agent-1",
        "status": "active",
        "title": null,
        "activeTurn": false,
        "openTurnId": null,
        "lastError": null,
        "models": models,
        "configOptions": options,
    }});
    value["configToLiveAgent"] = json!({ "cfg-1\u{0}/work\u{0}p1": "agent-1" });
    serde_json::from_value(value).expect("a state")
}

fn native() -> State {
    chat(
        json!({
            "currentModelId": "m1",
            "availableModels": [{ "modelId": "m1", "name": "M1" }, { "modelId": "m2", "name": "M2" }],
        }),
        json!([select("effort", "thought_level", "low", &["low", "high"])]),
    )
}

fn apply(state: &mut State, event: Event) -> Vec<Effect> {
    let mut ids = NoIds;
    let mut env = Env {
        now: 1_000.0,
        ids: &mut ids,
        server_history: true,
    };
    step(state, event, &mut env)
}

fn event(value: Value) -> Event {
    serde_json::from_value(value).expect("an event")
}

fn find(effects: &[Effect], want: fn(&Effect) -> bool) -> Option<Effect> {
    effects.iter().find(|effect| want(effect)).cloned()
}

fn set_option(effect: &Effect) -> bool {
    matches!(effect, Effect::SetConfigOption { .. })
}

/// The value of every `SetConfigOption` in `effects`, as `id=value`.
fn sets(effects: &[Effect]) -> Vec<String> {
    effects
        .iter()
        .filter_map(|effect| match effect {
            Effect::SetConfigOption {
                config_id, value, ..
            } => Some(format!("{config_id}={value}")),
            _ => None,
        })
        .collect()
}

/// Picks `m2` with a high effort on the native route and acknowledges the
/// model, which leaves the pick waiting for the new effort choices.
fn waiting_pick(state: &mut State) -> Vec<Effect> {
    let fx = apply(
        state,
        event(json!({ "pickModel": ["s1", "m2", { "effort": "high" }] })),
    );
    let set = find(&fx, |e| matches!(e, Effect::SetModel { .. })).expect("the model is set");
    apply(state, Event::ControlSet(set, None))
}

#[test]
fn a_native_model_pick_waits_for_the_new_options_before_its_values() {
    let mut state = native();
    let acked = waiting_pick(&mut state);
    assert!(
        find(&acked, |e| matches!(e, Effect::WaitForReadvertisedOptions { delay_ms, .. } if *delay_ms == 1000.0)).is_some(),
        "the pick waits for the options: {acked:?}"
    );
    assert_eq!(sets(&acked), Vec::<String>::new());

    let readvertised = apply(
        &mut state,
        event(json!({ "_onConfigOptionsUpdate": {
            "sessionId": "s1",
            "configOptions": [select("effort", "thought_level", "low", &["low", "high", "max"])],
        }})),
    );
    assert_eq!(sets(&readvertised), vec!["effort=\"high\"".to_owned()]);
}

#[test]
fn a_native_model_pick_applies_its_values_when_the_wait_runs_out() {
    let mut state = native();
    let acked = waiting_pick(&mut state);
    let Some(Effect::WaitForReadvertisedOptions { run, .. }) = find(&acked, |e| {
        matches!(e, Effect::WaitForReadvertisedOptions { .. })
    }) else {
        panic!("the pick waits: {acked:?}");
    };
    let over = apply(&mut state, Event::ReadvertiseWaitOver(run));
    assert_eq!(sets(&over), vec!["effort=\"high\"".to_owned()]);
    assert_eq!(
        sets(&apply(&mut state, Event::ReadvertiseWaitOver(run))),
        Vec::<String>::new(),
        "a second timeout finds no waiting run"
    );
}

#[test]
fn a_newer_model_pick_wins_over_one_still_reading_the_saved_record() {
    let mut state = chat(
        Value::Null,
        json!([
            select("model", "model", "m1", &["m1", "m2", "m3"]),
            select("effort", "thought_level", "low", &["low", "high"]),
        ]),
    );
    let first = apply(&mut state, event(json!({ "pickModel": ["s1", "m2"] })));
    let second = apply(&mut state, event(json!({ "pickModel": ["s1", "m3"] })));
    let read = |fx: &[Effect]| {
        find(fx, |e| matches!(e, Effect::ReadComposerOptions { .. })).expect("a read")
    };
    let saved =
        json!({ "modelValues": { "m2": { "effort": "high" }, "m3": { "effort": "high" } } });
    let stale = apply(
        &mut state,
        Event::ComposerOptionsRead(read(&first), saved.clone()),
    );
    assert_eq!(sets(&stale), Vec::<String>::new(), "the older pick stops");

    let fresh = apply(&mut state, Event::ComposerOptionsRead(read(&second), saved));
    let model = find(&fresh, set_option).expect("the newer pick sets its model");
    assert_eq!(sets(&fresh), vec!["model=\"m3\"".to_owned()]);
    let values = apply(&mut state, Event::ControlSet(model, None));
    assert_eq!(sets(&values), vec!["effort=\"high\"".to_owned()]);
}

#[test]
fn a_value_moved_while_the_heal_reads_the_record_is_kept() {
    let options = json!([
        select("model", "model", "m1", &["m1", "m2"]),
        select("effort", "thought_level", "low", &["low", "high", "max"]),
    ]);
    let mut state = chat(Value::Null, options.clone());
    let started = apply(
        &mut state,
        event(json!({ "_onConfigOptionsUpdate": { "sessionId": "s1", "configOptions": options } })),
    );
    let read = find(&started, |e| {
        matches!(e, Effect::ReadComposerOptions { .. })
    })
    .expect("the heal reads the record");

    let user = apply(
        &mut state,
        event(json!({ "setConfigOption": ["s1", "effort", "high"] })),
    );
    let set = find(&user, set_option).expect("the user's set");
    apply(&mut state, Event::ControlSet(set, None));

    let healed = apply(
        &mut state,
        Event::ComposerOptionsRead(
            read,
            json!({ "modelId": "m1", "configValues": { "effort": "max" } }),
        ),
    );
    assert_eq!(
        sets(&healed),
        Vec::<String>::new(),
        "the user's change wins"
    );
}

/// A model picked in a chat stays, also when the chat started on another one or when another chat
/// of the agent saved another one since (#3629). An effort the agent changed is put back.
#[test]
fn a_chat_is_put_back_to_what_was_picked_in_it() {
    let options = |model: &str, effort: &str| {
        json!([select("model", "model", model, &["m1", "m2"]), select("effort", "thought_level", effort, &["low", "high"])])
    };
    let update = |model: &str, effort: &str| {
        event(json!({ "_onConfigOptionsUpdate": { "sessionId": "s1", "configOptions": options(model, effort) } }))
    };
    let set = |e: &Effect| matches!(e, Effect::SetModel { .. } | Effect::SetConfigOption { .. });
    for pick in [json!({ "setModel": ["s1", "m2"] }), json!({ "setConfigOption": ["s1", "model", "m2"] })] {
        let mut state = chat(Value::Null, options("m1", "low"));
        let started = apply(&mut state, update("m1", "low"));
        let read = find(&started, |e| matches!(e, Effect::ReadComposerOptions { .. })).expect("the agent's record is read");
        apply(&mut state, Event::ComposerOptionsRead(read, json!({ "modelId": "m1" })));
        for pick in [pick, json!({ "setConfigOption": ["s1", "effort", "high"] })] {
            let picked = find(&apply(&mut state, event(pick)), set).expect("the pick is sent");
            let after = apply(&mut state, Event::ControlSet(picked, None));
            assert_eq!(find(&after, set), None, "nothing moves it");
        }
        let healed = apply(&mut state, update("m2", "low"));
        assert!(find(&healed, |e| matches!(e, Effect::ReadComposerOptions { .. })).is_none(), "the chat knows its own: {healed:?}");
        assert_eq!(sets(&healed), ["effort=\"high\""]);
    }
}

/// The agent's record can't be read at first: the chat doesn't take that for "nothing saved".
#[test]
fn a_record_that_could_not_be_read_is_read_again() {
    let options = json!([select("effort", "thought_level", "low", &["low", "high"])]);
    let update = || event(json!({ "_onConfigOptionsUpdate": { "sessionId": "s1", "configOptions": options } }));
    let read = |fx: &[Effect]| find(fx, |e| matches!(e, Effect::ReadComposerOptions { .. })).expect("the record is read");
    let mut state = chat(Value::Null, options.clone());
    let first = read(&apply(&mut state, update()));
    assert_eq!(sets(&apply(&mut state, Event::ComposerOptionsUnread(first))), Vec::<String>::new());
    let second = read(&apply(&mut state, update()));
    let healed = apply(&mut state, Event::ComposerOptionsRead(second, json!({ "configValues": { "effort": "high" } })));
    assert_eq!(sets(&healed), ["effort=\"high\""]);
}

/// The launch's effort is the one the chat has already, so nothing is set. An older one saved for
/// the same model doesn't replace it.
#[test]
fn a_launchs_effort_stands_over_an_older_one_saved_for_its_model() {
    let options = json!([select("model", "model", "m1", &["m1", "m2"]), select("effort", "thought_level", "high", &["low", "high"])]);
    let mut state = chat(Value::Null, options.clone());
    let picks = serde_json::from_value(json!({ "modelId": "m1", "configValues": { "effort": "high" } })).expect("picks");
    apply(&mut state, Event::ApplyPendingLauncherOptions("s1".into(), Some(picks), 7));
    let fx = apply(&mut state, event(json!({ "_onConfigOptionsUpdate": { "sessionId": "s1", "configOptions": options } })));
    let read = find(&fx, |e| matches!(e, Effect::ReadComposerOptions { .. })).expect("the record is read");
    let saved = json!({ "modelId": "m1", "modelValues": { "m1": { "effort": "low" } } });
    assert_eq!(sets(&apply(&mut state, Event::ComposerOptionsRead(read, saved))), Vec::<String>::new());
}

/// A launch gave up waiting for a heal that has set one of two values: the message is out, and the
/// second value doesn't follow it. A pick made in the chat after that is kept as always.
#[test]
fn a_heal_stops_when_the_launch_behind_it_gives_up() {
    let options = |effort: &str, tone: &str| {
        json!([select("effort", "thought_level", effort, &["low", "high"]), select("tone", "other", tone, &["dry", "warm"])])
    };
    let update = |effort: &str, tone: &str| {
        event(json!({ "_onConfigOptionsUpdate": { "sessionId": "s1", "configOptions": options(effort, tone) } }))
    };
    let mut state = chat(Value::Null, options("low", "dry"));
    let read = find(&apply(&mut state, update("low", "dry")), |e| matches!(e, Effect::ReadComposerOptions { .. })).expect("a read");
    let saved = json!({ "configValues": { "effort": "high", "tone": "warm" } });
    let healing = apply(&mut state, Event::ComposerOptionsRead(read, saved));
    assert_eq!(sets(&healing), ["effort=\"high\""]);
    let picks = serde_json::from_value(json!({ "configValues": { "tone": "warm" } })).expect("picks");
    apply(&mut state, Event::ApplyPendingLauncherOptions("s1".into(), Some(picks), 7));
    apply(&mut state, Event::AbandonLauncherPicks(7));

    let set = find(&healing, set_option).expect("the heal's set");
    assert_eq!(sets(&apply(&mut state, Event::ControlSet(set, None))), Vec::<String>::new(), "nothing follows");
    assert_eq!(sets(&apply(&mut state, update("low", "dry"))), Vec::<String>::new(), "nothing is put back");

    let picked = find(&apply(&mut state, event(json!({ "setConfigOption": ["s1", "tone", "warm"] }))), set_option).expect("the pick");
    apply(&mut state, Event::ControlSet(picked, None));
    assert_eq!(sets(&apply(&mut state, update("low", "dry"))), ["tone=\"warm\""]);
}

fn effort_and_tone(effort: &str, tone: &str) -> Value {
    json!([select("effort", "thought_level", effort, &["low", "high"]), select("tone", "other", tone, &["dry", "warm"])])
}

/// The user picks a tone while a heal has set the effort and is about to set the tone (#3637): the
/// heal ends there, and the one that runs after the answer starts from the pick.
#[test]
fn a_heal_under_way_gives_way_to_a_pick() {
    let update = |effort: &str, tone: &str| {
        event(json!({ "_onConfigOptionsUpdate": { "sessionId": "s1", "configOptions": effort_and_tone(effort, tone) } }))
    };
    let mut state = chat(Value::Null, effort_and_tone("low", "dry"));
    let read = find(&apply(&mut state, update("low", "dry")), |e| matches!(e, Effect::ReadComposerOptions { .. })).expect("a read");
    let healing = apply(&mut state, Event::ComposerOptionsRead(read, json!({ "configValues": { "effort": "high", "tone": "warm" } })));
    assert_eq!(sets(&healing), ["effort=\"high\""]);
    let picked = find(&apply(&mut state, event(json!({ "setConfigOption": ["s1", "tone", "dry"] }))), set_option).expect("the pick");
    let set = find(&healing, set_option).expect("the heal's set");
    assert_eq!(sets(&apply(&mut state, Event::ControlSet(set, None))), Vec::<String>::new(), "the pick is on its way");
    assert_eq!(sets(&apply(&mut state, update("low", "dry"))), Vec::<String>::new(), "still");
    assert_eq!(sets(&apply(&mut state, Event::ControlSet(picked, None))), ["effort=\"high\""], "the tone stays");
}

/// A favorite sets its model's effort and tone, and the user picks another tone in between.
#[test]
fn a_model_pick_leaves_an_option_set_meanwhile() {
    let models = json!({ "currentModelId": "m1", "availableModels": [{ "modelId": "m1", "name": "M1" }] });
    let mut state = chat(models, effort_and_tone("low", "dry"));
    let picking = apply(&mut state, event(json!({ "pickModel": ["s1", "m1", { "effort": "high", "tone": "warm" }] })));
    let set = find(&picking, set_option).expect("the effort");
    apply(&mut state, event(json!({ "setConfigOption": ["s1", "tone", "dry"] })));
    assert_eq!(sets(&apply(&mut state, Event::ControlSet(set, None))), Vec::<String>::new());
}

/// Two models are picked one after the other. The first one's values stop there, and don't count
/// as set by hand for the second. The heal asked for meanwhile runs once the second is through.
#[test]
fn a_newer_model_pick_ends_the_older_ones_values_and_holds_the_heal() {
    let models = |current: &str| json!({ "currentModelId": current, "availableModels": [{ "modelId": "m1", "name": "M1" }, { "modelId": "m2", "name": "M2" }] });
    let mut state = chat(models("m1"), effort_and_tone("low", "dry"));
    let first = apply(&mut state, event(json!({ "pickModel": ["s1", "m1", { "effort": "high", "tone": "warm" }] })));
    let second = apply(&mut state, event(json!({ "pickModel": ["s1", "m2"] })));
    let read = find(&second, |e| matches!(e, Effect::ReadComposerOptions { .. })).expect("its values are read");
    let update = event(json!({ "_onConfigOptionsUpdate": { "sessionId": "s1", "configOptions": effort_and_tone("high", "dry") } }));
    apply(&mut state, update);
    // As an options update leaves it that came while a heal ran.
    state.book.heal_rerun.insert("s1".into());
    let asked = apply(&mut state, Event::ControlSet(find(&first, set_option).expect("the effort"), None));
    assert_eq!(sets(&asked), Vec::<String>::new(), "the first pick is over");
    assert!(state.book.heal_rerun.contains("s1"), "the heal still waits");

    let saved = json!({ "modelValues": { "m2": { "tone": "warm" } } });
    let setting = apply(&mut state, Event::ComposerOptionsRead(read, saved));
    let model = find(&setting, |e| matches!(e, Effect::SetModel { .. })).expect("the second model");
    apply(&mut state, Event::ControlSet(model, None));
    let run = *state.book.latest_model_pick.get("s1").expect("the second pick runs");
    let tone = apply(&mut state, Event::ReadvertiseWaitOver(run));
    assert_eq!(sets(&tone), ["tone=\"warm\""]);
    let over = apply(&mut state, Event::ControlSet(find(&tone, set_option).expect("the tone"), None));
    assert!(find(&over, |e| matches!(e, Effect::ReadComposerOptions { .. })).is_some(), "the heal runs: {over:?}");
}

#[test]
fn a_legacy_model_switch_from_the_host_is_not_healed_back() {
    let mut state = native();
    let fx = apply(
        &mut state,
        event(json!({ "_onModelsUpdate": {
            "sessionId": "s1",
            "models": {
                "currentModelId": "m2",
                "availableModels": [{ "modelId": "m1", "name": "M1" }, { "modelId": "m2", "name": "M2" }],
            },
        }})),
    );
    assert!(
        find(&fx, |e| matches!(e, Effect::ReadComposerOptions { .. })).is_none(),
        "no heal reads the saved record: {fx:?}"
    );
    let value = serde_json::to_value(&state).expect("a state");
    assert_eq!(value["sessions"]["s1"]["models"]["currentModelId"], "m2");
    // The accepted model is saved, so a later heal reads it.
    assert!(
        fx.iter().any(|e| matches!(
            e,
            Effect::PersistComposerOptions { config_id, patch }
                if config_id == "cfg-1" && patch["modelId"] == "m2"
        )),
        "the switch is saved: {fx:?}"
    );
}

/// #3503: the creation default is an echo from the agent that created the chat,
/// and the truth from one the chat reopened on.
#[test]
fn only_the_agent_that_created_a_chat_can_echo_its_defaults() {
    let effort = |value: &str| select("effort", "thought_level", value, &["low", "high"]);
    for (creator, shown) in [("agent-1", "high"), ("agent-0", "low")] {
        let mut state = chat(Value::Null, json!([effort("high")]));
        let session = state.sessions.get_mut("s1").unwrap();
        session.rest.insert(
            "creationOptionDefaults".into(),
            json!({ "configValues": { "effort": "low" }, "agentId": creator }),
        );
        apply(
            &mut state,
            event(json!({ "_onConfigOptionsUpdate": {
                "agentId": "agent-1",
                "sessionId": "s1",
                "configOptions": [effort("low")],
            }})),
        );
        let options = &state.sessions["s1"].rest["configOptions"];
        assert_eq!(options[0]["currentValue"], shown, "created by {creator}");
    }
}
