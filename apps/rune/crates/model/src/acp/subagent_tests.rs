//! `subagent-transcript.ts`: a parent's follow-up (`subagent_send`) keeps its sender, opens its
//! own message, and the subagent's next text opens a fresh one after it.

use serde_json::{Value, json};

use super::subagent::{bounded_sender, chunk_text, with_text};
use super::types::Object;

fn call() -> Object {
    json!({ "toolCallId": "d1" }).as_object().cloned().expect("an object")
}

fn texts(call: &Object) -> Vec<(String, Option<String>)> {
    call["subagentMessages"]
        .as_array()
        .expect("messages")
        .iter()
        .map(|m| (m["text"].as_str().unwrap_or_default().to_owned(), m.get("sender").and_then(Value::as_str).map(str::to_owned)))
        .collect()
}

#[test]
fn only_agent_text_or_an_attributed_user_chunk_adds_text() {
    let block = json!({ "type": "text", "text": "Check the tests too" });
    let claude = json!("  Claude ");
    assert_eq!(chunk_text(true, &block, None), Some(("Check the tests too", None)));
    assert_eq!(chunk_text(false, &block, Some(&claude)), Some(("Check the tests too", Some("Claude".to_owned()))), "a follow-up keeps its trimmed sender");
    assert_eq!(chunk_text(false, &block, None), None, "an unattributed user echo is dropped");
    assert_eq!(chunk_text(true, &block, Some(&claude)), None, "agent text never carries a sender");
    assert_eq!(chunk_text(false, &block, Some(&json!("   "))), None, "a blank sender is none");
    assert_eq!(bounded_sender(Some(&json!("x".repeat(513)))), None, "a sender past the host bound is dropped");
}

#[test]
fn a_follow_up_opens_its_own_message_and_the_next_text_another() {
    let mut dispatch = call();
    with_text(&mut dispatch, "Found 3 ", (1.0, 10.0, None, None), &[]);
    with_text(&mut dispatch, "routes.", (2.0, 11.0, None, None), &[]);
    with_text(&mut dispatch, "Check the tests too", (3.0, 12.0, None, Some("Claude".to_owned())), &[]);
    with_text(&mut dispatch, "On it.", (4.0, 13.0, None, None), &[]);
    assert_eq!(
        texts(&dispatch),
        [("Found 3 routes.".to_owned(), None), ("Check the tests too".to_owned(), Some("Claude".to_owned())), ("On it.".to_owned(), None)]
    );
}
