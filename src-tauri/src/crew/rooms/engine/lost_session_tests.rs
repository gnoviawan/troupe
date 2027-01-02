//! A turn whose agent had lost the chat before it took the prompt.

use tokio_util::sync::CancellationToken;

use super::*;
use crate::crew::rooms::model::chat_turn_again;

const LOST: &str = "ACP_SESSION_LOST: gone";

fn lost() -> FakeTurn {
    FakeTurn::Fail(LOST.to_string())
}

/// Ana in a group, with chats that are saved.
async fn saved_host() -> Host {
    let dir = tempfile::tempdir().unwrap();
    let history = SessionPersistence::open(dir.path().join("sessions"))
        .await
        .unwrap();
    for session_id in chats_of("ana") {
        let registration = SessionRegistration {
            session_id,
            cwd: dir.path().to_path_buf(),
            ..Default::default()
        };
        history.register_session(registration).await.unwrap();
    }
    let crew = crew(dir.path(), &["ana"], Some("ana"));
    start(dir, crew, Some(history))
}

#[tokio::test]
async fn a_turn_that_never_ran_is_posted_once_more_and_answered() {
    let host = saved_host().await;
    let (again, release, runs) = hold();
    let ana = host.agent("ana", vec![lost(), again]);
    let turn = host.send("Is it paid?", &[]).remove(0);
    let in_chat = Some(chat_turn_again(&turn.id));
    let taken = |turn: &Turn| turn.chat_turn_id == in_chat;
    // First, for it has an end when no second post comes.
    host.until(&turn.id, taken).await;
    runs.await.unwrap();
    host.say("ana", "Yes.");
    release.send(()).unwrap();

    let ended = host.ended(&turn.id).await;
    assert_eq!(ended.state, TurnState::Done);
    assert_eq!(ended.text.as_deref(), Some("Yes."));
    assert_eq!(ended.chat_turn_id, in_chat);
    // Both times with the message, for the first one reached nobody.
    assert_eq!(times(&ana, "Is it paid?"), 2);
}

#[tokio::test]
async fn a_turn_whose_chat_is_lost_again_fails_and_is_not_posted_a_third_time() {
    let host = saved_host().await;
    let ana = host.agent("ana", vec![lost(), lost()]);
    let turn = host.send("Is it paid?", &[]).remove(0);
    let ended = host.ended(&turn.id).await;
    assert_eq!(ended.state, TurnState::Failed);
    assert_eq!(ended.reason.as_deref(), Some("turn_failed"));
    let next = host.send("Another", &[]).remove(0);
    assert_eq!(host.ended(&next.id).await.state, TurnState::Done);
    assert_eq!(ana.lock().len(), 3);
}

#[tokio::test]
async fn a_turn_that_fails_otherwise_is_posted_once() {
    let host = saved_host().await;
    let died = "The Claude Agent process exited unexpectedly";
    let ana = host.agent("ana", vec![FakeTurn::Fail(died.to_string())]);
    let turn = host.send("Is it paid?", &[]).remove(0);
    assert_eq!(host.ended(&turn.id).await.state, TurnState::Failed);
    let next = host.send("Another", &[]).remove(0);
    assert_eq!(host.ended(&next.id).await.state, TurnState::Done);
    assert_eq!(ana.lock().len(), 2);
}

/// Whatever the agent says of it: a chat with an answer in it, and one whose
/// records cannot be read, could have done the work.
#[tokio::test]
async fn a_turn_that_may_have_run_is_not_posted_again() {
    let host = saved_host().await;
    let (answers, release, runs) = hold();
    host.agent("ana", vec![answers, FakeTurn::Stop(StopReason::EndTurn)]);
    let said = host.send("Is it paid?", &[]).remove(0);
    runs.await.unwrap();
    host.say("ana", "Yes.");
    release.send(()).unwrap();
    let said = host.ended(&said.id).await;
    let silent = host.send("Another", &[]).remove(0);
    let silent = host.ended(&silent.id).await;

    let go = CancellationToken::new();
    let ran = async |turn: &Turn, error: &str, cancel: &CancellationToken| {
        let (chat, id) = turn.clone().in_chat().unwrap();
        !host
            .engine
            .never_ran(turn, (&chat, &id), error, cancel)
            .await
    };
    assert!(!ran(&silent, LOST, &go).await);
    assert!(ran(&said, LOST, &go).await);
    assert!(ran(&silent, "another error", &go).await);
    let elsewhere = Turn {
        chat_id: Some("no-such-chat".to_string()),
        ..silent.clone()
    };
    assert!(ran(&elsewhere, LOST, &go).await);
    let of_a_job = Turn {
        work_id: Some("job".to_string()),
        ..silent.clone()
    };
    assert!(ran(&of_a_job, LOST, &go).await);
    go.cancel();
    assert!(ran(&silent, LOST, &go).await);
}
