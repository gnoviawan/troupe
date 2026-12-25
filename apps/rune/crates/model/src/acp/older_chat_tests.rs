//! `noProjectChatKind`'s `older` answer and the copy a read-only older chat shows.

use serde_json::{Value, json};

use super::State;
use super::older_chat::OLDER_READ_ONLY;

fn state(session: Option<Value>, index: Option<Value>) -> State {
    let mut state = State::default();
    if let Some(session) = session {
        let mut record = json!({ "id": "s1", "agentId": "a", "status": "active", "title": null, "activeTurn": false, "openTurnId": null });
        record.as_object_mut().unwrap().extend(session.as_object().cloned().unwrap());
        state.sessions.insert("s1".into(), serde_json::from_value(record).expect("a session"));
    }
    if let Some(index) = index {
        let mut entry = json!({ "id": "s1" });
        entry.as_object_mut().unwrap().extend(index.as_object().cloned().unwrap());
        state.session_index.push(entry.as_object().cloned().unwrap());
    }
    state
}

#[test]
fn a_chat_filed_under_no_project_without_a_quick_kind_is_older() {
    assert!(state(Some(json!({ "projectId": "__unassigned__" })), None).is_older_chat("s1"));
    assert!(state(None, Some(json!({ "projectId": "__unassigned__" }))).is_older_chat("s1"));
}

#[test]
fn a_quick_chat_and_a_project_chat_are_not_older() {
    assert!(!state(Some(json!({ "projectId": "__unassigned__", "kind": "quick" })), None).is_older_chat("s1"));
    assert!(!state(None, Some(json!({ "projectId": "__unassigned__", "kind": "quick" }))).is_older_chat("s1"));
    assert!(!state(None, Some(json!({ "projectId": "__unassigned__", "kind": "crew" }))).is_older_chat("s1"));
    assert!(!state(Some(json!({ "projectId": "p1" })), None).is_older_chat("s1"));
    assert!(!state(None, None).is_older_chat("s1"));
}

#[test]
fn the_live_record_decides_before_the_index_row() {
    // A live quick kind beats an index row without one, and a live project beats the row's.
    let quick_live = state(Some(json!({ "kind": "quick" })), Some(json!({ "projectId": "__unassigned__" })));
    assert!(!quick_live.is_older_chat("s1"));
    let project_live = state(Some(json!({ "projectId": "p1" })), Some(json!({ "projectId": "__unassigned__" })));
    assert!(!project_live.is_older_chat("s1"));
    // An empty live project id falls through to the row's.
    let empty_live = state(Some(json!({ "projectId": "" })), Some(json!({ "projectId": "__unassigned__" })));
    assert!(empty_live.is_older_chat("s1"));
}

#[test]
fn the_placeholder_reads_as_react_has_it() {
    assert_eq!(OLDER_READ_ONLY, "This older chat is read-only");
}
