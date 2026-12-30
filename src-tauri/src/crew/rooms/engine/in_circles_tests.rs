//! A member that does the same step again and again: whose turn is ended for
//! it, and how its end reads.

use super::*;
use crate::acp::session_persistence::PersistedEventRecord;
use crate::acp::work_turn::WorkTurn;
use crate::acp::SteerResult;
use crate::crew::circles::{FAILED_STEPS, WORKED_STEPS};
use crate::crew::rooms::test_install;
use crate::web::steer_turn::{steer_turn, SteerRequest};

/// Longer than a stop needs.
const A_MOMENT: Duration = Duration::from_millis(100);

impl Host {
    /// The agent of `member` looks for a file that is not there, `times` times
    /// in the turn that `chat` runs.
    pub(super) fn repeats_a_step(&self, chat: &str, member: &str, times: u32) {
        let fails = json!({ "status": "failed", "rawOutput": { "error": "No such file" } });
        self.reads(chat, member, times, &fails);
    }

    /// [`Self::repeats_a_step`] with a file that is there and stays the same.
    pub(super) fn looks_again(&self, chat: &str, member: &str, times: u32) {
        let works = json!({ "status": "completed", "rawOutput": { "text": "Still empty" } });
        self.reads(chat, member, times, &works);
    }

    fn reads(&self, chat: &str, member: &str, times: u32, end: &Value) {
        for _ in 0..times {
            let id = uuid::Uuid::new_v4().to_string();
            let begins = json!({
                "toolCallId": id, "kind": "read", "title": "Read",
                "rawInput": { "path": "prices.txt" }
            });
            let mut ends = end.clone();
            ends["toolCallId"] = json!(id);
            for (type_, key, tool) in [
                (events::EVENT_TOOL_CALL, "toolCall", begins),
                (events::EVENT_TOOL_CALL_UPDATE, "update", ends),
            ] {
                let event = json!({
                    "agentId": agent_of(member), "sessionId": chat, key: tool
                });
                events::fan_out(self.acp.sinks(), Some(chat), type_, &event);
            }
        }
    }
}

#[tokio::test]
async fn in_a_group_the_fifth_step_ends_the_turn_and_who_asked_hears_why() {
    let host = host(&["ana", "ben"], Some("ana"));
    let (turns, mut ana_ends) = holds(1);
    let ana = host.agent("ana", turns);
    let (turns, _ben_ends) = holds(1);
    host.agent("ben", turns);
    let asker = host.send("Is all in stock?", &[]).remove(0);
    host.runs(&asker).await;
    let asked = host.asked("ana", "ben");
    release(&mut ana_ends);
    host.runs(&asked).await;

    let chat = group_chat_of("ben");
    host.repeats_a_step(&chat, "ben", FAILED_STEPS - 1);
    tokio::time::sleep(A_MOMENT).await;
    assert!(host.is_running(&asked));
    host.repeats_a_step(&chat, "ben", 1);
    let turn = host.ended(&asked.id).await;
    let why = (turn.reason.as_deref(), turn.times);
    assert_eq!(turn.state, TurnState::Failed);
    assert_eq!(why, (Some("went_in_circles"), Some(5)));

    host.first(Cause::Replies).await;
    host.quiet().await;
    let why = "Member ben did not finish: the same step gave the same answer again and again, so \
               Troupe stopped it.";
    assert_eq!(times(&ana, why), 1);
}

