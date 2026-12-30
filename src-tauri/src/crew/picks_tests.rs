#![allow(clippy::unwrap_used, clippy::expect_used)]
//! What is changed for a member reaches its open chats at their next turn. A
//! scripted agent writes down the requests it gets. A turn starts in a task of
//! its own, so a test where it matters what the groups say of the turn runs on
//! one thread, where they are installed.

use std::sync::Arc;
use std::time::Duration;

use serde_json::{json, Value};
use tokio_util::sync::CancellationToken;

use super::super::ask_rules_tests::{just_does_it, request, soon, Crew, MODES};
use super::super::chat::{open_member_chat, open_place_chat};
use super::super::model::MemberId;
use super::super::{installed_for_test, post, CrewGroup};
use super::*;
use crate::acp::chat_turn::{live_owner, owner_for_send, start_text_turn};
use crate::acp::claude_limit::real_loop_tests::{actions, now_secs, Host};
use crate::acp::config::AgentConfig;
use crate::acp::manager::real_loop_tests::{find_python, MOCK_AGENT};
use crate::acp::orchestrator::SubagentApprovals::Ask;
use crate::acp::SignInCheck;
use crate::automation::agents::{AgentRegistry, FILE_NAME};

const MODEL: (&str, &str) = ("MOCK_MODEL", "small;small,big");
const EFFORT: (&str, &str) = ("MOCK_EFFORT", "medium;low,medium,high");

fn set_option(member: &mut CrewMember, id: &str, value: &str) {
    let options = &mut member.brain.config_options;
    options.insert(id.to_string(), value.to_string());
}

/// A group with `member` in it, which has nobody ask.
fn group_of(member: &str) -> Place {
    let id = format!("{member}-group");
    let group: CrewGroup = serde_json::from_value(json!({
        "id": id, "name": "Shop team", "members": [member], "approvals": "allowAll"
    }))
    .unwrap();
    installed_for_test().upsert_group(group).unwrap();
    Place::Group { id }
}

/// The launch config of the agent that has `chat`.
fn config_of(crew: &Crew, chat: &SessionId) -> AgentConfig {
    crew.host.acp.launch_recipe(chat).unwrap().launch.config
}

async fn open_in(crew: &Crew, member: &str, place: &Place, config: &AgentConfig) -> SessionId {
    let config = config.clone();
    let resolve = move |_: &str| Some(config.clone());
    let store = installed_for_test();
    let chat = open_place_chat(&crew.host.acp, &store, member, place, &resolve).await;
    SessionId(chat.unwrap())
}

/// What the agent of `chat` says its option `id` is.
async fn now(crew: &Crew, chat: &SessionId, id: &str) -> String {
    let agent = crew.agent(chat).await;
    let controls = crew.host.acp.reported_controls(&agent, chat.clone()).await;
    let options = controls.unwrap().unwrap().options.unwrap();
    let mut options = options.as_array().unwrap().iter();
    let option = options.find(|option| option["id"] == id).unwrap();
    value_text(&option["currentValue"]).to_string()
}

/// Every option that was set so far. The modes are not this file's concern.
fn options_set(crew: &Crew) -> Vec<String> {
    let sets = crew.sets().into_iter();
    sets.filter(|set| set.contains('=')).collect()
}

/// Someone picks `value` in the chat, the way a client does.
async fn pick(crew: &Crew, chat: &SessionId, id: &str, value: &str) {
    let text = ConfigOptionValue::Text(value.to_string());
    let picked = PickedInChat::of(&crew.host.acp, chat, Pick::Option(id, &text)).await;
    crew.pick_option(chat, id, value).await;
    crew.host.persistence.flush_session(&chat.0).await.unwrap();
    if let Some(picked) = picked {
        picked.note();
    }
}

fn install_apps(crew: &Crew) {
    let registry = json!({ "_version": 1, "data": [
        { "id": "notes-id", "name": "notes", "command": "/opt/notes" },
        { "id": "tasks-id", "name": "tasks", "command": "/opt/tasks" },
    ]});
    let list = move |_: &str| crate::automation::mcp::parse_registry(&registry);
    crew.host.acp.set_mcp_registry(Arc::new(list));
}

fn apps(member: &mut CrewMember, ids: &[&str]) {
    member.mcp_servers = ids.iter().map(|id| (*id).to_string()).collect();
}

