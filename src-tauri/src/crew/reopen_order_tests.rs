#![allow(clippy::unwrap_used, clippy::expect_used)]
//! One agent reopens a chat at a time, and what the user sets while the host
//! reopens a chat in place is there afterwards.

use serde_json::Value;

use super::ask_rules_tests::{just_does_it, request, soon, Crew};
use crate::acp::config::{AgentId, SessionId};
use crate::acp::manager::{AskRules, NoAskRules};

const EFFORT: (&str, &str) = ("MOCK_EFFORT", "medium;low,medium,high");
const RESETS: (&str, &str) = ("MOCK_RESUME_RESETS", "1");

/// The agent answers its late resume, a second after this one.
async fn answer_the_late_one(crew: &Crew, agent: &AgentId) {
    let other = SessionId("another-chat".to_string());
    let acp = &crew.host.acp;
    let opens = acp.resume_session(agent, other, crew.host.cwd(), Vec::new(), None);
    opens.await.unwrap();
}

/// The effort in each report of the options of `chat`.
fn efforts(records: &[(String, Value)]) -> Vec<&str> {
    let reports = records
        .iter()
        .filter(|(kind, _)| kind == "config_options_update");
    let options = reports.flat_map(|(_, payload)| payload["configOptions"].as_array().unwrap());
    options
        .filter(|option| option["id"] == "effort")
        .filter_map(|option| option["currentValue"].as_str())
        .collect()
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_chat_that_another_agent_takes_is_not_reopened_where_it_was() {
    let Some(crew) = Crew::start().await else {
        return;
    };
    // Else the host takes any work for that of a group, and it all asks.
    let _rooms = crew.install_rooms();
    let chat = crew.hire("order-taken", &[], just_does_it).await;
    let old = crew.agent(&chat).await;
    let log = crew.log.to_string_lossy().to_string();
    let env = [
        ("MOCK_RESUME_DELAY", "1"),
        ("MOCK_REQUEST_LOG", log.as_str()),
    ];
    let new = crew.host.spawn_agent(&env).await;
    let acp = &crew.host.acp;
    let opens = acp.resume_session(&new, chat.clone(), crew.host.cwd(), Vec::new(), None);
    let holds = async {
        soon(async || crew.opened().len() == 2).await;
        acp.hold_ask_rules(&old, &chat, AskRules::All).await
    };
    let (opened, held) = tokio::join!(opens, holds);
    opened.unwrap();
    assert_eq!(held, Err(NoAskRules::Reopening));
    let resumed = [request("new", "noTimers"), request("resume", "noTimers")];
    assert_eq!(crew.opened(), resumed, "the old agent was not asked");
    assert_eq!(acp.owns_session(&old, chat.clone()).await, Ok(false));
    assert_eq!(acp.owns_session(&new, chat.clone()).await, Ok(true));
    assert!(!acp.is_reopening(&chat));
    crew.stop_agents().await;
}

/// The old agent would count as busy and keep its copy.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_agent_takes_a_chat_after_the_reopen_where_it_was() {
    let Some(crew) = Crew::start().await else {
        return;
    };
    let _rooms = crew.install_rooms();
    let env = [("MOCK_RESUME_DELAY", "1")];
    let chat = crew.hire("order-waits", &env, just_does_it).await;
    let old = crew.agent(&chat).await;
    let log = crew.log.to_string_lossy().to_string();
    let env = [("MOCK_REQUEST_LOG", log.as_str())];
    let new = crew.host.spawn_agent(&env).await;
    let acp = &crew.host.acp;
    let holds = acp.hold_ask_rules(&old, &chat, AskRules::All);
    let opens = async {
        soon(async || crew.opened().len() == 2).await;
        let opens = acp.resume_session(&new, chat.clone(), crew.host.cwd(), Vec::new(), None);
        opens.await.unwrap();
    };
    let (_, ()) = tokio::join!(holds, opens);
    assert_eq!(
        crew.opened(),
        [
            request("new", "noTimers"),
            request("resume", "all"),
            request("resume", "noTimers"),
        ]
    );
    assert_eq!(acp.owns_session(&old, chat.clone()).await, Ok(false));
    assert_eq!(acp.owns_session(&new, chat.clone()).await, Ok(true));
    assert!(!acp.is_reopening(&chat));
    crew.stop_agents().await;
}

