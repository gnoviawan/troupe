use std::path::Path;

use super::events::{self, Event, Kind};
use super::lifecycle::{is_active_for, PushDispatcherLease};

#[tokio::test]
async fn lease_starts_deduplicates_per_state_dir_and_stops_cleanly() {
    let dir = tempfile::tempdir().unwrap();
    assert!(!is_active_for(dir.path()));

    let first = PushDispatcherLease::start(dir.path());
    assert!(is_active_for(dir.path()));

    let second = PushDispatcherLease::start(dir.path());
    assert!(is_active_for(dir.path()));

    // Publishing an event when no subscriptions exist creates no files on disk.
    events::publish(Event {
        id: "evt-idle".to_string(),
        host_id: None,
        state_dir: Some(dir.path().to_path_buf()),
        chat: Some("chat-1".to_string()),
        chat_title: None,
        kind: Kind::TurnFinished,
        created: events::now(),
        excluded_device: None,
    });
    assert!(!dir.path().join("remote").exists());

    first.stop().await;
    assert!(is_active_for(dir.path()));

    second.stop().await;
    assert!(!is_active_for(dir.path()));
}

#[tokio::test]
async fn empty_state_dir_returns_inert_lease() {
    let lease = PushDispatcherLease::start(Path::new(""));
    lease.stop().await;
}
