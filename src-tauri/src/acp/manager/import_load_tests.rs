use std::sync::Arc;

use super::*;
use agent_client_protocol::schema::v1::{ContentChunk, SessionUpdate};

fn importing_state() -> Arc<Mutex<DriverState>> {
    let state = Arc::new(Mutex::new(DriverState::new()));
    assert!(state.lock().try_begin_import_replay_window("s"));
    state
}

fn replay_one(state: &Mutex<DriverState>) {
    let text = ContentChunk::new("x".into());
    state
        .lock()
        .import_push("s", SessionUpdate::AgentMessageChunk(text));
}

fn limit(state: &Mutex<DriverState>, cap: u64) -> ReopenLimit<'_> {
    ReopenLimit::Replaying {
        idle: Duration::from_secs(60),
        cap: Duration::from_secs(cap),
        state,
        session_id: "s",
    }
}

async fn replay_for(state: &Mutex<DriverState>, updates: u32) {
    for _ in 0..updates {
        tokio::time::sleep(Duration::from_secs(40)).await;
        replay_one(state);
    }
}

#[tokio::test(start_paused = true)]
async fn a_load_that_keeps_replaying_outlasts_the_idle_limit() {
    let state = importing_state();
    // 200 s in all, never 60 s without an update.
    assert!(limit(&state, 300).run(replay_for(&state, 5)).await.is_ok());
}

#[tokio::test(start_paused = true)]
async fn a_silent_load_ends_at_the_idle_limit() {
    let state = importing_state();
    let waited = limit(&state, 300).run(std::future::pending::<()>()).await;
    assert_eq!(waited.unwrap_err().as_secs(), 60);
}

#[tokio::test(start_paused = true)]
async fn the_idle_limit_counts_from_the_last_update() {
    let state = importing_state();
    let one_early_update = async {
        tokio::time::sleep(Duration::from_secs(1)).await;
        replay_one(&state);
        std::future::pending::<()>().await;
    };
    let waited = limit(&state, 300).run(one_early_update).await;
    assert_eq!(waited.unwrap_err().as_secs(), 61);
}

#[tokio::test(start_paused = true)]
async fn an_endless_replay_ends_at_the_cap() {
    let state = importing_state();
    let waited = limit(&state, 300).run(replay_for(&state, 100)).await;
    assert_eq!(waited.unwrap_err().as_secs(), 300);
}

#[tokio::test(start_paused = true)]
async fn a_request_that_was_given_up_can_still_be_awaited() {
    let kept = KeptRequest::new();
    let request = async {
        tokio::time::sleep(Duration::from_secs(5)).await;
        7
    };
    let waited = tokio::time::timeout(Duration::from_secs(1), kept.wait_for(request)).await;
    assert!(waited.is_err());
    assert_eq!(kept.take().expect("still unanswered").await, 7);

    assert_eq!(kept.wait_for(async { 8 }).await, 8);
    assert!(kept.take().is_none(), "an answered request is gone");
}

#[test]
fn an_abandoned_window_records_nothing_and_refuses_another_import() {
    let state = importing_state();
    state.lock().abandon_import("s");

    let text = ContentChunk::new("late".into());
    let mut driver = state.lock();
    assert!(driver.is_abandoned_import("s"));
    assert!(driver
        .import_push("s", SessionUpdate::UserMessageChunk(text))
        .is_some_and(|steps| steps.is_empty()));
    assert!(driver.import_finish("s").is_empty());
    assert!(
        driver.last_import_update("s").is_some(),
        "it still counts as progress"
    );
    assert!(!driver.try_begin_import_replay_window("s"));

    driver.finish_replay_window("s");
    assert!(driver.try_begin_import_replay_window("s"));
}
