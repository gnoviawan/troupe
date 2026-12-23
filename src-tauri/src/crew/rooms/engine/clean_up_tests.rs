//! A crew change, or a chat that took a turn, while the store cannot save.
//! The clock stands still while anything can run, so a short sleep is enough
//! for all of it.

use super::*;

const A_MOMENT: Duration = Duration::from_millis(5);

/// A host whose member ana runs a turn.
async fn working() -> (Host, Turn, oneshot::Sender<()>) {
    let host = host(&["ana"], Some("ana"));
    let (running, release, runs) = hold();
    host.agent("ana", vec![running]);
    let turn = host.send("Go", &[]).remove(0);
    runs.await.unwrap();
    tokio::time::sleep(A_MOMENT).await;
    (host, turn, release)
}

#[tokio::test(start_paused = true)]
async fn a_deleted_group_is_stopped_at_once_and_cleared_once_that_can_be_saved() {
    let (host, _turn, _never) = working().await;
    let disk = fill_disk(host.dir.path());
    host.crew.delete_group(GROUP).unwrap();
    tokio::time::sleep(A_MOMENT).await;
    assert!(!host.engine.sink.is_busy(&chat_of("ana")), "cancelled");
    let entries = || host.engine.store.page(GROUP, None, 10).unwrap().entries;
    assert_eq!(entries().len(), 2);

    // The same id again does not bring the old entries back to work.
    host.crew
        .upsert_group(group(&["ana"], Some("ana")))
        .unwrap();
    assert_eq!(host.refusal("Hi", &[]), "CREW_ROOMS_UNAVAILABLE");
    free_disk(&disk);
    tokio::time::sleep(ROUND * 2).await;
    assert!(entries().is_empty());
    let turn = host.send("Hi", &[]).remove(0);
    assert_eq!(host.ended(&turn.id).await.state, TurnState::Done);
}

#[tokio::test(start_paused = true)]
async fn a_let_go_member_is_stopped_at_once_and_its_turn_ended_later() {
    let (host, turn, _never) = working().await;
    let disk = fill_disk(host.dir.path());
    host.crew.let_go("ana").unwrap();
    tokio::time::sleep(A_MOMENT).await;
    assert!(!host.engine.sink.is_busy(&chat_of("ana")), "cancelled");
    assert_eq!(host.turn(&turn.id).state, TurnState::Running);

    free_disk(&disk);
    tokio::time::sleep(ROUND * 2).await;
    let turn = host.turn(&turn.id);
    assert_eq!(turn.state, TurnState::Failed);
    assert_eq!(turn.reason.as_deref(), Some("member_gone"));
}

#[tokio::test(start_paused = true)]
async fn a_chat_that_could_not_be_saved_is_saved_with_the_end() {
    let host = host(&["ana"], Some("ana"));
    let disk = fail_updates(host.dir.path(), "UPDATE OF chat_id");
    let (running, release, runs) = hold();
    host.agent("ana", vec![running]);
    let turn = host.send("Go", &[]).remove(0);
    runs.await.unwrap();
    tokio::time::sleep(A_MOMENT).await;
    let now_running = host.turn(&turn.id);
    assert_eq!(now_running.state, TurnState::Running);
    assert_eq!(now_running.chat_id, None);

    free_disk(&disk);
    release.send(()).unwrap();
    let done = host.ended(&turn.id).await;
    assert_eq!(done.state, TurnState::Done);
    assert_eq!(done.chat_id, Some(chat_of("ana")));
    assert_eq!(done.chat_turn_id, Some(chat_turn_id(&turn.id)));
}