/// The turn that the reopen is for has not reached the agent when the reopen
/// ends. Both agents would have the chat.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_agent_does_not_take_a_chat_whose_turn_begins_after_a_reopen() {
    let Some(crew) = Crew::start().await else {
        return;
    };
    let env = [("MOCK_RESUME_DELAY", "1")];
    let chat = crew.hire("order-turn", &env, just_does_it).await;
    let old = crew.agent(&chat).await;
    let log = crew.log.to_string_lossy().to_string();
    let env = [("MOCK_REQUEST_LOG", log.as_str())];
    let new = crew.host.spawn_agent(&env).await;
    let acp = &crew.host.acp;
    let resume = || acp.resume_session(&new, chat.clone(), crew.host.cwd(), Vec::new(), None);
    // Without the groups the host takes it for a turn that asks.
    let turn = crew.turn_on(old.clone(), &chat, "hang", "crew");
    let opens = async {
        soon(async || crew.opened().len() == 2).await;
        let refused = resume().await.expect_err("the old agent has a turn");
        assert!(
            refused.starts_with("ACP_SESSION_OWNED_BY_OTHER"),
            "{refused}"
        );
        soon(async || acp.is_turn_active(&old, chat.clone()).await == Ok(true)).await;
        acp.cancel_prompt(&old, chat.clone()).await.unwrap();
    };
    let (ran, ()) = tokio::join!(turn, opens);
    ran.expect("the turn runs where it began");
    let resumed = [request("new", "noTimers"), request("resume", "all")];
    assert_eq!(crew.opened(), resumed, "the new agent was not asked");

    resume().await.expect("the old agent is idle");
    assert_eq!(acp.owns_session(&old, chat.clone()).await, Ok(false));
    crew.stop_agents().await;
}

/// The agent starts the session anew after the pick, and answers with its own
/// options.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_option_picked_during_a_reopen_comes_back() {
    let Some(crew) = Crew::start().await else {
        return;
    };
    let env = [
        EFFORT,
        RESETS,
        ("MOCK_AUTO_APPROVE", "true"),
        ("MOCK_RESUME_LATE", "1"),
    ];
    let chat = crew.hire("order-pick", &env, just_does_it).await;
    crew.pick_option(&chat, "auto_approve", "false").await;
    crew.pick_option(&chat, "effort", "low").await;
    let agent = crew.agent(&chat).await;
    let holds = crew.host.acp.hold_ask_rules(&agent, &chat, AskRules::All);
    let picks = async {
        soon(async || crew.opened().len() == 2).await;
        crew.pick_option(&chat, "effort", "high").await;
        answer_the_late_one(&crew, &agent).await;
    };
    let (held, ()) = tokio::join!(holds, picks);
    assert_eq!(held, Ok(AskRules::All));
    let picked = ["auto_approve=false", "effort=low", "effort=high"];
    let restored = ["auto_approve=false", "effort=high"];
    assert_eq!(crew.sets(), [&picked[..], &restored].concat());

    // The answer to the reopen is recorded because of its other option, with
    // the effort that was picked. Then come the reports of the two restored.
    let records = crew.host.log_until(&chat, |all| efforts(all).len() >= 6);
    let records = records.await;
    let [answer, restored] = ["high", "high"];
    let own = "medium";
    assert_eq!(
        efforts(&records),
        [own, "low", "high", answer, own, restored]
    );
    crew.stop_agents().await;
}

