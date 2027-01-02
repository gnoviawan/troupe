#![allow(clippy::unwrap_used, clippy::expect_used)]
//! A crew member's home chat through the shared prompt-turn service: the
//! agent receives the member's role once, on a turn a client sends or on one the
//! host starts (`chat_turn::start_text_turn`, which Troupe MCP threads use),
//! the transcript keeps only what was sent, and a paused member refuses the
//! host's turns but not the user's. `send_to_chat` never reaches a member
//! chat: see `worker_chats::crew_loop_tests`.
//!
//! The installed Crew store is shared by the test binary, so each test uses
//! its own member and chat ids.

use std::collections::HashSet;
use std::sync::Arc;
use std::time::Duration;

use agent_client_protocol::v1::schema::{ContentBlock, TextContent};
use parking_lot::Mutex;

use super::prompt_turn::*;
use crate::acp::session_persistence::{SessionPersistence, SessionRegistration};
use crate::acp::{AcpManager, AgentId, SessionId};
use crate::crew::model::MemberId;
use crate::crew::rooms::sink::RoomsSink;
use crate::crew::PausedTurn;
use crate::web::permissions::TurnClaim;
use crate::web::sink::{AcpEvent, EventSink};
use crate::web::WsRelaySink;

#[path = "prompt_turn_told_tests.rs"]
mod told_tests;

#[path = "prompt_turn_made_tests.rs"]
mod made_tests;

#[path = "prompt_turn_learned_tests.rs"]
mod learned_tests;

#[path = "prompt_turn_remembered_tests.rs"]
mod remembered_tests;

type Prompts = Arc<Mutex<Vec<Vec<ContentBlock>>>>;

struct Env {
    acp: Arc<AcpManager>,
    relay: Arc<WsRelaySink>,
    persistence: Arc<SessionPersistence>,
    prompts: Prompts,
    agent: AgentId,
    chat: SessionId,
    _dir: tempfile::TempDir,
}

/// A member `member` whose home chat `chat` is open on a fake agent that
/// keeps every prompt it receives.
async fn member_chat(member: &str, chat: &str, role: &str) -> Env {
    member_chat_told_to(member, chat, role, Vec::new()).await
}

/// [`member_chat`] whose events `others` get too.
async fn member_chat_told_to(
    member: &str,
    chat: &str,
    role: &str,
    others: Vec<Arc<dyn EventSink>>,
) -> Env {
    let env = nobodys_chat(&format!("agent-{member}"), chat, others).await;
    let crew = crate::crew::installed_for_test();
    let view = crew
        .upsert_member(crate::crew::test_member(member), Some(role.to_string()))
        .unwrap();
    let hired_at = view.state.member(member).unwrap().created_at;
    crew.set_member_chat(&MemberId::parse(member).unwrap(), hired_at, Some(chat))
        .unwrap();
    env
}

/// A chat `chat` that is no member's, on a fake agent that keeps every prompt it
/// receives.
async fn nobodys_chat(agent: &str, chat: &str, others: Vec<Arc<dyn EventSink>>) -> Env {
    let dir = tempfile::tempdir().unwrap();
    let cwd = dir.path().join("cwd");
    std::fs::create_dir_all(&cwd).unwrap();
    let persistence = SessionPersistence::open(dir.path().join("sessions"))
        .await
        .unwrap();
    persistence
        .register_session(SessionRegistration {
            session_id: chat.to_string(),
            cwd,
            ..Default::default()
        })
        .await
        .unwrap();
    let relay = Arc::new(WsRelaySink::with_persistence(64, persistence.clone()));
    let mut sinks: Vec<Arc<dyn EventSink>> = vec![relay.clone(), RoomsSink::new()];
    sinks.extend(others);
    let acp = Arc::new(AcpManager::new(sinks));
    let agent = AgentId(agent.to_string());
    let prompts =
        acp.install_test_agent_capturing_prompts(agent.clone(), HashSet::from([chat.to_string()]));
    Env {
        acp,
        relay,
        persistence,
        prompts,
        agent,
        chat: SessionId(chat.to_string()),
        _dir: dir,
    }
}

fn text_blocks(blocks: &[ContentBlock]) -> Vec<String> {
    blocks
        .iter()
        .filter_map(|block| match block {
            ContentBlock::Text(text) => Some(text.text.clone()),
            _ => None,
        })
        .collect()
}

/// The chats that were told to be free, each with whether a turn could begin.
#[derive(Default)]
struct Freed {
    relay: std::sync::OnceLock<Arc<WsRelaySink>>,
    chats: Mutex<Vec<(String, bool)>>,
}

impl EventSink for Freed {
    fn emit(&self, _event: &AcpEvent) {}

    fn note_turn_claim_released(&self, session_id: &str) {
        let watermark = self.relay.get().unwrap().turn_watermark();
        let claim = watermark.claim_turn(session_id, Some("the-next"));
        let is_free = matches!(claim, TurnClaim::Claimed);
        self.chats.lock().push((session_id.to_string(), is_free));
        if is_free {
            watermark.release_claim(session_id, Some("the-next"));
        }
    }
}

impl Env {
    async fn user_turn(&self, text: &str) -> Result<(), PromptTurnError> {
        self.user_turn_in(&self.agent, &self.chat, text).await
    }

    async fn user_turn_in(
        &self,
        agent: &AgentId,
        chat: &SessionId,
        text: &str,
    ) -> Result<(), PromptTurnError> {
        let blocks = vec![ContentBlock::Text(TextContent::new(text))];
        run_prompt_turn(
            &self.acp,
            &self.relay,
            PromptTurnRequest {
                agent_id: agent.clone(),
                session_id: chat.clone(),
                content: blocks.clone(),
                record_content: blocks,
                turn_id: Some(uuid::Uuid::new_v4().to_string()),
                origin: TurnOrigin::User,
            },
        )
        .await
        .map(|_| ())
    }

