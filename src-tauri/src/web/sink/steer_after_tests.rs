use serde_json::json;
use tokio_util::sync::CancellationToken;

use super::*;
use crate::web::sink::EventSink;
use crate::web::{EventStream, StreamItem};

async fn relay() -> (Arc<WsRelaySink>, EventStream) {
    let relay = Arc::new(WsRelaySink::new());
    relay.seed_session_for_test("s");
    let (_client, rx, _, _) = relay
        .subscribe("s", None, None, &CancellationToken::new())
        .await;
    (relay, rx)
}

fn emit(relay: &WsRelaySink, type_: &'static str, payload: Value) {
    relay.emit(&AcpEvent {
        sid: Some("s".into()),
        type_,
        payload,
    });
}

fn chunk(relay: &WsRelaySink, id: &str, text: &str) {
    emit(
        relay,
        "acp:message_chunk",
        json!({ "role": "agent", "messageId": id, "content": { "type": "text", "text": text } }),
    );
}

async fn next(rx: &mut EventStream, n: usize) -> Vec<String> {
    let mut seen = Vec::new();
    while seen.len() < n {
        let item = tokio::time::timeout(Duration::from_secs(10), rx.recv())
            .await
            .expect("an event");
        let Some(StreamItem::Event(event)) = item else {
            panic!("the stream ended")
        };
        let text = event.payload["content"]["text"]
            .as_str()
            .map(str::to_string);
        seen.push(text.unwrap_or_else(|| event.type_.to_string()));
    }
    seen
}

#[tokio::test]
async fn the_steer_follows_the_whole_message() {
    let (relay, mut rx) = relay().await;
    chunk(&relay, "m1", "one");
    let hold = relay.hold_for_steer("s");
    chunk(&relay, "m1", "two");
    hold.release_after_message(json!({ "steerId": "a" }));
    emit(&relay, "acp:usage_update", json!({ "used": 1, "size": 2 }));
    chunk(&relay, "m1", "three");
    chunk(&relay, "m2", "done");
    assert_eq!(
        next(&mut rx, 6).await,
        ["one", "two", "usage_update", "three", "user_steer", "done"]
    );
}

#[tokio::test]
async fn the_steer_goes_before_what_ended_the_message_during_the_hold() {
    let (relay, mut rx) = relay().await;
    chunk(&relay, "m1", "one");
    let hold = relay.hold_for_steer("s");
    chunk(&relay, "m1", "two");
    chunk(&relay, "m2", "done");
    hold.release_after_message(json!({ "steerId": "a" }));
    assert_eq!(next(&mut rx, 4).await, ["one", "two", "user_steer", "done"]);
}

#[tokio::test]
async fn the_end_of_the_turn_and_a_new_prompt_release_it() {
    let (relay, mut rx) = relay().await;
    chunk(&relay, "m1", "one");
    relay
        .hold_for_steer("s")
        .release_after_message(json!({ "steerId": "a" }));
    emit(
        &relay,
        "acp:prompt_complete",
        json!({ "stopReason": "end_turn" }),
    );
    chunk(&relay, "m2", "two");
    relay
        .hold_for_steer("s")
        .release_after_message(json!({ "steerId": "b" }));
    relay.record_user_prompt("s", json!({ "content": [] }));
    assert_eq!(
        next(&mut rx, 6).await,
        [
            "one",
            "user_steer",
            "prompt_complete",
            "two",
            "user_steer",
            "user_prompt"
        ]
    );
}

#[tokio::test]
async fn a_pause_releases_it_and_no_message_means_no_wait() {
    let (relay, mut rx) = relay().await;
    relay
        .hold_for_steer("s")
        .release_after_message(json!({ "steerId": "a" }));
    assert_eq!(relay.session_watermark("s"), 1);
    chunk(&relay, "m1", "one");
    relay
        .hold_for_steer("s")
        .release_after_message(json!({ "steerId": "b" }));
    assert_eq!(relay.session_watermark("s"), 2);
    assert_eq!(next(&mut rx, 3).await, ["user_steer", "one", "user_steer"]);
}