/// The apps of each opening of `chat` after its first one, in order.
fn reopened_with(crew: &Crew, chat: &SessionId) -> Vec<Vec<String>> {
    let requests = crew.requests().into_iter();
    let of_chat = requests.filter(|(method, params)| {
        matches!(method.as_str(), "session/resume" | "session/load")
            && params["sessionId"] == chat.0.as_str()
    });
    let names = |params: Value| {
        let servers = params["mcpServers"].as_array().cloned().unwrap_or_default();
        let names = servers
            .iter()
            .map(|s| s["name"].as_str().unwrap().to_string());
        names
            .filter(|name| ["notes", "tasks"].contains(&name.as_str()))
            .collect()
    };
    of_chat.map(|(_, params)| names(params)).collect()
}

/// The page of the member saved `edit`.
async fn save(crew: &Crew, member: &str, edit: impl FnOnce(&mut CrewMember)) {
    crew.set(member, edit);
    let store = installed_for_test();
    let member = store.state().member(member).cloned().unwrap();
    member_changed(&crew.host.acp, &store, &member).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_new_model_reaches_every_open_chat_once_at_its_next_turn() {
    let Some(crew) = Crew::start().await else {
        return;
    };
    let _rooms = crew.install_rooms();
    let id = "picks-model";
    let own = crew.hire(id, &[MODEL, EFFORT], just_does_it).await;
    let place = group_of(id);
    let group = open_in(&crew, id, &place, &config_of(&crew, &own)).await;
    for chat in [&own, &group] {
        crew.turn(chat, "mode").await.unwrap();
    }
    save(&crew, id, |member| {
        member.brain.model = Some("big".into());
        set_option(member, "effort", "high");
    })
    .await;
    assert_eq!(options_set(&crew), [""; 0]);

    let both = ["model=big", "effort=high"];
    for _ in 0..2 {
        crew.turn(&group, "mode").await.unwrap();
        assert_eq!(options_set(&crew), both);
    }
    assert_eq!(now(&crew, &own, "model").await, "small");
    for (chat, model) in [(&group, "big"), (&own, "small")] {
        let agent = crew.agent(chat).await;
        let on = runs_on(&crew.host.acp, &agent, chat).await.unwrap();
        assert_eq!(on.model.as_deref(), Some(model), "what each chat has now");
        assert_eq!(Some(on.agent_id), config_of(&crew, chat).config_id);
    }
    crew.turn(&own, "mode").await.unwrap();
    assert_eq!(options_set(&crew), [both, both].concat());

    // On another agent, with one more change made while there was none.
    crew.stop_agents().await;
    save(&crew, id, |member| set_option(member, "effort", "low")).await;
    crew.turn(&group, "mode").await.unwrap();
    assert_eq!(now(&crew, &group, "model").await, "big");
    assert_eq!(now(&crew, &group, "effort").await, "low");
    let sent = options_set(&crew).len();
    crew.turn(&group, "mode").await.unwrap();
    assert_eq!(options_set(&crew).len(), sent);

    // No model of its own: the one the chat began with.
    save(&crew, id, |member| member.brain.model = None).await;
    crew.turn(&group, "mode").await.unwrap();
    assert_eq!(now(&crew, &group, "model").await, "small");
    crew.stop_agents().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_pick_in_the_chat_stays_until_the_member_gets_another_one() {
    let Some(crew) = Crew::start().await else {
        return;
    };
    let _rooms = crew.install_rooms();
    let id = "picks-chat";
    let chat = crew.hire(id, &[MODEL, EFFORT], just_does_it).await;
    crew.turn(&chat, "mode").await.unwrap();
    // The last pick of a person wins, also over a change not given yet.
    save(&crew, id, |member| set_option(member, "effort", "low")).await;
    pick(&crew, &chat, "effort", "high").await;
    for _ in 0..3 {
        crew.turn(&chat, "mode").await.unwrap();
        assert_eq!(now(&crew, &chat, "effort").await, "high");
    }
    // Another option of the member says nothing about this one.
    save(&crew, id, |member| member.brain.model = Some("big".into())).await;
    crew.turn(&chat, "mode").await.unwrap();
    assert_eq!(now(&crew, &chat, "model").await, "big");
    assert_eq!(now(&crew, &chat, "effort").await, "high");

    save(&crew, id, |member| set_option(member, "effort", "medium")).await;
    // A client sets again what the chat had. Nobody picked that.
    pick(&crew, &chat, "effort", "high").await;
    crew.turn(&chat, "mode").await.unwrap();
    assert_eq!(now(&crew, &chat, "effort").await, "medium");
    crew.stop_agents().await;
}

#[tokio::test]
async fn an_app_taken_away_is_gone_from_the_next_turn_but_not_from_a_running_one() {
    let Some(crew) = Crew::start().await else {
        return;
    };
    let _rooms = crew.install_rooms();
    install_apps(&crew);
    let id = "picks-apps";
    let both = |member: &mut CrewMember| {
        just_does_it(member);
        apps(member, &["notes-id", "tasks-id"]);
    };
    let own = crew.hire(id, &[], both).await;
    let place = group_of(id);
    let group = open_in(&crew, id, &place, &config_of(&crew, &own)).await;
    crew.turn(&own, "mode").await.unwrap();
    crew.turn(&group, "mode").await.unwrap();
    assert_eq!(reopened_with(&crew, &group), [[""; 0]; 0]);

    let agent = crew.agent(&group).await;
    let acp = &crew.host.acp;
    let taken_away = async {
        soon(async || acp.is_turn_active(&agent, group.clone()).await == Ok(true)).await;
        save(&crew, id, |member| apps(member, &["notes-id"])).await;
        tokio::time::sleep(Duration::from_millis(300)).await;
        assert_eq!(reopened_with(&crew, &group), [[""; 0]; 0]);
        assert_eq!(acp.is_turn_active(&agent, group.clone()).await, Ok(true));
        acp.cancel_prompt(&agent, group.clone()).await.unwrap();
    };
    let (ran, ()) = tokio::join!(crew.turn(&group, "hang"), taken_away);
    ran.unwrap();

    for _ in 0..2 {
        crew.turn(&group, "mode").await.unwrap();
        assert_eq!(reopened_with(&crew, &group), [["notes"]]);
    }
    assert_eq!(crew.agent(&group).await, agent);
    crew.turn(&own, "mode").await.unwrap();
    assert_eq!(reopened_with(&crew, &own), [["notes"]]);

    save(&crew, id, |member| apps(member, &["tasks-id"])).await;
    crew.turn(&group, "mode").await.unwrap();
    assert_eq!(reopened_with(&crew, &group), [["notes"], ["tasks"]]);
    crew.stop_agents().await;
}

/// Nobody knows then whether the agent still has the old list.
#[tokio::test]
async fn a_chat_that_could_not_change_its_apps_in_place_opens_on_another_agent() {
    let Some(crew) = Crew::start().await else {
        return;
    };
    let _rooms = crew.install_rooms();
    install_apps(&crew);
    let id = "picks-apps-refused";
    let fails = crew.host.state().join("resume-fails");
    let env = [("MOCK_RESUME_FAIL", fails.to_str().unwrap())];
    let both = |member: &mut CrewMember| {
        just_does_it(member);
        apps(member, &["notes-id", "tasks-id"]);
    };
    let chat = crew.hire(id, &env, both).await;
    crew.turn(&chat, "mode").await.unwrap();
    let (acp, agent) = (&crew.host.acp, crew.agent(&chat).await);
    soon(async || !acp.agent_activity(&agent).await.unwrap().has_evidence()).await;

    std::fs::write(&fails, "").unwrap();
    save(&crew, id, |member| apps(member, &["notes-id"])).await;
    let refused = crew.turn(&chat, "mode").await;
    assert!(
        matches!(refused, Err(PromptTurnError::NotOwned)),
        "{refused:?}"
    );
    std::fs::remove_file(&fails).unwrap();
    for _ in 0..2 {
        crew.turn(&chat, "mode").await.unwrap();
        assert_eq!(reopened_with(&crew, &chat), [["notes"]; 2]);
    }
    assert_ne!(crew.agent(&chat).await, agent);
    crew.stop_agents().await;
}

/// A client that still knows the old list does not bring the app back.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_client_cannot_open_the_chat_with_an_app_that_was_taken_away() {
    let Some(crew) = Crew::start().await else {
        return;
    };
    install_apps(&crew);
    let id = "picks-client";
    let chat = crew
        .hire(id, &[], |m| apps(m, &["notes-id", "tasks-id"]))
        .await;
    crew.turn(&chat, "mode").await.unwrap();
    let recipe = crew.host.acp.launch_recipe(&chat).unwrap();
    crew.stop_agents().await;
    save(&crew, id, |member| apps(member, &["notes-id"])).await;

    let log = crew.log.to_string_lossy().to_string();
    let env = [("MOCK_MODES", MODES), ("MOCK_REQUEST_LOG", log.as_str())];
    let agent = crew.host.spawn_agent(&env).await;
    let old_list = recipe.mcp_servers;
    assert_eq!(old_list.as_ref().map(Vec::len), Some(2));
    let acp = &crew.host.acp;
    let opened = acp.resume_session(&agent, chat.clone(), recipe.cwd, vec![], old_list);
    opened.await.unwrap();
    assert_eq!(reopened_with(&crew, &chat), [["notes"]]);
    let saved = acp.chat_mcp_server_ids(&chat.0).unwrap();
    assert_eq!(saved, Some(vec!["notes-id".to_string()]));
    crew.stop_agents().await;
}

/// The agent left a command running, which may use the app. It is not stopped
/// behind the person's back, and gets no turn either.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_chat_that_works_with_an_app_taken_away_gets_no_turn_until_it_is_done() {
    let Some(crew) = Crew::start().await else {
        return;
    };
    let _rooms = crew.install_rooms();
    install_apps(&crew);
    let id = "picks-busy";
    let one = |member: &mut CrewMember| {
        just_does_it(member);
        apps(member, &["notes-id"]);
    };
    let chat = crew.hire(id, &[], one).await;
    crew.turn(&chat, "leave-open").await.unwrap();
    let agent = crew.agent(&chat).await;
    // One that was added can wait.
    save(&crew, id, |m| apps(m, &["notes-id", "tasks-id"])).await;
    crew.turn(&chat, "mode").await.unwrap();

    save(&crew, id, |member| apps(member, &[])).await;
    match crew.turn(&chat, "mode").await {
        Err(PromptTurnError::Failed(why)) => {
            assert_eq!(
                why,
                "Member picks-busy still does something in the background, so its apps can't \
                 change yet. Stop that, or wait until it is done, then send again."
            );
        }
        other => panic!("the turn was not refused: {other:?}"),
    }
    assert_eq!(crew.agent(&chat).await, agent);
    assert_eq!(reopened_with(&crew, &chat), [[""; 0]; 0]);
    crew.stop_agents().await;
}

