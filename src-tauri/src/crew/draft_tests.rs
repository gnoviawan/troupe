#![allow(clippy::unwrap_used, clippy::expect_used)]
use serde_json::json;

use super::*;
use crate::crew::approvals::GuardContext;

fn draft(raw: &Value) -> Option<String> {
    Draft::from_raw(raw).map(|draft| draft.text.as_str().to_string())
}

#[test]
fn each_message_field_is_found_at_the_top_and_one_level_deep() {
    for name in ["text", "body", "message", "content", "reply", "caption", "comment"] {
        assert_eq!(draft(&json!({"channel": "C1", name: "Hi there"})).as_deref(), Some("Hi there"), "{name}");
        assert_eq!(draft(&json!({"to": "a@x", "payload": {name: "Hi there"}})).as_deref(), Some("Hi there"), "{name}");
        assert_eq!(draft(&json!({"a": {"b": {name: "Too deep"}}})), None, "{name}");
    }
}

#[test]
fn the_top_level_and_the_field_order_win() {
    assert_eq!(draft(&json!({"comment": "top", "a": {"text": "nested"}})).as_deref(), Some("top"));
    assert_eq!(draft(&json!({"body": "second", "text": "first"})).as_deref(), Some("first"));
    assert_eq!(draft(&json!({"a": {"body": "second"}, "b": {"text": "first"}})).as_deref(), Some("first"));
    // Blank and non-text fields are passed over.
    assert_eq!(draft(&json!({"text": "  ", "body": 4, "message": {"text": "inner"}})).as_deref(), Some("inner"));
    for raw in [json!({"query": "x"}), json!("text"), json!(["text"]), json!({"credentials": {"text": "x"}})] {
        assert_eq!(draft(&raw), None);
    }
}

#[test]
fn drafts_are_redacted_and_keep_their_layout() {
    let text = "Hi Ana,\n\n  use ghp_0123456789abcdefABCDEF or password=hunter2\nAuthorization: Bearer opaque\nhttps://user:pa55@example.com/a?sig=abc\n";
    assert_eq!(
        draft(&json!({"text": text})).unwrap(),
        "Hi Ana,\n\n  use [redacted] or password=[redacted]\nAuthorization: Bearer [redacted]\nhttps://[redacted]@example.com/a?[redacted]\n"
    );
}

#[test]
fn drafts_are_capped_on_a_character_boundary() {
    let exact = Draft::from_raw(&json!({"text": "a".repeat(MAX_DRAFT_BYTES)})).unwrap();
    assert!(!exact.truncated);
    assert_eq!(exact.text.as_str().len(), MAX_DRAFT_BYTES);
    // Three-byte characters do not divide 4096: the cut steps back.
    let long = Draft::from_raw(&json!({"text": "€".repeat(MAX_DRAFT_BYTES)})).unwrap();
    assert!(long.truncated);
    assert_eq!(long.text.as_str().len(), 4095);
    assert!(long.text.as_str().chars().all(|c| c == '€'));
    // A secret across the cut is redacted before it is cut.
    let text = format!("{} ghp_0123456789abcdefABCDEF", "a".repeat(MAX_DRAFT_BYTES - 8));
    let cut = Draft::from_raw(&json!({"text": text})).unwrap();
    assert!(cut.truncated);
    assert!(!cut.text.as_str().contains("ghp"));
}

#[test]
fn commands_deletes_and_file_writes_have_no_draft() {
    let context = GuardContext::from_raw(Some(&json!({"text": "Hi"})));
    for kind in [None, Some("execute"), Some("delete"), Some("edit"), Some("move"), Some("switch_mode")] {
        assert_eq!(context.draft_for(kind, Some("mcp__mail__reply")), (None, false), "{kind:?}");
    }
    for tool in ["Bash", "Write", "Edit", "MultiEdit", "NotebookEdit"] {
        assert_eq!(context.draft_for(Some("other"), Some(tool)), (None, false), "{tool}");
    }
    let (text, truncated) = context.draft_for(Some("other"), Some("mcp__mail__reply"));
    assert_eq!(text.unwrap().as_str(), "Hi");
    assert!(!truncated);
    // A file tool of an app reports kind `other`; its content is not a message.
    assert_eq!(draft(&json!({"path": "/a", "content": "file"})), None);
    assert_eq!(draft(&json!({"path": "src/a.rs", "body": "Nit: rename"})).as_deref(), Some("Nit: rename"));
}

#[test]
fn debug_output_never_shows_the_draft() {
    let context = GuardContext::from_raw(Some(&json!({"text": "private words"})));
    let shown = format!("{context:?}");
    assert!(!shown.contains("private words"), "{shown}");
    assert!(shown.contains("[draft: 13 bytes]"), "{shown}");
}