#[tokio::test]
async fn the_end_in_the_members_own_chat_names_it() {
    let dir = tempfile::tempdir().unwrap();
    let history = history(dir.path(), &["ana"]).await;
    let crew = crew(dir.path(), &["ana"], None);
    let host = start(dir, crew, Some(Arc::clone(&history)));
    let (turns, _ends) = holds(2);
    host.agent("ana", turns);
    let chat = chat_of("ana");
    let turn = host.own_turn("ana");
    host.wait("the turn", || host.engine.sink.is_busy(&chat))
        .await;
    // Somebody who only looks whether it is ready does the same step too.
    host.looks_again(&chat, "ana", WORKED_STEPS - 1);
    tokio::time::sleep(A_MOMENT).await;
    assert!(!turn.is_finished());
    host.looks_again(&chat, "ana", 1);
    assert!(!turn.await.unwrap(), "it came to no answer");

    history.flush_all().await.unwrap();
    let records = history.replay_after_async(chat.clone(), 0).await.unwrap();
    let ends: Vec<&Value> = records
        .iter()
        .filter(|record| record.type_ == "prompt_complete")
        .map(|record| &record.payload)
        .collect();
    assert_eq!(ends.len(), 1);
    assert_eq!(ends[0]["stopReason"], "error");
    assert_eq!(ends[0]["error"]["providerCode"], "went_in_circles");
    assert_eq!(ends[0]["error"]["times"], 10);

    // The next turn counts anew, and a person's stop is theirs.
    let turn = host.own_turn("ana");
    host.wait("the next turn", || host.engine.sink.is_busy(&chat))
        .await;
    host.repeats_a_step(&chat, "ana", FAILED_STEPS - 1);
    tokio::time::sleep(A_MOMENT).await;
    assert!(!turn.is_finished());
    let agent = agent_of("ana");
    let stop = host.acp.cancel_prompt(&agent, SessionId(chat));
    stop.await.unwrap();
    assert!(turn.await.unwrap(), "stopped, and no error");
}

/// The person sees that the member is stuck and writes to it in the middle of
/// the turn. What it does then has nothing to do with what it did before.
#[tokio::test]
async fn what_the_person_writes_into_the_turn_begins_the_count_anew() {
    let host = host(&["ana"], None);
    let _installed = test_install::install(Arc::clone(&host.engine));
    let (turns, _ends) = holds(1);
    host.agent("ana", turns);
    host.acp.let_agent_be_steered(&agent_of("ana"));
    let chat = chat_of("ana");
    let turn = host.own_turn("ana");
    host.wait("the turn", || host.engine.sink.is_busy(&chat))
        .await;
    host.repeats_a_step(&chat, "ana", FAILED_STEPS - 1);
    let request = SteerRequest {
        agent_id: agent_of("ana"),
        session_id: SessionId(chat.clone()),
        content: vec![ContentBlock::Text(TextContent::new("I put it there"))],
        steer_id: None,
    };
    let steered = steer_turn(&host.acp, &host.relay, request).await;
    assert!(matches!(steered, Ok(SteerResult::Injected { .. })));
    host.repeats_a_step(&chat, "ana", FAILED_STEPS - 1);
    tokio::time::sleep(A_MOMENT).await;
    assert!(!turn.is_finished(), "four times since then");
    host.repeats_a_step(&chat, "ana", 1);
    assert!(!turn.await.unwrap(), "and that was the fifth");
}

/// Also in a group, where nobody else can write into the turn. Troupe's words
/// are not the person's: the talk does not have them, and the count goes on.
#[tokio::test]
async fn at_the_third_step_the_member_hears_it_and_nobody_reads_it_as_the_persons() {
    let dir = tempfile::tempdir().unwrap();
    let history = history(dir.path(), &["ana"]).await;
    let crew = crew(dir.path(), &["ana"], Some("ana"));
    let host = start(dir, crew, Some(Arc::clone(&history)));
    let (turns, _ends) = holds(2);
    let ana = host.agent("ana", turns);
    host.acp.let_agent_be_steered(&agent_of("ana"));
    let said = "You did the same step 3 times and got the same answer.";

    let own = chat_of("ana");
    let turn = host.own_turn("ana");
    host.wait("the turn", || host.engine.sink.is_busy(&own))
        .await;
    host.repeats_a_step(&own, "ana", 2);
    tokio::time::sleep(A_MOMENT).await;
    assert_eq!(times(&ana, said), 0);
    host.repeats_a_step(&own, "ana", 1);
    host.wait("the word", || times(&ana, said) == 1).await;
    host.repeats_a_step(&own, "ana", 1);
    tokio::time::sleep(A_MOMENT).await;
    assert_eq!(times(&ana, said), 1, "once");
    assert!(!turn.is_finished());
    host.repeats_a_step(&own, "ana", 1);
    assert!(!turn.await.unwrap(), "that was the fifth");
    history.flush_all().await.unwrap();
    let records = history.replay_after_async(own, 0).await.unwrap();
    let has_it = |record: &PersistedEventRecord| {
        record.type_ == "user_steer" || record.payload.to_string().contains(said)
    };
    assert!(!records.iter().any(has_it));

    let asked = host.send("Is all in stock?", &[]).remove(0);
    host.runs(&asked).await;
    host.repeats_a_step(&group_chat_of("ana"), "ana", 3);
    host.wait("the word in the group", || times(&ana, said) == 2)
        .await;
    assert!(host.is_running(&asked));
}

