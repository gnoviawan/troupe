//! A chat opens on the agent that the host says has it: a running turn is attached to, and an idle
//! chat is resumed there. Crew asks more of it, which is what most of this is about.
use serde_json::{json, Value};

use super::history::OpenId;
use super::reuse_key::agent_reuse_key;
use super::{step, Effect, Env, Event, OpenHistoryOptions, OpenHistoryRequest, State};
use crate::Ids;

struct Counter;
impl Ids for Counter {
    fn next_id(&mut self) -> String {
        "id-1".into()
    }
}
fn run(state: &mut State, event: Event) -> Vec<Effect> {
    step(
        state,
        event,
        &mut Env {
            now: 1000.0,
            ids: &mut Counter,
            server_history: true,
        },
    )
}
/// A chat of Crew.
fn opening(turn_live: bool) -> (State, OpenId) {
    opening_of(json!({ "crew": true, "turnActive": turn_live }), json!([]))
}
/// The open of a chat with this in its metadata, up to the owner lookup.
fn opening_of(extra: Value, options: Value) -> (State, OpenId) {
    let (state, fx) = open_chat(extra, options);
    let id = lookup(&fx).expect("lookup precedes spawn");
    assert!(!fx
        .iter()
        .any(|e| matches!(e, Effect::SpawnAgent { .. } | Effect::ResumeSession { .. })));
    (state, id)
}
fn lookup(fx: &[Effect]) -> Option<OpenId> {
    fx.iter().find_map(|e| match e {
        Effect::ListHostAgents { open } => Some(*open),
        _ => None,
    })
}
/// The answer to the read of its history.
fn payload(extra: Value, options: Value, messages: Value) -> Value {
    let mut metadata = json!({ "id": "s1", "agentId": "old", "agentConfigId": "config",
        "cwd": "/home/member", "projectId": "home-project" });
    for (key, value) in extra.as_object().unwrap() {
        metadata[key] = value.clone();
    }
    json!({ "metadata": metadata, "messages": messages, "toolCalls": [], "configOptions": options })
}
fn answer_read(state: &mut State, fx: Vec<Effect>, payload: Value) -> Vec<Effect> {
    let read = fx
        .into_iter()
        .find(|e| matches!(e, Effect::ReadSessionPayload { .. }))
        .expect("the history is read");
    run(state, Event::SessionPayloadRead(read, Ok(Some(payload))))
}
/// The open of a chat with this in its metadata, up to the answer with its history.
fn open_chat(extra: Value, options: Value) -> (State, Vec<Effect>) {
    open_chat_how(None, extra, options)
}
fn attach_only() -> Option<OpenHistoryOptions> {
    Some(OpenHistoryOptions { attach_only: true, ..Default::default() })
}
fn open_chat_how(how: Option<OpenHistoryOptions>, extra: Value, options: Value) -> (State, Vec<Effect>) {
    open_chat_in(State::default(), how, extra, options)
}
fn open_chat_in(
    mut state: State,
    how: Option<OpenHistoryOptions>,
    extra: Value,
    options: Value,
) -> (State, Vec<Effect>) {
    state.agent_configs.push(
        serde_json::from_value(json!({
            "id": "config", "name": "Agent", "command": "agent", "args": []
        }))
        .unwrap(),
    );
    let fx = run(
        &mut state,
        Event::OpenHistorySession(OpenHistoryRequest("s1".into(), how, 7)),
    );
    let fx = answer_read(&mut state, fx, payload(extra, options, json!([])));
    (state, fx)
}
fn owners(config: &str) -> Value {
    json!([{ "id": "host", "configId": config, "ownsSession": ["s1"],
        "capabilities": { "loadSession": true, "sessionCapabilities": { "resume": {} } },
        "workingSessions": ["s1"], "backgroundCommands": { "revision": 3, "sessions": { "s1": [] } } }])
}
fn listed(state: &mut State, id: OpenId, owners: Value) -> Vec<Effect> {
    run(
        state,
        Event::AgentCommandDone(Effect::ListHostAgents { open: id }, owners),
    )
}
/// The host has `owners` for an idle chat: it is resumed there, which the host answers itself.
fn resumed(state: &mut State, id: OpenId, owners: Value) -> Vec<Effect> {
    let fx = listed(state, id, owners);
    assert!(!fx.iter().any(|e| matches!(e, Effect::SpawnAgent { .. })), "{fx:?}");
    let resume = fx
        .into_iter()
        .find(|e| matches!(e, Effect::ResumeSession { agent_id, .. } if agent_id == "host"))
        .expect("the chat is resumed on the agent that has it");
    run(state, Event::AgentCommandDone(resume, json!({})))
}
fn assert_attached(state: &State, fx: &[Effect]) {
    assert_eq!(state.sessions["s1"].agent_id, "host");
    assert_eq!(
        state.sessions["s1"].status,
        super::types::SessionStatus::Active
    );
    assert_eq!(state.agent_status["host"], json!("connected"));
    assert!(!fx.iter().any(|e| matches!(
        e,
        Effect::SpawnAgent { .. } | Effect::ResumeSession { .. } | Effect::LoadSession { .. }
    )));
    assert!(fx
        .iter()
        .any(|e| matches!(e, Effect::ActionResolved { request: 7, .. })));
}
#[test]
fn an_idle_chat_goes_on_with_the_agent_that_has_it() {
    let (mut state, id) = opening(false);
    let fx = resumed(&mut state, id, owners("config"));
    assert_attached(&state, &fx);
    assert!(!state.sessions["s1"].active_turn);
    assert_eq!(state.sessions["s1"].agent_working, Some(true));
    assert_eq!(
        state.sessions["s1"].background_commands.as_ref().unwrap()["revision"].as_f64(),
        Some(3.0)
    );
    assert!(state.agents["host"]["capabilities"]["loadSession"] == json!(true));
    assert_eq!(
        state.config_to_live_agent
            [&agent_reuse_key("config", "/home/member", Some("home-project"), None)],
        json!("host")
    );
}
#[test]
fn an_agent_that_cannot_open_a_chat_again_keeps_the_one_of_crew_that_it_has() {
    let (mut state, id) = opening(false);
    let mut owners = owners("config");
    owners[0]["capabilities"] = json!({});
    let fx = listed(&mut state, id, owners);
    assert_attached(&state, &fx);
}
#[test]
fn an_adopted_idle_chat_does_not_take_the_model_picked_in_another_chat() {
    let (mut state, id) = opening(false);
    resumed(&mut state, id, owners("config"));
    let update = json!({ "_onConfigOptionsUpdate": { "agentId": "host", "sessionId": "s1", "configOptions": [{
        "id": "model", "name": "Model", "category": "model", "type": "select", "currentValue": "own",
        "options": [{ "value": "own", "name": "Own" }, { "value": "other", "name": "Other" }]
    }] } });
    let read = run(&mut state, serde_json::from_value(update).unwrap())
        .into_iter()
        .find(|e| matches!(e, Effect::ReadComposerOptions { .. }))
        .expect("the agent's saved picks are read");
    let fx = run(
        &mut state,
        Event::ComposerOptionsRead(read, json!({ "modelId": "other" })),
    );
    assert!(!fx
        .iter()
        .any(|e| matches!(e, Effect::SetConfigOption { .. } | Effect::SetModel { .. })));
}
#[test]
fn a_chat_of_crew_stays_on_the_hosts_model_and_another_goes_back_to_its_own() {
    let model = |current: &str| {
        json!([{ "id": "model", "name": "Model", "category": "model", "type": "select", "currentValue": current,
            "options": [{ "value": "own", "name": "Own" }, { "value": "default", "name": "Default" }] }])
    };
    for crew in [true, false] {
        let (mut state, id) = opening_of(json!({ "crew": crew, "turnActive": false }), model("own"));
        let fx = listed(&mut state, id, owners("config"));
        let resume = fx
            .into_iter()
            .find(|e| matches!(e, Effect::ResumeSession { agent_id, .. } if agent_id == "host"))
            .expect("the chat is resumed on the agent that has it");
        let fx = run(
            &mut state,
            Event::AgentCommandDone(resume, json!({ "configOptions": model("default") })),
        );
        let goes_back = fx.iter().any(|e| {
            matches!(e, Effect::SetConfigOption { config_id, value, .. }
                if config_id == "model" && *value == json!("own"))
        });
        assert_eq!(goes_back, !crew, "{fx:?}");
    }
}
/// The host gives the chats of Crew to other agents by itself, and the old one can still run.
#[test]
fn a_running_turn_of_crew_is_looked_for_also_when_the_agent_of_before_is_connected() {
    for crew in [true, false] {
        let mut state = State::default();
        state.agents.insert("old".into(), json!({ "id": "old" }));
        state.agent_status.insert("old".into(), json!("connected"));
        let extra = json!({ "crew": crew, "turnActive": true });
        let (mut state, fx) = open_chat_in(state, None, extra, json!([]));
        let Some(id) = lookup(&fx) else {
            assert!(!crew);
            assert_eq!(state.sessions["s1"].agent_id, "old");
            continue;
        };
        assert!(crew, "Code opens it as before");
        let fx = listed(&mut state, id, owners("config"));
        assert_attached(&state, &fx);
    }
}
#[test]
fn a_running_turn_outside_crew_attaches_to_its_host_owner() {
    let (mut state, id) = opening_of(json!({ "turnActive": true }), json!([]));
    let fx = listed(&mut state, id, owners("config"));
    assert_attached(&state, &fx);
    assert!(state.sessions["s1"].active_turn);
}
/// An idle chat of Code whose reopen on "fresh" the host refuses: a turn started on "host" since
/// its history was read. Returns what the open does then.
fn refused_reopen() -> (State, Vec<Effect>) {
    let (mut state, id) = opening_of(json!({ "turnActive": false }), json!([]));
    let fx = listed(&mut state, id, json!([]));
    let resume = finish_spawn_and_expect_resume(&mut state, fx);
    let fx = refuse(&mut state, resume);
    assert_eq!(state.sessions["s1"].last_error, Some(None), "it is no failure yet");
    (state, fx)
}
fn refuse(state: &mut State, resume: Effect) -> Vec<Effect> {
    let refusal = "ACP_SESSION_OWNED_BY_OTHER: session s1 is owned by live agent host with a turn in flight";
    run(state, Event::AgentCommandFailed(resume, refusal.into(), None))
}
fn heard_prompt() -> Event {
    Event::UserPrompt(
        super::transcript::UserPromptEvent {
            session_id: "s1".into(),
            turn_id: Some("other".into()),
            content: Some(vec![json!({ "type": "text", "text": "hi" })]),
            knows: None,
            via: None,
        },
        Some(3.0),
    )
}
#[test]
fn a_chat_that_starts_to_run_during_its_open_attaches_to_the_agent_that_runs_it() {
    let (mut state, fx) = refused_reopen();
    let prompt = json!([{ "id": "turn:other", "role": "user", "seq": 3, "timestamp": 1, "streaming": false,
        "blocks": [{ "type": "text", "text": "hi" }] }]);
    let running = payload(json!({ "turnActive": true, "lastSeq": 3 }), json!([]), prompt);
    let fx = answer_read(&mut state, fx, running);
    let id = lookup(&fx).expect("the host is asked who runs it");
    let fx = listed(&mut state, id, owners("config"));
    assert_attached(&state, &fx);
    assert!(state.sessions["s1"].active_turn);
    assert_eq!(state.sessions["s1"].open_turn_id.as_deref(), Some("turn:other"));
}
#[test]
fn a_turn_the_host_still_gets_ready_shows_once_its_prompt_is_in_the_log() {
    let (mut state, fx) = refused_reopen();
    let idle = payload(json!({ "turnActive": false }), json!([]), json!([]));
    let fx = answer_read(&mut state, fx, idle);
    let id = lookup(&fx).expect("the host is asked who runs it");
    let mut owners = owners("config");
    owners[0]["workingSessions"] = json!([]);
    let fx = listed(&mut state, id, owners);
    assert_attached(&state, &fx);
    assert!(!state.sessions["s1"].active_turn, "it may be stopped before the agent has it");
    let end = fx.into_iter().find(|e| matches!(e, Effect::EndReplay { .. })).expect("the open is over");
    run(&mut state, Event::ReplayEnd(end));
    run(&mut state, heard_prompt());
    assert!(state.sessions["s1"].active_turn);
}
#[test]
fn a_turn_that_begins_while_the_host_is_asked_is_the_open_one() {
    let (mut state, fx) = refused_reopen();
    let idle = payload(json!({ "turnActive": false }), json!([]), json!([]));
    let fx = answer_read(&mut state, fx, idle);
    let id = lookup(&fx).expect("the host is asked who runs it");
    run(&mut state, heard_prompt());
    let fx = listed(&mut state, id, owners("config"));
    assert_attached(&state, &fx);
    assert!(state.sessions["s1"].active_turn);
    assert_eq!(state.sessions["s1"].open_turn_id.as_deref(), Some("turn:other"));
}
#[test]
fn an_agent_that_is_not_in_the_list_starts_once_the_list_was_read_again() {
    let read_again = |fx: &[Effect]| fx.iter().find_map(|e| match e {
        Effect::ReadAgentConfigs { open } => Some(*open),
        _ => None,
    });
    let starts = |fx: &[Effect]| fx.iter().any(|e| matches!(e, Effect::SpawnAgent { .. }));
    for is_there in [true, false] {
        let (mut state, id) = opening(false);
        let configs = std::mem::take(&mut state.agent_configs);
        let fx = listed(&mut state, id, json!([]));
        assert_eq!(read_again(&fx), Some(id), "{fx:?}");
        assert!(!starts(&fx));
        if is_there {
            state.agent_configs = configs;
        }
        let fx = run(&mut state, Event::AgentConfigsRead(id));
        assert_eq!((read_again(&fx), lookup(&fx)), (None, None), "once per open");
        assert_eq!(starts(&fx), is_there);
    }
    let (mut state, id) = opening(false);
    state.agent_configs.clear();
    let fx = resumed(&mut state, id, owners("config"));
    assert_attached(&state, &fx);
}
#[test]
fn a_refused_reopen_without_an_owner_is_tried_once_more_on_the_same_agent() {
    let (mut state, fx) = refused_reopen();
    let idle = payload(json!({ "turnActive": false }), json!([]), json!([]));
    let fx = answer_read(&mut state, fx, idle);
    let id = lookup(&fx).expect("the host is asked who runs it");
    let fx = listed(&mut state, id, json!([]));
    assert!(!fx.iter().any(|e| matches!(e, Effect::SpawnAgent { .. })), "{fx:?}");
    let resume = fx
        .into_iter()
        .find(|e| matches!(e, Effect::ResumeSession { agent_id, .. } if agent_id == "fresh"))
        .expect("the turn may be over by now");
    let fx = refuse(&mut state, resume);
    assert!(!fx.iter().any(|e| matches!(e, Effect::ReadSessionPayload { .. })), "no endless loop: {fx:?}");
    assert!(fx.iter().any(|e| matches!(e, Effect::ActionRejected { request: Some(7), .. })));
    assert!(matches!(&state.sessions["s1"].last_error, Some(Some(_))));
}
#[test]
fn an_owner_that_is_being_stopped_is_not_adopted() {
    let (mut state, id) = opening(false);
    run(&mut state, Event::KillAgent("host".into()));
    let fx = listed(&mut state, id, owners("config"));
    finish_spawn_and_expect_resume(&mut state, fx);
}
#[test]
fn live_turn_attaches_to_its_host_owner() {
    let (mut state, id) = opening(true);
    let fx = listed(&mut state, id, owners("config"));
    assert_attached(&state, &fx);
    assert!(state.sessions["s1"].active_turn);
}
fn finish_spawn_and_expect_resume(state: &mut State, fx: Vec<Effect>) -> Effect {
    let spawn = fx
        .into_iter()
        .find(|e| matches!(e, Effect::SpawnAgent { .. }))
        .expect("normal spawn path");
    let fx = run(
        state,
        Event::AgentCommandDone(
            spawn,
            json!({
                "agentId": "fresh", "capabilities": { "sessionCapabilities": { "resume": {} } }
            }),
        ),
    );
    fx.into_iter()
        .find(|e| matches!(e, Effect::ResumeSession { agent_id, .. } if agent_id == "fresh"))
        .expect("the chat is resumed on the new agent")
}
#[test]
fn no_owner_falls_back_to_resume() {
    let (mut state, id) = opening(false);
    let fx = listed(&mut state, id, json!([]));
    finish_spawn_and_expect_resume(&mut state, fx);
}
/// The open of a chat outside Crew that starts no agent, up to the owner lookup.
fn attaching(turn_live: bool) -> (State, OpenId) {
    let (state, fx) = open_chat_how(attach_only(), json!({ "turnActive": turn_live }), json!([]));
    let id = lookup(&fx).expect("the host is asked who has it, also when it is idle");
    (state, id)
}
#[test]
fn an_attach_takes_the_agent_that_has_the_chat() {
    for turn_live in [true, false] {
        let (mut state, id) = attaching(turn_live);
        let answer = if turn_live { listed } else { resumed };
        let fx = answer(&mut state, id, owners("config"));
        assert_attached(&state, &fx);
        assert_eq!(state.sessions["s1"].active_turn, turn_live);
    }
}
#[test]
fn an_attach_without_an_owner_starts_no_agent() {
    for turn_live in [true, false] {
        let (mut state, id) = attaching(turn_live);
        let fx = listed(&mut state, id, json!([]));
        assert!(
            !fx.iter().any(|e| matches!(
                e,
                Effect::SpawnAgent { .. } | Effect::ResumeSession { .. } | Effect::LoadSession { .. }
            )),
            "{fx:?}"
        );
        assert!(fx.iter().any(|e| matches!(e, Effect::ActionResolved { request: 7, .. })));
        assert!(!state.history_opening("s1"));
        let chat = &state.sessions["s1"];
        assert_eq!(chat.status, super::types::SessionStatus::Closed);
        assert_eq!((chat.active_turn, &chat.last_error), (false, &Some(None)), "it is no failure");
    }
}
#[test]
fn a_message_sent_during_an_attach_gets_an_agent() {
    let (mut state, id) = attaching(false);
    run(&mut state, Event::SendPrompt("s1".into(), "hello".into()));
    let fx = listed(&mut state, id, json!([]));
    finish_spawn_and_expect_resume(&mut state, fx);
}
#[test]
fn an_open_to_write_gets_its_agent_whichever_of_the_two_came_first() {
    let (mut state, id) = attaching(false);
    run(&mut state, Event::OpenHistorySession(OpenHistoryRequest("s1".into(), None, 8)));
    let fx = listed(&mut state, id, json!([]));
    finish_spawn_and_expect_resume(&mut state, fx);

    let (mut state, id) = opening(false);
    run(&mut state, Event::OpenHistorySession(OpenHistoryRequest("s1".into(), attach_only(), 8)));
    let fx = listed(&mut state, id, json!([]));
    finish_spawn_and_expect_resume(&mut state, fx);
}
#[test]
fn owner_dies_during_lookup_falls_back_to_resume() {
    let (mut state, id) = opening(true);
    run(
        &mut state,
        Event::AgentDisconnected(super::agents::AgentDisconnectedEvent {
            agent_id: "host".into(),
            reason: "killed".into(),
        }),
    );
    let fx = listed(&mut state, id, owners("config"));
    assert!(!state.agents.contains_key("host"));
    assert!(!state.sessions["s1"].active_turn);
    finish_spawn_and_expect_resume(&mut state, fx);
}
#[test]
fn mismatched_owner_is_adopted_without_poisoning_reuse_key() {
    let (mut state, id) = opening(false);
    let fx = resumed(&mut state, id, owners("other-config"));
    assert_attached(&state, &fx);
    assert!(state.config_to_live_agent.is_empty());
}
#[test]
fn preferred_config_wins_among_owners() {
    let (mut state, id) = opening(false);
    let mut entries = owners("other").as_array().unwrap().clone();
    entries[0]["id"] = json!("other");
    entries.extend(owners("config").as_array().unwrap().clone());
    let fx = resumed(&mut state, id, json!(entries));
    assert_attached(&state, &fx);
}
#[test]
fn own_account_and_other_project_keep_their_reuse_scope() {
    let (mut state, id) = opening(false);
    state.book.own_account_chats.insert("s1".into());
    state.book.projects = vec![json!({"id": "selected-project", "path": "/elsewhere"})];
    let fx = resumed(&mut state, id, owners("config"));
    assert_attached(&state, &fx);
    assert_eq!(
        state.config_to_live_agent
            [&agent_reuse_key("config", "/home/member", Some("home-project"), Some("s1"))],
        json!("host")
    );
}
#[test]
fn stale_reply_does_not_seed_owner_or_reuse_key() {
    let (mut state, id) = opening(false);
    state.invalidate_session_reopen("s1");
    let fx = listed(&mut state, id, owners("config"));
    assert!(!state.agents.contains_key("host"));
    assert!(state.config_to_live_agent.is_empty());
    assert!(!fx.iter().any(|e| matches!(e, Effect::SpawnAgent { .. })));
}
#[test]
fn listing_failure_keeps_normal_resume_path() {
    let (mut state, id) = opening(false);
    let fx = run(
        &mut state,
        Event::AgentCommandFailed(Effect::ListHostAgents { open: id }, "offline".into(), None),
    );
    finish_spawn_and_expect_resume(&mut state, fx);
}
/// The turn would look stopped, and an open to write would start a second agent.
#[test]
fn a_running_turn_stays_on_its_connected_agent_when_the_host_cannot_list() {
    for (mut state, id) in [opening(true), attaching(true)] {
        state.agents.insert("old".into(), json!({ "id": "old" }));
        state.agent_status.insert("old".into(), json!("connected"));
        let fx = run(
            &mut state,
            Event::AgentCommandFailed(Effect::ListHostAgents { open: id }, "offline".into(), None),
        );
        assert!(!fx.iter().any(|e| matches!(e, Effect::SpawnAgent { .. })), "{fx:?}");
        assert!(fx.iter().any(|e| matches!(e, Effect::ActionResolved { request: 7, .. })));
        let chat = &state.sessions["s1"];
        assert_eq!((chat.agent_id.as_str(), chat.status), ("old", super::types::SessionStatus::Active));
        assert!(chat.active_turn);
    }
}

