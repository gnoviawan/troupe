//! An older app and a new one look at the same terminal. Each must get its output in the form it reads.

use std::time::Duration;

use super::tests::{gate_request, gate_test_ctx, gate_test_state};
use super::*;
use crate::pty::manager::TerminalOutputChunk;

/// The next message that carries output: its type, and the output as it is written there.
async fn output(rx: &mut mpsc::Receiver<Message>) -> (String, Value) {
    loop {
        let message = tokio::time::timeout(Duration::from_secs(10), rx.recv()).await;
        let Some(Message::Text(text)) = message.expect("output in time") else {
            panic!("the connection ended");
        };
        let frame: Value = serde_json::from_str(&text).unwrap();
        let kind = frame["type"].as_str().unwrap_or_default().to_string();
        if kind.starts_with("data") {
            return (kind, frame["data"].clone());
        }
        if kind.starts_with("replay") {
            return (kind, frame["chunks"][0]["data"].clone());
        }
    }
}

#[tokio::test]
async fn each_connection_gets_output_in_the_form_it_asked_for() {
    let state = gate_test_state(None);
    let (spawn_tx, _spawn_rx) = mpsc::channel(64);
    // A program that prints nothing of its own.
    let quiet = json!({ "projectId": "project-output", "program": "sleep", "args": ["300"] });
    let spawned = handle(gate_request("s", "spawn", quiet), &state, &spawn_tx, &mut gate_test_ctx(true)).await;
    let spawned = spawned.expect("spawn");
    let id = spawned["id"].as_str().unwrap().to_string();
    let instance = state.pty.get(&id).expect("instance");
    let chunk = |seq, text: &[u8]| TerminalOutputChunk { seq, data: text.to_vec() };
    instance.output_log.write().push_back(chunk(1, b"hi"));
    let attach = |more: Value| {
        let mut payload = json!({ "terminalId": id, "claim": spawned["claim"], "lastSeq": 0 });
        payload.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
        gate_request("a", "attach", payload)
    };

    let ((old_tx, mut old_rx), mut old) = (mpsc::channel(64), gate_test_ctx(true));
    let ((new_tx, mut new_rx), mut new) = (mpsc::channel(64), gate_test_ctx(true));
    handle(attach(json!({})), &state, &old_tx, &mut old).await.expect("attach");
    handle(attach(json!({ "output": "base64" })), &state, &new_tx, &mut new).await.expect("attach");
    assert_eq!(output(&mut old_rx).await, ("replay".into(), json!([104, 105])));
    assert_eq!(output(&mut new_rx).await, ("replay_base64".into(), json!("aGk=")));

    let _ = instance.broadcast_tx.send(chunk(2, b"yo"));
    assert_eq!(output(&mut old_rx).await, ("data".into(), json!([121, 111])));
    assert_eq!(output(&mut new_rx).await, ("data_base64".into(), json!("eW8=")));

    // The connection asks for each attach anew.
    handle(attach(json!({})), &state, &new_tx, &mut new).await.expect("attach again");
    assert_eq!(output(&mut new_rx).await.0, "replay");
    let _ = instance.broadcast_tx.send(chunk(3, b"yo"));
    assert_eq!(output(&mut new_rx).await, ("data".into(), json!([121, 111])));
    state.pty.force_kill(&id).await.unwrap();
}
