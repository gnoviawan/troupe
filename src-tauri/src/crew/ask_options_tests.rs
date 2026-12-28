#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The options of a member's chat when its agent starts anew or its session is
//! reopened, and what the turn after that goes by.

use super::ask_rules_tests::{just_does_it, request, soon, Crew, MODES};
use super::cannot_ask::CannotAskWhy;
use crate::acp::manager::AskRules;
use crate::acp::orchestrator::SubagentApprovals::Ask;
use crate::web::prompt_turn::PromptTurnError;

const EFFORT: (&str, &str) = ("MOCK_EFFORT", "medium;low,medium,high");
const RESETS: (&str, &str) = ("MOCK_RESUME_RESETS", "1");
const AUTO_APPROVE: &str = "MOCK_AUTO_APPROVE";

fn never_asks() -> CannotAskWhy {
    CannotAskWhy::OptionNeverAsks("auto_approve".into())
}

/// The host sets the options of a chat on a new agent one by one. A turn that
/// reopens the chat meanwhile would leave it with the agent's own.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_turn_waits_until_a_new_agent_has_the_options_of_the_chat() {
    let Some(crew) = Crew::start().await else {
        return;
    };
    let _rooms = crew.install_rooms();
    let log = crew.log.to_string_lossy().to_string();
    let env = [
        EFFORT,
        RESETS,
        ("MOCK_EFFORT_DELAY", "1"),
        ("MOCK_MODES", MODES),
        ("MOCK_REQUEST_LOG", log.as_str()),
    ];
    let chat = crew.hire("options-wait", &env, just_does_it).await;
    crew.pick_option(&chat, "effort", "high").await;
    crew.stop_agents().await;

    let new = crew.host.spawn_agent(&env).await;
    let acp = &crew.host.acp;
    let opens = acp.resume_session(&new, chat.clone(), crew.host.cwd(), vec![], None);
    let group_turn = async {
        soon(async || acp.owns_session(&new, chat.clone()).await == Ok(true)).await;
        loop {
            match crew.turn_on(new.clone(), &chat, "mode", "crew").await {
                Err(PromptTurnError::Failed(why)) if why.starts_with("ACP_TURN_IN_PROGRESS") => {
                    tokio::time::sleep(std::time::Duration::from_millis(20)).await;
                }
                ran => break ran,
            }
        }
    };
    let (opened, ran) = tokio::join!(opens, group_turn);
    opened.unwrap();
    ran.unwrap();
    assert_eq!(
        crew.opened(),
        [
            request("new", "noTimers"),
            request("resume", "noTimers"),
            request("resume", "all"),
        ]
    );
    let [picked, moved, reopened] = ["effort=high"; 3];
    assert_eq!(crew.sets(), [picked, moved, reopened, "default"]);
    crew.stop_agents().await;
}

/// The agent lists its model after the effort, which a switch of the model may
/// reset.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_reopened_chat_gets_its_model_first() {
    let Some(crew) = Crew::start().await else {
        return;
    };
    let env = [EFFORT, RESETS, ("MOCK_MODEL", "small;small,big")];
    let chat = crew.hire("options-model", &env, just_does_it).await;
    crew.pick_option(&chat, "effort", "high").await;
    crew.pick_option(&chat, "model", "big").await;
    crew.set("options-model", |member| member.approvals = Ask);
    crew.turn(&chat, "mode").await.unwrap();
    let picked = ["effort=high", "model=big"];
    let restored = ["model=big", "effort=high", "default"];
    assert_eq!(crew.sets(), [&picked[..], &restored].concat());
    crew.stop_agents().await;
}