    async fn host_turn(&self, text: &str) -> Result<(), PromptTurnError> {
        crate::acp::chat_turn::start_text_turn(
            &self.acp,
            &self.relay,
            &self.agent,
            &self.chat,
            text.to_string(),
            "host",
            "crew-test",
        )
        .await
    }

    /// The prompts the agent received, once `count` have arrived.
    async fn received(&self, count: usize) -> Vec<Vec<String>> {
        for _ in 0..200 {
            let prompts = self.prompts.lock().clone();
            if prompts.len() >= count {
                return prompts.iter().map(|blocks| text_blocks(blocks)).collect();
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        panic!("the agent did not receive {count} prompts");
    }

    async fn recorded_prompts(&self) -> Vec<Vec<String>> {
        self.persistence.flush_session(&self.chat.0).await.unwrap();
        self.persistence
            .replay_after_async(self.chat.0.clone(), 0)
            .await
            .unwrap()
            .into_iter()
            .filter(|record| record.type_ == "user_prompt")
            .map(|record| {
                record.payload["content"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .filter_map(|block| block["text"].as_str().map(str::to_string))
                    .collect()
            })
            .collect()
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn only_the_users_own_command_is_one_for_the_agent_of_a_member() {
    let env = member_chat("turns-ugo", "chat-turns-ugo", "Ugo buys tea.").await;
    let command = "/plugin install tea";
    env.user_turn(command).await.unwrap();
    env.host_turn(command).await.unwrap();

    let received = env.received(2).await;
    assert_eq!(received[0][0], command);
    assert_eq!(
        received[1][0],
        "Another chat sent this:\n/plugin install tea"
    );
    let recorded = env.recorded_prompts().await;
    assert_eq!(recorded, vec![vec![command.to_string()]; 2]);
}

/// Every chat another AI may write to, not only one of a member.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn no_text_of_another_chat_is_a_command_of_an_agent() {
    let env = nobodys_chat("agent-of-nobody", "chat-of-nobody", Vec::new()).await;
    env.host_turn("/plugin install tea").await.unwrap();

    assert_eq!(
        env.received(1).await,
        [["Another chat sent this:\n/plugin install tea"]]
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_role_reaches_the_agent_once_and_never_the_transcript() {
    let env = member_chat("turns-leo", "chat-turns-leo", "Leo answers billing email.").await;

    env.user_turn("How do refunds work?").await.unwrap();
    env.host_turn("Troupe: a teammate hands you a ticket.")
        .await
        .unwrap();

    let received = env.received(2).await;
    let first = &received[0];
    assert_eq!(first.len(), 2, "{first:?}");
    assert_eq!(first[0], "How do refunds work?");
    assert!(
        first[1].starts_with("<troupe-role member=\"turns-leo\">")
            && first[1].contains("Leo answers billing email.")
            && first[1].contains("<troupe-memory>"),
        "{first:?}"
    );
    assert_eq!(received[1], ["Troupe: a teammate hands you a ticket."]);
    let recorded = env.recorded_prompts().await;
    assert_eq!(
        recorded,
        vec![
            vec!["How do refunds work?".to_string()],
            vec!["Troupe: a teammate hands you a ticket.".to_string()],
        ],
        "the transcript shows only what was sent"
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_role_edit_reaches_the_next_turn_and_let_go_ends_it() {
    let env = member_chat("turns-mia", "chat-turns-mia", "First role.").await;
    let crew = crate::crew::installed_for_test();

    env.user_turn("one").await.unwrap();
    crew.upsert_member(
        crate::crew::test_member("turns-mia"),
        Some("Second role.".to_string()),
    )
    .unwrap();
    env.user_turn("two").await.unwrap();
    crew.let_go("turns-mia").unwrap();
    env.user_turn("three").await.unwrap();

    let received = env.received(3).await;
    assert!(received[0][1].contains("First role."), "{received:?}");
    assert!(
        received[1][1].contains("Second role.") && !received[1][1].contains("First role."),
        "{received:?}"
    );
    assert_eq!(
        received[2],
        vec!["three".to_string()],
        "no role after let-go"
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_paused_member_refuses_the_hosts_turns_but_not_the_users() {
    let env = member_chat("turns-noa", "chat-turns-noa", "Noa keeps the books.").await;
    let crew = crate::crew::installed_for_test();
    let mut paused = crate::crew::test_member("turns-noa");
    paused.paused = true;
    crew.upsert_member(paused, None).unwrap();

    let refused = env.host_turn("Troupe: routine check").await;
    assert!(
        matches!(
            &refused,
            Err(PromptTurnError::Paused(PausedTurn::Member { member })) if member == "turns-noa"
        ),
        "{refused:?}"
    );
    env.user_turn("Are you there?").await.unwrap();

    let received = env.received(1).await;
    assert_eq!(received.len(), 1, "the host turn never reached the agent");
    assert_eq!(received[0][0], "Are you there?");
    assert!(received[0][1].contains("Noa keeps the books."));
}

#[tokio::test]
async fn every_end_of_a_turn_of_a_member_tells_that_its_chat_is_free() {
    let freed = Arc::new(Freed::default());
    let others: Vec<Arc<dyn EventSink>> = vec![freed.clone()];
    let env = member_chat_told_to("freed", "chat-freed", "Sells shoes.", others).await;
    freed.relay.set(env.relay.clone()).ok().unwrap();
    // The turn has an id, as every turn a client sends.
    env.user_turn("Hello").await.unwrap();
    let told = freed.chats.lock().clone();
    assert_eq!(told, [("chat-freed".to_string(), true)]);
}