#[test]
fn host_reports_during_listing_win_over_its_snapshot() {
    let (mut state, id) = opening(false);
    run(
        &mut state,
        Event::AgentWorking(super::turn::AgentWorkingEvent {
            agent_id: "host".into(),
            session_id: "s1".into(),
            working: false,
        }),
    );
    run(
        &mut state,
        Event::BackgroundCommands(super::turn::BackgroundCommandsEvent {
            agent_id: "host".into(),
            session_id: "s1".into(),
            revision: 4.0,
            commands: json!([{ "toolCallId": "cmd", "status": "running" }]),
        }),
    );
    let fx = resumed(&mut state, id, owners("config"));
    assert_attached(&state, &fx);
    assert_eq!(state.sessions["s1"].agent_working, Some(false));
    let commands = state.sessions["s1"].background_commands.as_ref().unwrap();
    assert_eq!(commands["revision"].as_f64(), Some(4.0));
    assert_eq!(commands["commands"][0]["toolCallId"], json!("cmd"));
}

#[test]
fn authoritative_empty_listing_does_not_attach_a_connected_non_owner() {
    let (mut state, id) = opening(true);
    state.agents.insert("old".into(), json!({ "id": "old" }));
    state.agent_status.insert("old".into(), json!("connected"));
    let fx = listed(&mut state, id, json!([]));
    assert!(!state.sessions["s1"].active_turn);
    finish_spawn_and_expect_resume(&mut state, fx);
}
