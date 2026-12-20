#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::time::Duration;

use axum::extract::ws::Message;
use futures::channel::mpsc as socket_channel;
use futures::{SinkExt, StreamExt};
use serde_json::{json, Value};
use tokio_util::sync::CancellationToken;

use super::run_writer;
use crate::browser_automation::engine::chromium::FRAME_DELIVERY_WAIT;
use crate::web::watch::{WatchHub, WatchKind};
use crate::web::ws::{outbound_channel, OutboundSender};

const TAB: &str = "tab-1";

/// A connection whose write loop writes into a socket that takes one message
/// at a time: a send completes only once the test has read the message.
fn connection() -> (OutboundSender, socket_channel::Receiver<Message>) {
    let (out, out_rx) = outbound_channel(16, 15);
    let (socket, written) = socket_channel::channel(0);
    tokio::spawn(run_writer(
        socket.sink_map_err(axum::Error::new),
        out_rx,
        CancellationToken::new(),
    ));
    (out, written)
}

fn watch(hub: &WatchHub, out: &OutboundSender) {
    hub.subscribe(
        WatchKind::BrowserScreencast,
        TAB,
        out,
        || json!({ "tabId": TAB }),
    )
    .expect("subscribe");
}

async fn read(socket: &mut socket_channel::Receiver<Message>) -> Value {
    match socket.next().await.expect("socket open") {
        Message::Text(text) => serde_json::from_str(text.as_str()).expect("json frame"),
        other => panic!("expected a text frame, got {other:?}"),
    }
}

#[tokio::test]
async fn a_tracked_frame_signals_once_the_socket_has_written_it() {
    let hub = WatchHub::new();
    let (out, mut socket) = connection();
    watch(&hub, &out);
    assert_eq!(read(&mut socket).await["reset"], json!(true));

    let mut written = hub.publish_tracked(
        WatchKind::BrowserScreencast,
        TAB,
        || json!({ "data": "f1" }),
    );
    assert_eq!(written.len(), 1);
    let mut signal = written.pop().unwrap();
    assert!(
        tokio::time::timeout(Duration::from_millis(100), &mut signal)
            .await
            .is_err(),
        "no signal while the frame waits on the socket"
    );
    assert_eq!(read(&mut socket).await["delta"], json!({ "data": "f1" }));
    assert_eq!(signal.await, Ok(()));
}

#[tokio::test]
async fn a_tracked_frame_whose_socket_is_gone_signals_by_dropping() {
    let hub = WatchHub::new();
    let (out, socket) = connection();
    watch(&hub, &out);
    drop(socket);

    let signal = hub
        .publish_tracked(
            WatchKind::BrowserScreencast,
            TAB,
            || json!({ "data": "f1" }),
        )
        .pop()
        .unwrap();
    let outcome = tokio::time::timeout(Duration::from_secs(5), signal)
        .await
        .expect("the signal resolves without a write");
    assert!(outcome.is_err(), "a frame never written drops its signal");
}

#[tokio::test]
async fn a_stuck_connection_holds_only_its_own_signal_past_the_wait_bound() {
    let hub = WatchHub::new();
    let (healthy, mut healthy_socket) = connection();
    let (stuck, _stuck_socket) = connection();
    watch(&hub, &healthy);
    watch(&hub, &stuck);
    assert_eq!(read(&mut healthy_socket).await["reset"], json!(true));

    let mut written = hub
        .publish_tracked(
            WatchKind::BrowserScreencast,
            TAB,
            || json!({ "data": "f1" }),
        )
        .into_iter();
    let (to_healthy, to_stuck) = (written.next().unwrap(), written.next().unwrap());
    assert_eq!(
        read(&mut healthy_socket).await["delta"],
        json!({ "data": "f1" })
    );
    assert_eq!(to_healthy.await, Ok(()));
    assert!(
        tokio::time::timeout(FRAME_DELIVERY_WAIT, to_stuck)
            .await
            .is_err(),
        "a peer that reads nothing never signals; the engine's wait bound releases the frame"
    );
}
