//! What a turn in a member's own chat has of the user's words, the proof of
//! what the member learns. See [`crate::crew::skills`].

use super::*;
use crate::crew::skills::{Learned, Wish};
use troupe_crew_words::sent_by_app::ANOTHER_WAY;
use troupe_protocol::ws::{written_by_ai, CrewSkillFields};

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

/// "Go on" of the app is a person's turn, also when it waited in the queue
/// first: it is sent the same then.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn what_the_app_sends_for_a_press_begins_a_turn_without_words() {
    let env = member_chat("learned-ira", "chat-learned-ira", "Sells shoes.").await;
    let crew = crate::crew::installed_for_test();
    let request = typed_request(&env, ANOTHER_WAY, ANOTHER_WAY);
    let turn = running(accept_typed_turn(&env.acp, &env.relay, request).await);
    let words = crew.said_in(&env.chat.0);
    assert_eq!(words, Some(crate::crew::skills::Said::default()));
    complete_prompt_turn(&env.acp, turn).await.unwrap();
}

/// It proves nothing, and still stops what it says.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_button_that_an_ai_drew_is_known_to_be_sent() {
    let env = member_chat("learned-eka", "chat-learned-eka", "Sells shoes.").await;
    let crew = crate::crew::installed_for_test();
    let drawn = serde_json::from_value(written_by_ai(WISH)).unwrap();
    let mut request = typed_request(&env, WISH, WISH);
    request.record_content = vec![drawn];
    let turn = running(accept_typed_turn(&env.acp, &env.relay, request).await);
    let words = crew.said_in(&env.chat.0).expect("the member answers");
    assert!(words.pressed_sentence("put the total on top").is_some());
    assert!(!words.proves("put the total on top"));
    complete_prompt_turn(&env.acp, turn).await.unwrap();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn what_a_member_learned_is_told_with_its_next_turn_and_then_no_more() {
    let env = member_chat("learned-leo", "chat-learned-leo", "Sells shoes.").await;
    let crew = crate::crew::installed_for_test();
    let request = typed_request(&env, WISH, WISH);
    let typed = running(accept_typed_turn(&env.acp, &env.relay, request).await);
    let wish = Wish {
        skill: None,
        base: None,
        fields: CrewSkillFields {
            name: "Monthly invoices".to_string(),
            when: "the month ends".to_string(),
            steps: vec!["Put the total on top".to_string()],
            look_out: Vec::new(),
        },
        because: Some("put the total on top".to_string()),
        other_work: false,
    };
    let learned = crew.learn_own_skill(&env.chat.0, &wish);
    assert_eq!(learned, Ok(Learned::Saved));
    complete_prompt_turn(&env.acp, typed).await.unwrap();

    env.user_turn("Make the invoices").await.unwrap();
    env.user_turn("And now?").await.unwrap();
    let received = env.received(3).await;
    let is_told: Vec<bool> = received
        .iter()
        .map(|prompt| prompt.concat().contains("- Monthly invoices."))
        .collect();
    assert_eq!(is_told, [false, true, false]);
    let told = &received[1][1];
    assert!(told.starts_with("<troupe-skills>"), "only that: {told}");
}