/// A person's message in a group is the queue's, which has it wait and tries it
/// again. Failed, it would say nothing of the command that is in the way.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_message_in_a_group_waits_while_the_chat_works_with_an_app_taken_away() {
    let Some(crew) = Crew::start().await else {
        return;
    };
    let _rooms = crew.install_rooms();
    install_apps(&crew);
    let id = "picks-busy-group";
    let one = |member: &mut CrewMember| {
        just_does_it(member);
        apps(member, &["notes-id"]);
    };
    let own = crew.hire(id, &[], one).await;
    let (place, config) = (group_of(id), config_of(&crew, &own));
    let group = open_in(&crew, id, &place, &config).await;
    crew.turn(&group, "leave-open").await.unwrap();
    let agent = crew.agent(&group).await;
    save(&crew, id, |member| apps(member, &[])).await;

    let sent = send_as_the_queue(&crew, id, &place, &config).await;
    assert_eq!(sent.err(), Some(post::StartError::KeepsApp));
    assert_eq!(crew.agent(&group).await, agent);
    assert_eq!(reopened_with(&crew, &group), [[""; 0]; 0]);
    crew.stop_agents().await;
}

/// The account of the chat is at its limit, an app is taken away while the chat
/// waits, and a command still runs with it.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn work_that_waited_for_a_limit_goes_on_once_no_command_keeps_an_old_app() {
    let Some(crew) = Crew::start().await else {
        return;
    };
    let _rooms = crew.install_rooms();
    install_apps(&crew);
    let id = "picks-limit";
    let one = |member: &mut CrewMember| apps(member, &["notes-id"]);
    let chat = crew.hire(id, &[], one).await;
    crew.turn(&chat, "leave-open").await.unwrap();
    let agent = crew.agent(&chat).await;
    crew.host.set_resume(&chat, Some(now_secs() + 1)).await;
    save(&crew, id, |member| apps(member, &[])).await;

    let said = |records: &[(String, Value)]| -> Vec<String> {
        let actions = actions(records).into_iter();
        let names = actions.map(|action| action["action"].as_str().unwrap().to_string());
        names.collect()
    };
    let waits = |records: &[(String, Value)]| said(records).len() > 1;
    let records = crew.host.log_until(&chat, waits).await;
    assert_eq!(said(&records)[..2], ["resume_scheduled"; 2]);
    assert_eq!(crew.agent(&chat).await, agent);

    // The command ends with its agent.
    crew.host.acp.reap_agent(&agent).await.unwrap();
    let goes_on = |records: &[(String, Value)]| {
        let prompts = records.iter().filter(|(kind, _)| kind == "user_prompt");
        prompts.count() == 2
    };
    let records = crew.host.log_until(&chat, goes_on).await;
    assert_eq!(said(&records).last().unwrap(), "resumed");
    assert_eq!(reopened_with(&crew, &chat).last(), Some(&Vec::new()));
    crew.stop_agents().await;
}