/// The turn that reopens the chat is stopped, so the next one brings the option
/// back. The reopen itself goes on, and other agents see that.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_option_picked_during_the_reopen_of_a_stopped_turn_comes_back() {
    let Some(crew) = Crew::start().await else {
        return;
    };
    let env = [EFFORT, RESETS, ("MOCK_RESUME_LATE", "1")];
    let chat = crew.hire("order-stopped", &env, just_does_it).await;
    crew.pick_option(&chat, "effort", "low").await;
    crew.stop_while_reopening(&chat, AskRules::All).await;
    let (acp, agent) = (&crew.host.acp, crew.agent(&chat).await);
    assert!(acp.is_reopening(&chat));
    crew.pick_option(&chat, "effort", "high").await;
    answer_the_late_one(&crew, &agent).await;
    soon(async || !acp.is_reopening(&chat)).await;

    crew.until_it_has(&chat, AskRules::All).await;
    let held = acp.hold_ask_rules(&agent, &chat, AskRules::All).await;
    assert_eq!(held, Ok(AskRules::All));
    assert_eq!(crew.sets(), ["effort=low", "effort=high", "effort=high"]);
    crew.stop_agents().await;
}

/// A stopped turn lost the effort. The next reopen fails after the user picked
/// another one, and the one after it brings back that.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_option_picked_during_a_failed_reopen_replaces_the_lost_one() {
    let Some(crew) = Crew::start().await else {
        return;
    };
    let fails = crew.host.state().join("resume-fails");
    let path = fails.to_string_lossy().to_string();
    let env = [
        EFFORT,
        RESETS,
        ("MOCK_RESUME_DELAY", "1"),
        ("MOCK_RESUME_LATE", "2"),
        ("MOCK_RESUME_FAIL", path.as_str()),
    ];
    let chat = crew.hire("order-fails", &env, just_does_it).await;
    crew.pick_option(&chat, "effort", "low").await;
    crew.stop_while_reopening(&chat, AskRules::All).await;
    crew.until_it_has(&chat, AskRules::All).await;

    let (acp, agent) = (&crew.host.acp, crew.agent(&chat).await);
    let holds = acp.hold_ask_rules(&agent, &chat, AskRules::NoTimers);
    let picks = async {
        soon(async || crew.opened().len() == 3).await;
        crew.pick_option(&chat, "effort", "high").await;
        answer_the_late_one(&crew, &agent).await;
        std::fs::write(&fails, "").unwrap();
    };
    let (held, ()) = tokio::join!(holds, picks);
    assert!(matches!(held, Err(NoAskRules::NotReopened(_))), "{held:?}");
    assert!(!acp.is_reopening(&chat));

    std::fs::remove_file(&fails).unwrap();
    let held = acp.hold_ask_rules(&agent, &chat, AskRules::NoTimers).await;
    assert_eq!(held, Ok(AskRules::NoTimers));
    assert_eq!(crew.sets(), ["effort=low", "effort=high", "effort=high"]);
    crew.stop_agents().await;
}

/// Else no agent could take the chat, or reopen it, until the host restarts.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_reopen_that_fails_leaves_no_mark() {
    let Some(crew) = Crew::start().await else {
        return;
    };
    let fails = crew.host.state().join("resume-fails");
    let path = fails.to_string_lossy().to_string();
    let fail = ("MOCK_RESUME_FAIL", path.as_str());
    let env = [fail, ("MOCK_RESUME_LATE", "1")];
    let chat = crew.hire("order-marks", &env, just_does_it).await;
    let (acp, old) = (&crew.host.acp, crew.agent(&chat).await);
    let new = crew.host.spawn_agent(&[fail]).await;
    std::fs::write(&fails, "").unwrap();
    let held = acp.hold_ask_rules(&old, &chat, AskRules::All).await;
    assert!(matches!(held, Err(NoAskRules::NotReopened(_))), "{held:?}");
    assert!(!acp.is_reopening(&chat));
    let opens = acp.resume_session(&new, chat.clone(), crew.host.cwd(), Vec::new(), None);
    assert!(opens.await.is_err());
    assert!(!acp.is_reopening(&chat));

    // The agent stops before it answers.
    std::fs::remove_file(&fails).unwrap();
    let opened = crew.opened().len();
    let holds = acp.hold_ask_rules(&old, &chat, AskRules::All);
    let kills = async {
        soon(async || crew.opened().len() > opened).await;
        assert!(acp.is_reopening(&chat));
        acp.kill(&old).await.unwrap();
    };
    let (held, ()) = tokio::join!(holds, kills);
    assert!(held.is_err(), "{held:?}");
    soon(async || !acp.is_reopening(&chat)).await;
    crew.stop_agents().await;
}
