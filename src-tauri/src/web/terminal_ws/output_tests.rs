//! A client gets base64 only when it asked for it. An older app drops a type it doesn't know, and
//! its terminal would stay black.

use serde_json::{json, Value};
use tokio::sync::{broadcast, mpsc};
use troupe_protocol::terminal::{WebTerminalBase64Frame, WebTerminalFrame};

use super::*;

/// All 256 bytes, so text that is no UTF-8 too.
fn bytes() -> Vec<u8> {
    (0..=255).collect()
}

async fn sent(rx: &mut mpsc::Receiver<Message>) -> String {
    let Some(Message::Text(text)) = rx.recv().await else {
        panic!("no message");
    };
    text.as_str().to_owned()
}

fn replay() -> TerminalReplay {
    let chunks = [(4, bytes()), (5, Vec::new())];
    TerminalReplay {
        chunks: chunks.into_iter().map(|(seq, data)| TerminalOutputChunk { seq, data }).collect(),
        gap: true,
        reset: false,
        latest_seq: 5,
        log_epoch: "epoch".into(),
        receiver: broadcast::channel(1).1,
    }
}

fn snapshot() -> Value {
    json!({ "cwd": "/w", "gitBranch": null, "gitStatus": null, "exitCode": 0, "exited": false })
}

#[test]
fn only_a_client_that_asks_gets_base64() {
    assert_eq!(OutputFormat::asked(&json!({ "lastSeq": 0, "output": "base64" })), OutputFormat::Base64);
    // Clients from before this, and ones that ask for a form from after it.
    for attach in [json!({ "lastSeq": 0 }), json!({ "output": "zstd" }), json!({ "output": ["base64"] }), json!({ "output": true }), json!({ "output": null }), Value::Null] {
        assert_eq!(OutputFormat::asked(&attach), OutputFormat::Numbers, "{attach}");
    }
}

#[tokio::test]
async fn a_client_that_does_not_ask_gets_the_messages_of_before() {
    let (tx, mut rx) = mpsc::channel(4);
    let chunk = TerminalOutputChunk { seq: 7, data: bytes() };
    OutputFormat::Numbers.send(&tx, "t", chunk).await.unwrap();
    let text = sent(&mut rx).await;
    let expected = json!({ "type": "data", "terminalId": "t", "seq": 7, "data": bytes() });
    assert_eq!(serde_json::from_str::<Value>(&text).unwrap(), expected);
    assert!(matches!(serde_json::from_str(&text), Ok(WebTerminalFrame::Data(_))));

    OutputFormat::Numbers.send_replay(&tx, "t", &replay(), snapshot()).await.unwrap();
    let text = sent(&mut rx).await;
    let chunks = json!([{ "seq": 4, "data": bytes() }, { "seq": 5, "data": [] }]);
    let expected = json!({ "type": "replay", "terminalId": "t", "chunks": chunks, "gap": true, "reset": false,
        "logEpoch": "epoch", "latestSeq": 5, "snapshot": snapshot() });
    assert_eq!(serde_json::from_str::<Value>(&text).unwrap(), expected);
    assert!(matches!(serde_json::from_str(&text), Ok(WebTerminalFrame::Replay(_))));
}

#[tokio::test]
async fn a_client_that_asks_gets_the_same_output_as_base64() {
    let (tx, mut rx) = mpsc::channel(4);
    let chunk = TerminalOutputChunk { seq: 7, data: bytes() };
    OutputFormat::Base64.send(&tx, "t", chunk).await.unwrap();
    let Ok(WebTerminalBase64Frame::Data(data)) = serde_json::from_str(&sent(&mut rx).await) else {
        panic!("not the type that was asked for");
    };
    assert_eq!((data.terminal_id.as_str(), data.seq), ("t", 7));
    assert_eq!(STANDARD.decode(data.data).unwrap(), bytes());

    OutputFormat::Base64.send_replay(&tx, "t", &replay(), snapshot()).await.unwrap();
    let Ok(WebTerminalBase64Frame::Replay(got)) = serde_json::from_str(&sent(&mut rx).await) else {
        panic!("not the type that was asked for");
    };
    let chunks: Vec<(u64, Vec<u8>)> = got.chunks.into_iter().map(|chunk| (chunk.seq, STANDARD.decode(chunk.data).unwrap())).collect();
    assert_eq!(chunks, [(4, bytes()), (5, Vec::new())]);
    assert_eq!((got.gap, got.reset, got.latest_seq, got.log_epoch.as_str()), (true, false, 5, "epoch"));
    assert_eq!(serde_json::to_value(got.snapshot).unwrap(), snapshot());
}