/// Sends a person's message to the chat of `member` for `place`, with one try,
/// and waits for its end.
async fn send_as_the_queue(
    crew: &Crew,
    member: &str,
    place: &Place,
    config: &AgentConfig,
) -> Result<(), post::StartError> {
    let (acp, relay, store) = (&crew.host.acp, &crew.host.relay, installed_for_test());
    let member = MemberId::parse(member).unwrap();
    let config = config.clone();
    let resolve = move |_: &str| Some(config.clone());
    let origin = TurnOrigin::User;
    let opened = post::open(acp, &store, &member, place, &resolve, origin, None).await?;
    let turn = post::Turn {
        content: "ok".into(),
        pictures: Vec::new(),
        record: "ok".into(),
        turn_id: format!("client-turn-{}", uuid::Uuid::new_v4()),
        origin,
        sent_for: None,
        said: None,
        max_wait: Duration::ZERO,
        still_wanted: None,
        from_phone: None,
        on_taken: None,
    };
    let never = CancellationToken::new();
    let started = post::send(acp, relay, &store, &member, opened, turn, &never).await?;
    let ran = crate::web::prompt_turn::complete_prompt_turn(acp, started.running.unwrap());
    ran.await.unwrap();
    Ok(())
}

/// What an agent that is not Claude does with another list of apps is not
/// known, so it is closed when it is quiet and the chat opens on a new one.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_agent_that_cannot_change_its_apps_is_closed_between_the_turns() {
    let Some(crew) = Crew::start().await else {
        return;
    };
    let _rooms = crew.install_rooms();
    install_apps(&crew);
    let config = another_agent(&crew);
    AgentRegistry::open(crew.host.state().join(FILE_NAME)).record(&config);
    let id = "picks-other-agent";
    crew.set(id, |member| {
        just_does_it(member);
        member.brain.agent_id = config.config_id.clone().unwrap();
        apps(member, &["notes-id", "tasks-id"]);
    });
    let resolver = config.clone();
    let resolve = move |_: &str| Some(resolver.clone());
    let store = installed_for_test();
    let acp = &crew.host.acp;
    let own = open_member_chat(acp, &store, id, &resolve).await.unwrap();
    let own = SessionId(own);
    let place = group_of(id);
    let group = open_in(&crew, id, &place, &config).await;
    for chat in [&own, &group] {
        crew.turn(chat, "ok").await.unwrap();
        let agent = crew.agent(chat).await;
        soon(async || !acp.agent_activity(&agent).await.unwrap().has_evidence()).await;
    }

    // Saved in the record alone, so the turns find the old agents.
    crew.set(id, |member| apps(member, &["notes-id"]));
    let refused = crew.turn(&own, "ok").await;
    assert!(
        matches!(refused, Err(PromptTurnError::NotOwned)),
        "{refused:?}"
    );
    assert_eq!(live_owner(acp, &own).await, None);
    crew.turn(&own, "ok").await.unwrap();
    assert_eq!(reopened_with(&crew, &own), [["notes"]]);

    // A message in the group does not fail on it, also when it may not wait.
    let sent = send_as_the_queue(&crew, id, &place, &config).await;
    assert_eq!(sent, Ok(()));
    assert_eq!(reopened_with(&crew, &group), [["notes"]]);

    // Nor does what another chat sends.
    crew.set(id, |member| apps(member, &["tasks-id"]));
    let agent = crew.agent(&own).await;
    soon(async || !acp.agent_activity(&agent).await.unwrap().has_evidence()).await;
    let relay = &crew.host.relay;
    let sent = start_text_turn(acp, relay, &agent, &own, "ok".into(), "mcp", "test").await;
    assert!(sent.is_ok(), "{sent:?}");
    assert_eq!(reopened_with(&crew, &own), [["notes"], ["tasks"]]);

    // The page of the member does not wait for a turn.
    let agent = crew.agent(&own).await;
    soon(async || !acp.agent_activity(&agent).await.unwrap().has_evidence()).await;
    save(&crew, id, |member| apps(member, &[])).await;
    soon(async || live_owner(acp, &own).await.is_none()).await;
    crew.stop_agents().await;
}

