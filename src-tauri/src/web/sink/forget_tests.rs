//! A chat is deleted while a client is opening it. The client must be told that it is gone. Else it
//! waits for events that never come, and the host keeps it for as long as it stays connected.

use std::sync::Arc;
use std::time::Duration;

use serde_json::json;
use tokio_util::sync::CancellationToken;

use super::epoch_tests::durable_relay;
use super::subs_props_tests::mirrored;
use super::*;
use crate::acp::session_persistence::ReplayTestHook;
use crate::web::ws::tier_of;

const SID: &str = "s";

#[derive(Clone, Copy, Debug, PartialEq)]
enum Open {
    Snapshot,
    /// From a number on that only the disk still has.
    Cursor,
}

/// Whether the client got in.
async fn open(relay: &WsRelaySink, how: Open) -> bool {
    let closing = CancellationToken::new();
    match how {
        Open::Snapshot => relay.subscribe_snapshot(SID, &closing).await.is_ok(),
        Open::Cursor => relay.subscribe(SID, Some(1), None, &closing).await.3.is_some(),
    }
}

fn nothing_is_left(relay: &WsRelaySink, how: Open) {
    assert!(mirrored(relay).unwrap().is_empty(), "{how:?}: a listener stays");
    assert!(!relay.knows_session(SID), "{how:?}: the chat is back");
}

#[tokio::test]
async fn a_chat_deleted_while_a_client_reads_it_keeps_no_listener() {
    for how in [Open::Snapshot, Open::Cursor] {
        let (relay, persistence, _root) = durable_relay("forget-race", SID).await;
        // More than the relay holds itself, so both ways read the disk.
        for _ in 0..70 {
            relay.publish(SID, "message_chunk", json!({ "sessionId": SID, "text": "x" }), tier_of("message_chunk"));
        }
        let (entered, disk_was_read) = std::sync::mpsc::channel();
        let hook = ReplayTestHook::new(entered);
        persistence.set_replay_test_hook(Arc::clone(&hook));
        let opening = tokio::spawn({
            let relay = Arc::clone(&relay);
            async move { open(&relay, how).await }
        });
        let read = move || disk_was_read.recv_timeout(Duration::from_secs(20));
        tokio::task::spawn_blocking(read).await.unwrap().expect("the disk is read");
        // As `delete_session` does it.
        persistence.delete_session(SID).await.unwrap();
        relay.forget_session(SID).await;
        hook.release();
        assert!(!opening.await.unwrap(), "{how:?}: the client is told that the chat is gone");
        nothing_is_left(&relay, how);
        persistence.shutdown().await.unwrap();
    }
}

/// The same for a chat that was never saved, opened right after it ended.
#[tokio::test]
async fn a_chat_that_was_never_saved_is_gone_for_every_way_to_open_it() {
    for how in [Open::Snapshot, Open::Cursor] {
        let relay = WsRelaySink::new();
        relay.seed_session_for_test(SID);
        assert!(open(&relay, Open::Snapshot).await);
        relay.forget_session(SID).await;
        assert!(!open(&relay, how).await, "{how:?}");
        nothing_is_left(&relay, how);
    }
}
