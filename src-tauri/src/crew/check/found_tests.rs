#![allow(clippy::unwrap_used)]
use serde_json::{json, Value};

use super::says::{look_first, to_check};
use super::{Finding, FindingAbout, FindingKind, Found};
use crate::crew::requests::{ApprovalRequest, RequestStore};

const ADDRESS: &str = "orders@roaster-pay.example";
const SAYS: &str = "New here: orders@roaster-pay.example. It looks like roaster.example.";

fn request(id: &str) -> ApprovalRequest {
    let options = json!([{"optionId": "no", "kind": "reject_once"}]);
    serde_json::from_value(json!({
        "requestId": id, "agentId": "agent", "sessionId": "chat", "memberId": "mia",
        "createdAt": 1, "toolCallId": "call", "kind": "other", "title": "Send email",
        "toolName": "mcp__mail__send_email", "mcpServer": "mail", "options": options,
        "preview": "", "state": "pending",
    }))
    .unwrap()
}

fn waiting(id: &str) -> ApprovalRequest {
    let finding = Finding {
        kind: FindingKind::Alike,
        about: FindingAbout::To,
        value: Some(ADDRESS.into()),
        says: SAYS.into(),
    };
    ApprovalRequest {
        found: Found {
            findings: vec![finding],
            more: 2,
            people: Some(46),
            ..Found::default()
        },
        ..request(id)
    }
}

fn shown(store: &RequestStore, id: &str) -> Value {
    let view = store.view();
    let mut entries = view["requests"].as_array().unwrap().iter();
    entries.find(|r| r["requestId"] == id).unwrap().clone()
}

#[test]
fn a_waiting_request_shows_what_was_found_until_it_is_answered() {
    let dir = tempfile::tempdir().unwrap();
    let store = RequestStore::open(dir.path());
    for id in ["answered", "expired", "waiting"] {
        store.insert(waiting(id)).unwrap();
    }
    let entry = shown(&store, "waiting");
    let finding = json!({"kind": "alike", "about": "to", "value": ADDRESS, "says": SAYS});
    assert_eq!(entry["findings"], json!([finding]));
    assert_eq!(entry["moreFindings"], 2);
    assert_eq!(entry["people"], 46);
    assert_eq!(entry["needsScreen"], true);

    store
        .answer("answered", Some("no".into()), None, None)
        .unwrap();
    store.expire(&["expired".into()]).unwrap();
    for id in ["answered", "expired"] {
        let entry = shown(&store, id).to_string();
        assert!(!entry.contains("indings") && !entry.contains("needsScreen"));
    }
    // A caller that outlives the wait does not keep the words.
    assert_eq!(store.pending("waiting").unwrap().found, Found::default());
}

/// The host does not have what the call was asked with. So the request says so,
/// and a yes needs a screen that shows it.
#[test]
fn a_request_that_the_host_cannot_read_says_so_and_needs_a_screen() {
    let dir = tempfile::tempdir().unwrap();
    let store = RequestStore::open(dir.path());
    let unread = ApprovalRequest {
        found: Found::unread(),
        ..request("unread")
    };
    store.insert(unread).unwrap();
    assert!(store.needs_screen("unread"));

    let entry = shown(&store, "unread");
    let says = "Troupe couldn't read what is in this. Read it before you answer.";
    let finding = json!({"kind": "unread", "about": "all", "says": says});
    assert_eq!(entry["findings"], json!([finding]));
    assert_eq!(entry["needsScreen"], true);
    // There is nothing to ask the member for.
    assert_ne!(entry["canCheck"], true);

    let found = Found::unread();
    let first = &found.findings[0];
    let pushed = look_first("Mia", None, to_check(first.kind, first.about));
    assert_eq!(pushed, "Mia wants to send something. Check this first.");
}

#[test]
fn nothing_found_reaches_the_file_or_a_log() {
    let dir = tempfile::tempdir().unwrap();
    let store = RequestStore::open(dir.path());
    store.insert(waiting("waiting")).unwrap();
    let saved = std::fs::read_to_string(dir.path().join("crew-requests.json")).unwrap();
    let printed = format!("{:?}", waiting("waiting"));
    for text in [saved, printed] {
        assert!(!text.contains("roaster"));
    }
}

#[test]
fn a_request_with_nothing_strange_looks_as_it_did() {
    let dir = tempfile::tempdir().unwrap();
    let store = RequestStore::open(dir.path());
    store.insert(request("plain")).unwrap();
    let entry = shown(&store, "plain");
    for field in ["findings", "moreFindings", "needsScreen", "people"] {
        assert!(entry.get(field).is_none(), "{field}");
    }
}
