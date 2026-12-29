//! What a group sees of a member's chat while and after the host moves it to
//! another account in the middle of a turn.

use super::*;
use crate::acp::limit_runtime::{is_notice_turn, send_notice};
use crate::acp::orchestrator::SubagentApprovals;
use crate::crew::rooms::test_install;
use crate::web::permissions::QuestionRendezvous;

#[tokio::test]
async fn a_question_shows_and_goes_while_and_after_the_chat_is_moved() {
    let host = host(&["ana"], Some("ana"));
    let _installed = test_install::install(Arc::clone(&host.engine));
    host.relay
        .set_question_rendezvous(Arc::new(QuestionRendezvous::new(Arc::clone(&host.acp))));
    let (turns, mut ends) = holds(2);
    host.agent("ana", turns);
    let withdraw = |id: &str| {
        let gone =
            json!({ "agentId": "helper", "sessionId": group_chat_of("ana"), "questionId": id });
        host.chat_event(events::EVENT_QUESTION_CANCELLED, gone);
    };
    let turn = host.send("Go", &[]).remove(0);
    host.runs(&turn).await;
    host.until(&turn.id, |turn| turn.chat_id.is_some()).await;

    let moving = host.begin_move("ana").await;
    host.raise_question("q-1");
    assert_eq!(host.waits_on(&turn.id), Some(json!("q-1")));
    withdraw("q-1");
    assert_eq!(host.waits_on(&turn.id), None);

    host.goes_on("ana", "claude-limit-1").await;
    drop(moving);
    host.raise_question("q-2");
    assert_eq!(host.waits_on(&turn.id), Some(json!("q-2")));
    withdraw("q-2");
    assert_eq!(host.waits_on(&turn.id), None);

    // The first turn was cut off, not released.
    ends.pop_front();
    release(&mut ends);
    assert_eq!(host.ended(&turn.id).await.state, TurnState::Done);
}

#[tokio::test]
async fn the_steps_of_a_moved_turn_are_those_of_both_sides() {
    let dir = tempfile::tempdir().unwrap();
    let persistence = SessionPersistence::open(dir.path().join("sessions"))
        .await
        .unwrap();
    persistence
        .register_session(SessionRegistration {
            session_id: group_chat_of("ana"),
            cwd: dir.path().to_path_buf(),
            ..Default::default()
        })
        .await
        .unwrap();
    let crew = crew(dir.path(), &["ana"], Some("ana"));
    let host = start(dir, crew, Some(persistence));
    let (turns, mut ends) = holds(3);
    host.agent("ana", turns);
    let tool = |id: &str| {
        let call = json!({ "toolCallId": id, "kind": "read", "title": id, "status": "completed" });
        let payload =
            json!({ "agentId": "ana-agent", "sessionId": group_chat_of("ana"), "toolCall": call });
        host.chat_event(events::EVENT_TOOL_CALL, payload);
    };
    let steps = |id: String| {
        let engine = Arc::clone(&host.engine);
        async move {
            let steps = engine.turn_steps(&id).await.unwrap();
            steps.into_iter().map(|step| step.id).collect::<Vec<_>>()
        }
    };

    let turn = host.send("Go", &[]).remove(0);
    host.runs(&turn).await;
    host.until(&turn.id, |turn| turn.chat_id.is_some()).await;
    tool("before");
    assert_eq!(steps(turn.id.clone()).await, ["before"]);
    let moving = host.begin_move("ana").await;
    host.goes_on("ana", "codex-limit-1").await;
    drop(moving);
    tool("after");
    assert_eq!(steps(turn.id.clone()).await, ["before", "after"]);
    ends.pop_front();
    release(&mut ends);
    host.ended(&turn.id).await;

    let next = host.send("And then", &[]).remove(0);
    host.runs(&next).await;
    tool("other");
    release(&mut ends);
    host.ended(&next.id).await;
    assert_eq!(steps(turn.id.clone()).await, ["before", "after"]);
}

/// A stop does not reach a sub-agent in the background, which reports later.
#[tokio::test]
async fn a_wake_after_a_stop_keeps_the_rule_of_the_stopped_turn() {
    let host = host(&["ana"], Some("ana"));
    let _installed = test_install::install(Arc::clone(&host.engine));
    host.set_group_approvals(SubagentApprovals::Ask);
    let (turns, _ends) = holds(2);
    host.agent("ana", turns);
    let turn = host.send("Go", &[]).remove(0);
    host.runs(&turn).await;
    assert_eq!(host.engine.stop_turn(&turn.id).unwrap(), 1);
    assert_eq!(host.ended(&turn.id).await.state, TurnState::Stopped);

    let wake = "subagent-wake-1";
    host.goes_on("ana", wake).await;
    let works_for = work_turn(&group_chat_of("ana"), Some(wake.to_string())).unwrap();
    assert_eq!(works_for, chat_turn_id(&turn.id));
    assert!(asks_first(&works_for));
}

/// Ana's turn took so long that ben has the only place of the host by now.
#[tokio::test(start_paused = true)]
async fn a_turn_that_lost_its_place_still_goes_on_after_a_move() {
    let dir = tempfile::tempdir().unwrap();
    let mut crew = CrewStore::open(dir.path());
    crew.turns_at_once = 1;
    hire(&crew, &["ana", "ben"], None);
    let host = start(dir, Arc::new(crew), None);
    let _installed = test_install::install(Arc::clone(&host.engine));
    let (turns, _ana_ends) = holds(2);
    host.agent("ana", turns);
    let (turns, _ben_ends) = holds(1);
    host.agent("ben", turns);
    let long = host.send("Go", &["ana"]).remove(0);
    host.runs(&long).await;
    tokio::time::sleep(MAX_RUN + ROUND).await;
    let next = host.send("And you", &["ben"]).remove(0);
    host.runs(&next).await;

    let moving = host.begin_move("ana").await;
    // The turn that was cut off lets go of the chat.
    tokio::time::sleep(Duration::from_millis(5)).await;
    let chat = SessionId(group_chat_of("ana"));
    let agent = agent_of("ana");
    let taken = send_notice(
        &host.acp,
        &host.relay,
        &agent,
        &chat,
        "Go on",
        "claude-limit",
        None,
    );
    assert_eq!(taken.await, Ok(()));
    let runs = host.engine.sink.running_turn(&chat.0);
    assert!(runs.is_some_and(|turn| is_notice_turn(&turn)));
    drop(moving);
}