/// The scripted agent as one that is not Claude.
fn another_agent(crew: &Crew) -> AgentConfig {
    let script = crew.host.state().join("another_agent.py");
    std::fs::write(&script, MOCK_AGENT).unwrap();
    let mut config = crew.host.mock_agent_config(&[
        ("MOCK_SESSION_IDS", "unique"),
        ("MOCK_REQUEST_LOG", crew.log.to_str().unwrap()),
    ]);
    config.config_id = Some("custom:another-agent".into());
    config.name = "Another agent".into();
    config.command = find_python().unwrap().into();
    config.args = vec!["-u".into(), script.to_string_lossy().into_owned()];
    config
}

/// After all of it: the session that is opened for the apps has the rules that
/// make the agent ask, and the mode that asks is set before the turn. An option
/// saved for the member that turns the questions off does not reach the chat.
#[tokio::test]
async fn a_member_that_asks_first_still_does_after_everything_was_changed() {
    let Some(crew) = Crew::start().await else {
        return;
    };
    let _rooms = crew.install_rooms();
    install_apps(&crew);
    let id = "picks-asks";
    let env = [
        MODEL,
        (
            "MOCK_MODES",
            "bypassPermissions;default,acceptEdits,bypassPermissions",
        ),
        ("MOCK_AUTO_APPROVE", "false"),
        ("MOCK_RESUME_RESETS", "1"),
    ];
    let one = |member: &mut CrewMember| {
        member.approvals = Ask;
        apps(member, &["tasks-id"]);
    };
    let chat = crew.hire(id, &env, one).await;
    crew.turn(&chat, "mode").await.unwrap();
    assert_eq!(current_mode(&crew, &chat).await, "default");

    save(&crew, id, |member| {
        member.brain.model = Some("big".into());
        set_option(member, "auto_approve", "true");
        apps(member, &[]);
    })
    .await;
    crew.turn(&chat, "mode").await.unwrap();
    assert_eq!(
        crew.opened(),
        [request("new", "all"), request("resume", "all")]
    );
    assert_eq!(reopened_with(&crew, &chat), [[""; 0]]);
    assert_eq!(now(&crew, &chat, "model").await, "big");
    assert_eq!(now(&crew, &chat, "auto_approve").await, "false");
    assert_eq!(current_mode(&crew, &chat).await, "default");

    // It gets the option once it may act without asking.
    save(&crew, id, just_does_it).await;
    crew.turn(&chat, "mode").await.unwrap();
    assert_eq!(now(&crew, &chat, "auto_approve").await, "true");
    crew.stop_agents().await;
}