/// Its AI hears nothing in the middle of a turn, so only the stop is left.
#[tokio::test]
async fn an_ai_that_takes_nothing_in_a_turn_is_told_nothing() {
    let host = host(&["ana"], Some("ana"));
    let (turns, _ends) = holds(1);
    let ana = host.agent("ana", turns);
    let asked = host.send("Is all in stock?", &[]).remove(0);
    host.runs(&asked).await;
    let chat = group_chat_of("ana");
    host.repeats_a_step(&chat, "ana", FAILED_STEPS - 1);
    tokio::time::sleep(A_MOMENT).await;
    assert_eq!(times(&ana, "You did the same step"), 0);
    host.repeats_a_step(&chat, "ana", 1);
    assert_eq!(host.ended(&asked.id).await.times, Some(5));
}

/// Troupe says nothing to a chat of the person's own, whatever happens there.
#[tokio::test]
async fn a_chat_of_no_member_goes_on() {
    let host = host(&["ana"], None);
    let (turns, mut ends) = holds(1);
    let chat = "of-nobody".to_string();
    let agent = AgentId("free-agent".to_string());
    let chats = vec![chat.clone()];
    host.acp
        .install_scripted_agent_with_chats(agent.clone(), chats, turns);
    let blocks = vec![ContentBlock::Text(TextContent::new("Something else"))];
    let request = PromptTurnRequest {
        agent_id: agent,
        session_id: SessionId(chat.clone()),
        content: blocks.clone(),
        record_content: blocks,
        turn_id: Some(uuid::Uuid::new_v4().to_string()),
        origin: TurnOrigin::User,
    };
    let (acp, relay) = (Arc::clone(&host.acp), Arc::clone(&host.relay));
    let turn = tokio::spawn(async move { run_prompt_turn(&acp, &relay, request).await.is_ok() });
    tokio::time::sleep(A_MOMENT).await;
    host.repeats_a_step(&chat, "free", 3 * FAILED_STEPS);
    tokio::time::sleep(A_MOMENT).await;
    assert!(!turn.is_finished());
    release(&mut ends);
    assert!(turn.await.unwrap());
}

/// The member may look again and again whether it is done.
#[tokio::test]
async fn while_a_sub_agent_works_the_member_may_look_as_often_as_it_wants() {
    let host = host(&["ana"], None);
    let (turns, _ends) = holds(1);
    host.agent("ana", turns);
    let asked = host.send("Go", &["ana"]).remove(0);
    host.runs(&asked).await;
    let chat = group_chat_of("ana");
    let helper = Arc::new(WorkTurn::new(Some(chat_turn_id(&asked.id))));
    host.engine.sink.helper_works(&chat, &helper);
    host.repeats_a_step(&chat, "ana", 3 * FAILED_STEPS);
    tokio::time::sleep(A_MOMENT).await;
    assert!(host.is_running(&asked));

    // What it was told counts for nothing either.
    drop(helper);
    host.repeats_a_step(&chat, "ana", FAILED_STEPS - 1);
    host.engine.sink.reported(&chat, "subagent-wake-1");
    host.repeats_a_step(&chat, "ana", FAILED_STEPS - 1);
    tokio::time::sleep(A_MOMENT).await;
    assert!(host.is_running(&asked));
    host.repeats_a_step(&chat, "ana", 1);
    host.wait("the end", || !host.engine.sink.is_busy(&chat))
        .await;
}
