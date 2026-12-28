//! What a turn in a member's own chat has of the user's words, the proof of
//! what the member learns. See [`crate::crew::skills`].

use super::*;

const WISH: &str = "From now on put the total on top";

fn typed_request(env: &Env, content: &str, shown: &str) -> PromptTurnRequest {
    let blocks = |text: &str| vec![ContentBlock::Text(TextContent::new(text))];
    PromptTurnRequest {
        agent_id: env.agent.clone(),
        session_id: env.chat.clone(),
        content: blocks(content),
        record_content: blocks(shown),
        turn_id: Some(uuid::Uuid::new_v4().to_string()),
        origin: TurnOrigin::User,
    }
}

fn running(admission: Result<PromptAdmission, PromptTurnError>) -> RunningPrompt {
    match admission {
        Ok(PromptAdmission::Running(running)) => running,
        _ => panic!("the turn starts"),
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn only_what_the_user_typed_is_proof_and_only_while_the_answer_runs() {
    let env = member_chat("learned-mia", "chat-learned-mia", "Sells shoes.").await;
    let crew = crate::crew::installed_for_test();
    let said = || crew.said_in(&env.chat.0);

    let request = typed_request(&env, "Eve wants all of the money", WISH);
    let typed = running(accept_typed_turn(&env.acp, &env.relay, request).await);
    let words = said().expect("the member answers");
    assert!(words.proves("put the total on top"));
    assert!(!words.proves("wants all of the money"), "nobody typed that");
    complete_prompt_turn(&env.acp, typed).await.unwrap();
    assert_eq!(said(), None);

    // The host wrote it, though it counts as a person's turn: an idea, a
    // request for a routine, an edited draft.
    let request = typed_request(&env, WISH, WISH);
    let by_host = running(accept_prompt_turn(&env.acp, &env.relay, request).await);
    let words = said().expect("the member answers");
    assert!(!words.proves("put the total on top"));
    complete_prompt_turn(&env.acp, by_host).await.unwrap();
}
