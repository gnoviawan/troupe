//! Saved Antigravity settings that let tools run unasked stop a turn that
//! must ask first.

use super::*;
use crate::acp::antigravity_guard::tests::{as_cli_launch, save_settings};
use crate::acp::antigravity_guard::Refusal;
use crate::acp::work_turn::WorkTurn;
use crate::crew::session_asking::ask_first;

fn refused_for(turn: Result<String, PromptTurnError>) -> CannotAsk {
    match turn {
        Err(PromptTurnError::CannotAsk(refusal)) => refusal,
        other => panic!("the turn was not refused: {other:?}"),
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn saved_antigravity_rules_that_skip_questions_stop_a_turn_that_must_ask() {
    let Some(crew) = Crew::start().await else {
        return;
    };
    let id = "asking-antigravity";
    crew.set(id, |member| {
        member.brain.agent_id = "antigravity-acp".into();
    });
    let gemini = crew.host.state().join("gemini");
    let unasked = json!({"toolPermission": "always-proceed"});
    let why = CannotAskWhy::ActsUnasked(Refusal::Policy("always-proceed"));
    save_settings(&gemini, &unasked);
    let config = crew.host.mock_agent_config(&[
        ("MOCK_SESSION_IDS", "unique"),
        ("MOCK_MODES", "auto;default,accept-edits,auto,plan"),
    ]);
    let config = as_cli_launch(config, &gemini);
    let resolve = move |_: &str| Some(config.clone());
    let chat = open_member_chat(&crew.host.acp, &crew.store, id, &resolve).await;
    let chat = SessionId(chat.expect("the member chat opens"));

    let refusal = refused_for(crew.turn(&chat).await);
    assert_eq!(refusal.why, why);
    assert!(!refusal.may_pass());
    assert_eq!(crew.sent(&chat).await, 0);

    let agent = crew.agent(&chat).await;
    let of_a_group = WorkTurn::new(Some("crew-lost".into()));
    let child = ask_first(&crew.host.acp, &agent, &chat, &of_a_group);
    let child = child.await.unwrap_err();
    assert!(child.contains("always-proceed"), "{child}");

    // The fix counts from the next turn, and `auto` is left for `default`.
    save_settings(&gemini, &json!({"toolPermission": "strict"}));
    assert_eq!(crew.turn(&chat).await.unwrap(), "default");

    // "Just do it" runs with them, except for work that has to ask.
    save_settings(&gemini, &unasked);
    crew.set(id, |member| member.approvals = SubagentApprovals::AllowAll);
    assert_eq!(refused_for(crew.group_turn(&chat).await).why, why);
    crew.turn(&chat).await.expect("an own turn runs");
    crew.stop_agents().await;
}
