use serde_json::{Value, json};

use super::types::SessionStatus;
use super::{Env, Event, State, step};
use crate::Ids;
use crate::chat_media::{Attachment, attachments};

struct Counter(u64);

impl Ids for Counter {
    fn next_id(&mut self) -> String {
        self.0 += 1;
        format!("id-{}", self.0)
    }
}

fn chat() -> State {
    let mut state = State::default();
    let payload = json!({ "metadata": { "id": "s1", "agentId": "a", "cwd": "/w", "createdAt": 1 }, "messages": [] });
    assert!(state.install_history("s1", &payload, true, &mut Vec::new()).is_some());
    state.sessions.get_mut("s1").expect("the chat").status = SessionStatus::Active;
    state
}

fn run(state: &mut State, event: Value) {
    let mut ids = Counter(0);
    let mut env = Env { now: 1_000.0, ids: &mut ids, server_history: false };
    step(state, serde_json::from_value::<Event>(event).expect("an event"), &mut env);
}

fn blob(mime: &str, bytes: usize) -> Value {
    json!({ "type": "resource", "resource": { "uri": "attachment:///Q3%20report.pdf", "mimeType": mime, "blob": "A".repeat(bytes / 3 * 4) } })
}

fn echo(state: &mut State, block: Value) -> Vec<Value> {
    run(state, json!({ "_onUserPrompt": [{ "sessionId": "s1", "turnId": "t1", "content": [block] }, 3] }));
    state.messages["s1"].last().expect("a bubble").blocks.clone()
}

#[test]
fn an_echoed_pdf_stays_a_file_card_and_can_be_sent_again() {
    let pdf = blob("application/pdf", 200 * 1024);
    let shown = echo(&mut chat(), pdf.clone());
    assert!(shown == [pdf], "the echo keeps the PDF: {:?}", shown[0]["type"]);
    assert_eq!(attachments(&shown), [Attachment::File { name: "Q3 report.pdf".into(), mime: Some("application/pdf".into()) }]);
}

#[test]
fn a_steered_pdf_stays_too() {
    let pdf = blob("application/pdf", 200 * 1024);
    let mut state = chat();
    run(&mut state, json!({ "_onUserSteer": [{ "sessionId": "s1", "steerId": "x", "content": [pdf] }, 3] }));
    assert!(state.messages["s1"].last().expect("a bubble").blocks == [pdf]);
}

#[test]
fn other_oversized_blobs_are_still_omitted() {
    let omitted = [json!({ "type": "text", "text": "[termul: oversized content block omitted]" })];
    assert_eq!(echo(&mut chat(), blob("application/zip", 200 * 1024)), omitted);
    assert!(echo(&mut chat(), blob("application/pdf", 6 * 1024 * 1024)) == omitted);
}
