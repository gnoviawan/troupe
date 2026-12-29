#![allow(clippy::unwrap_used)]
use serde_json::{json, Value};

use super::{told_of, Card};

/// The facts under the title, and the title.
fn told(tool: &str, app: Option<&str>, kind: &str, call: Value) -> Option<String> {
    let card = json!({
        "requestId": "r-1", "kind": kind, "toolName": tool, "mcpServer": app,
        "title": "Edit /home/dina/shop/orders.txt"
    });
    let card: Card = serde_json::from_value(card).unwrap();
    let words = told_of(&card, "Mia", call.as_object().unwrap())?;
    assert!(!words.tell_all(), "there is no yes to it");
    assert_eq!((words.text, words.command), (None, None));
    let facts = words.facts.iter();
    let facts: Vec<String> = facts
        .map(|(label, says)| format!("{label}: {says}"))
        .collect();
    Some(format!("{}\n{}", words.title, facts.join("\n")))
}

#[test]
fn of_a_changed_file_only_the_name_and_the_lines_are_told() {
    let path = "/home/dina/shop/orders.txt";
    let one = "Mia wants to change a file\nFile: orders.txt, 1 line";
    let edit = json!({ "file_path": path, "old_string": "a\nb\nc", "new_string": "a\nB\nc" });
    let own = |tool: &str, raw: &Value| told(tool, None, "edit", json!({ "rawInput": raw }));
    assert_eq!(own("Edit", &edit).unwrap(), one);

    let mut everywhere = edit;
    everywhere["replace_all"] = json!(true);
    let no_count = "Mia wants to change a file\nFile: orders.txt";
    assert_eq!(own("Edit", &everywhere).unwrap(), no_count);

    let write = json!({ "file_path": path, "content": "20 kg\n10 bags\n" });
    let new = "Mia wants to write a file\nFile: orders.txt, 2 lines";
    assert_eq!(own("Write", &write).unwrap(), new);
    // An app does the same.
    let by_app = json!({ "rawInput": { "path": path, "content": "20 kg\n10 bags\n" } });
    let of_app = told("mcp__files__write_file", Some("files"), "other", by_app);
    assert_eq!(of_app.unwrap(), new);
    let edits = json!([
        { "oldText": "a", "newText": "b" }, { "oldText": "c", "newText": "d\ne" }
    ]);
    let by_app = json!({ "rawInput": { "path": path, "edits": edits } });
    let of_app = told("mcp__files__edit_file", Some("files"), "other", by_app);
    let three = "Mia wants to change a file\nFile: orders.txt, 3 lines";
    assert_eq!(of_app.unwrap(), three);
}

#[test]
fn what_an_ai_shows_beside_its_call_is_told_in_the_same_way() {
    let diff = |path: &str, old: Value, new: &str| json!({ "type": "diff", "path": path, "oldText": old, "newText": new });
    let content = json!([
        diff("shop/orders.txt", json!("a"), "b"),
        diff("shop/orders.txt", json!("c"), "d"),
        diff("C:\\shop\\bags.txt", Value::Null, "ten\ntwelve"),
        { "type": "content", "content": { "type": "text", "text": "Why" } }
    ]);
    let call = json!({ "content": content, "rawInput": { "patch": "+b" } });
    let two = "Mia wants to change 2 files\nFile: orders.txt, 2 lines\nFile: bags.txt, 2 lines";
    assert_eq!(told("", None, "edit", call).unwrap(), two);
    // It says that it changes a file, and not which.
    let bare = "Mia wants to change a file\n";
    assert_eq!(told("", None, "edit", json!({})).unwrap(), bare);
}

#[test]
fn everything_else_is_told_with_its_own_words() {
    let raw = |raw: Value| json!({ "rawInput": raw });
    let read = raw(json!({ "file_path": "/home/dina/orders.txt" }));
    assert_eq!(told("Read", None, "read", read), None);
    let command = raw(json!({ "command": "ls" }));
    assert_eq!(told("Bash", None, "execute", command), None);
    let mail = raw(json!({ "to": "Budi", "content": "Hello", "file": "orders.pdf" }));
    let sent = told("mcp__gmail__send_email", Some("gmail"), "other", mail);
    assert_eq!(sent, None);
    let note = raw(json!({ "title": "Beans", "content": "20 kg" }));
    let made = told("mcp__notes__create_note", Some("notes"), "other", note);
    assert_eq!(made, None);
}
