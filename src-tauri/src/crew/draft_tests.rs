#![allow(clippy::unwrap_used, clippy::expect_used)]
use serde_json::json;

use super::*;

fn of(tool: &str, raw: &Value) -> Option<String> {
    // Kind `other` is what the host sees for every MCP tool.
    DraftText::for_call(Some("other"), Some(tool), raw).map(|draft| draft.as_str().to_string())
}

fn draft(raw: &Value) -> Option<String> {
    of("mcp__mail__reply", raw)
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
fn a_draft_is_the_exact_original_text() {
    let text = "  Hi Ana,\n\n\tYou are on the *Basic* plan until May.\r\nhttps://shop.example.com/item?id=42#refunds — ok? 👋\n";
    assert_eq!(draft(&json!({"text": text})).as_deref(), Some(text));
}

#[test]
fn a_text_over_the_edit_limit_has_no_draft() {
    let longest = "é".repeat(MAX_DRAFT_BYTES / 2);
    assert_eq!(draft(&json!({"text": longest})), Some(longest.clone()));
    assert_eq!(draft(&json!({"text": format!("{longest}a")})), None);
}

/// The card shows the words, and what the person makes of them is taken.
#[test]
fn a_word_under_a_line_about_a_password_is_no_secret() {
    for text in ["I reset your password\nThanks", "Ganti kata sandi\nBesok", "## Change your password\n\nHello!"] {
        assert_eq!(draft(&json!({"text": text})).as_deref(), Some(text));
        assert!(DraftText::exact(text).is_some(), "{text}");
    }
    assert_eq!(draft(&json!({"text": "Your new password\nhunter"})), None);
}

#[test]
fn a_text_with_a_secret_has_no_draft() {
    assert_eq!(draft(&json!({"text": "Hi Ana, your new password: hunter2"})), None);
    // A later field does not stand in for it.
    assert_eq!(draft(&json!({"text": "password: hunter2", "body": "Hi"})), None);
}

#[test]
fn only_clear_message_calls_have_a_draft() {
    let raw = json!({"text": "Hi"});
    for kind in [None, Some("execute"), Some("delete"), Some("edit"), Some("move"), Some("switch_mode"), Some("read"), Some("search"), Some("think")] {
        assert_eq!(DraftText::for_call(kind, Some("mcp__mail__reply"), &raw), None, "{kind:?}");
    }
    assert_eq!(DraftText::for_call(Some("other"), None, &raw), None);
    assert_eq!(of("mcp__playwright__browser_type", &json!({"element": "Password", "ref": "e1", "text": "hunter2"})), None);
    assert_eq!(of("mcp__troupe__comu_type_text", &json!({"window_id": 1, "text": "hunter2"})), None);
    assert_eq!(of("mcp__gmail__delete_message", &json!({"message": "18c2"})), None);
    assert_eq!(of("mcp__github__create_or_update_file", &json!({"path": "a", "content": "b", "message": "fix"})), None);
    assert_eq!(of("mcp__ops__run_command", &json!({"command": "ls", "comment": "look"})), None);
}

#[test]
fn text_beside_a_path_is_a_message_only_for_a_comment_tool() {
    for raw in [
        json!({"path": "/a", "content": "file"}), json!({"filename": "a", "text": "file"}), json!({"filePath": "a", "message": "fix"}),
        json!({"uri": "a", "options": {"content": "file"}}), json!({"options": {"file_path": "a", "text": "file"}}),
    ] {
        assert_eq!(of("mcp__drive__post", &raw), None, "{raw}");
    }
    let raw = json!({"path": "src/a.rs", "body": "Nit: rename"});
    assert_eq!(of("mcp__github__add_review_comment", &raw).as_deref(), Some("Nit: rename"));
    assert_eq!(of("mcp__github__add_review_comment", &json!({"path": "src/a.rs", "content": "file"})), None);
}

#[test]
fn debug_output_never_shows_the_draft() {
    let draft = DraftText::for_call(Some("other"), Some("mcp__mail__reply"), &json!({"text": "private words"})).unwrap();
    assert_eq!(format!("{draft:?}"), "[draft: 13 bytes]");
}