/// The reopen of a stopped turn leaves the chat with the agent's own options,
/// and its record says so once the user picks another one. What was lost counts
/// until it is back, also an option that never asks.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_option_lost_by_a_stopped_turn_counts_before_the_next_one() {
    let Some(crew) = Crew::start().await else {
        return;
    };
    let env = [
        EFFORT,
        RESETS,
        (AUTO_APPROVE, "false"),
        ("MOCK_RESUME_DELAY", "1"),
    ];
    let chat = crew.hire("options-lost", &env, just_does_it).await;
    crew.pick_option(&chat, "auto_approve", "true").await;
    crew.stop_while_reopening(&chat, AskRules::All).await;
    crew.until_it_has(&chat, AskRules::All).await;
    crew.pick_option(&chat, "effort", "high").await;
    crew.set("options-lost", |member| member.approvals = Ask);
    assert_eq!(crew.why_not(&chat).await, never_asks());
    crew.stop_agents().await;
}

/// A new agent gets what a stopped turn lost, once. It asks where the chat did
/// not, and that stays: the turn that has to ask runs.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_new_agent_gets_the_lost_options_but_none_that_loosens_it() {
    let Some(crew) = Crew::start().await else {
        return;
    };
    let _rooms = crew.install_rooms();
    let env = [
        EFFORT,
        RESETS,
        (AUTO_APPROVE, "false"),
        ("MOCK_RESUME_DELAY", "1"),
    ];
    let chat = crew.hire("options-moved", &env, just_does_it).await;
    crew.pick_option(&chat, "effort", "high").await;
    crew.stop_while_reopening(&chat, AskRules::All).await;
    crew.until_it_has(&chat, AskRules::All).await;
    crew.pick_option(&chat, "auto_approve", "true").await;
    let picked = ["effort=high", "auto_approve=true"];
    assert_eq!(crew.sets(), picked);

    crew.move_account(&chat).await;
    let moved = [&picked[..], &["effort=high"]].concat();
    assert_eq!(crew.sets(), moved);
    crew.set("options-moved", |member| member.approvals = Ask);
    crew.turn(&chat, "mode").await.unwrap();
    let reopened = ["effort=high", "default"];
    assert_eq!(crew.sets(), [&moved[..], &reopened].concat());
    crew.stop_agents().await;
}

/// A new agent may never ask although the chat did. The option is set back, and
/// an agent that refuses that gets no turn that has to ask.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_new_agent_that_never_asks_is_made_to_ask_again() {
    let Some(crew) = Crew::start().await else {
        return;
    };
    let refuses = crew.host.state().join("approve-fails");
    let path = refuses.to_string_lossy().to_string();
    let env = [
        (AUTO_APPROVE, "true"),
        ("MOCK_AUTO_APPROVE_FAIL", path.as_str()),
    ];
    let chat = crew.hire("options-asks", &env, |_| {}).await;
    crew.pick_option(&chat, "auto_approve", "false").await;
    crew.turn(&chat, "mode").await.unwrap();

    let before = crew.sets().len();
    crew.move_account(&chat).await;
    assert_eq!(crew.sets()[before..], ["auto_approve=false"]);
    crew.turn(&chat, "mode").await.unwrap();

    std::fs::write(&refuses, "").unwrap();
    crew.move_account(&chat).await;
    assert_eq!(crew.why_not(&chat).await, never_asks());
    crew.stop_agents().await;
}

/// The same when only the session is reopened, for the turn itself.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_reopened_session_that_never_asks_gets_no_turn() {
    let Some(crew) = Crew::start().await else {
        return;
    };
    let refuses = crew.host.state().join("approve-fails");
    let path = refuses.to_string_lossy().to_string();
    let env = [
        RESETS,
        (AUTO_APPROVE, "true"),
        ("MOCK_AUTO_APPROVE_FAIL", path.as_str()),
    ];
    let chat = crew.hire("options-reset", &env, just_does_it).await;
    crew.pick_option(&chat, "auto_approve", "false").await;
    std::fs::write(&refuses, "").unwrap();
    crew.set("options-reset", |member| member.approvals = Ask);
    assert_eq!(crew.why_not(&chat).await, never_asks());

    std::fs::remove_file(&refuses).unwrap();
    crew.pick_option(&chat, "auto_approve", "false").await;
    crew.turn(&chat, "mode").await.unwrap();
    crew.stop_agents().await;
}