async fn current_mode(crew: &Crew, chat: &SessionId) -> String {
    let agent = crew.agent(chat).await;
    let controls = crew.host.acp.reported_controls(&agent, chat.clone()).await;
    let modes = controls.unwrap().unwrap().modes.unwrap();
    modes["currentModeId"].as_str().unwrap().to_string()
}

/// The account `chat` runs on.
async fn account_of(crew: &Crew, chat: &SessionId) -> String {
    let agent = crew.agent(chat).await;
    match crew.host.acp.agent_launch(&agent).unwrap().claude {
        ClaudeLaunchAuth::Account(id) => id,
        other => panic!("no account: {other:?}"),
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_sign_in_a_person_picks_goes_to_the_other_chats_and_a_move_of_the_host_does_not() {
    let usage = [("default", 10.0), ("Spare", 10.0)];
    let Some(host) = Host::start(&usage, "default").await else {
        return;
    };
    let crew = Crew::on(host);
    let _rooms = crew.install_rooms();
    let id = "picks-account";
    let own = crew.hire(id, &[], just_does_it).await;
    let place = group_of(id);
    let group = open_in(&crew, id, &place, &config_of(&crew, &own)).await;
    for chat in [&own, &group] {
        crew.turn(chat, "mode").await.unwrap();
        assert_eq!(account_of(&crew, chat).await, "default");
    }
    let spare = crew.host.accounts["Spare"].clone();
    let claude = crew.host.acp.claude_agent();
    let set = claude.set_chat_account("", &own.0, Some(&spare), None, SignInCheck::Skip);
    set.await.unwrap();
    crew.move_account(&own).await;
    crew.turn(&group, "mode").await.unwrap();
    assert_eq!(account_of(&crew, &group).await, "default");

    // The same, picked on the page of the member.
    picked_sign_in(&own.0, Provider::Claude, Some(&spare));
    let agent = crew.agent(&own).await;
    crew.turn(&own, "mode").await.unwrap();
    assert_eq!(crew.agent(&own).await, agent, "it runs on it already");
    let moves = crew.turn(&group, "mode").await;
    assert!(matches!(moves, Err(PromptTurnError::NotOwned)), "{moves:?}");
    owner_for_send(&crew.host.acp, &group).await.unwrap();
    crew.turn(&group, "mode").await.unwrap();
    assert_eq!(account_of(&crew, &group).await, spare);

    // What a person picks elsewhere is that chat's.
    picked_sign_in(&group.0, Provider::Claude, Some("default"));
    crew.turn(&own, "mode").await.unwrap();
    assert_eq!(account_of(&crew, &own).await, spare);
    crew.stop_agents().await;
}

/// The agent of the chat has another one, so it is asked to close this one and
/// may refuse. The chat still goes to the sign-in at a later turn.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_sign_in_counts_as_given_only_once_the_old_agent_let_go_of_the_chat() {
    let usage = [("default", 10.0), ("Spare", 10.0)];
    let Some(host) = Host::start(&usage, "default").await else {
        return;
    };
    let crew = Crew::on(host);
    let _rooms = crew.install_rooms();
    let id = "picks-account-kept";
    // It answers the first close late and refuses the second.
    let own = crew
        .hire(id, &[("MOCK_CLOSE_HOLD", "1")], just_does_it)
        .await;
    let group = open_in(&crew, id, &group_of(id), &config_of(&crew, &own)).await;
    crew.turn(&group, "mode").await.unwrap();
    let agent = crew.agent(&group).await;
    let acp = &crew.host.acp;
    let other = acp.new_session(&agent, crew.host.cwd(), vec![]).await;
    let other = other.unwrap().session_id;
    let first = {
        let (acp, agent) = (Arc::clone(acp), agent.clone());
        tokio::spawn(async move { acp.close_session(&agent, other).await })
    };
    let closes = || {
        let requests = crew.requests().into_iter();
        requests
            .filter(|(method, _)| method == "session/close")
            .count()
    };
    soon(async || closes() == 1).await;

    let spare = crew.host.accounts["Spare"].clone();
    picked_sign_in(&own.0, Provider::Claude, Some(&spare));
    let refused = crew.turn(&group, "mode").await;
    assert!(
        matches!(refused, Err(PromptTurnError::Busy { .. })),
        "{refused:?}"
    );
    assert_eq!(crew.agent(&group).await, agent);

    let moves = crew.turn(&group, "mode").await;
    assert!(matches!(moves, Err(PromptTurnError::NotOwned)), "{moves:?}");
    let _ = first.await.unwrap();
    crew.turn(&group, "mode").await.unwrap();
    assert_eq!(account_of(&crew, &group).await, spare);
    crew.stop_agents().await;
}
