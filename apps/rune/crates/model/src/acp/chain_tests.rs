//! `conversationDeleteIds` and `projectScopedMembers` (`session-chain.test.ts`).

use serde_json::{Value, json};

use super::State;
use super::chain::project_scoped_members;
use super::types::Object;

fn row(value: Value) -> Object {
    let Value::Object(row) = value else { unreachable!() };
    row
}

/// `(id, continuedFrom, createdAt)` rows of project `p`.
fn rows(edges: &[(&str, Option<&str>, f64)]) -> Vec<Object> {
    edges
        .iter()
        .map(|(id, from, at)| {
            let mut entry = row(json!({ "id": id, "projectId": "p", "createdAt": at }));
            if let Some(from) = from {
                entry.insert("continuedFrom".into(), json!(from));
            }
            entry
        })
        .collect()
}

#[test]
fn any_member_names_the_whole_chain_oldest_first() {
    let index = rows(&[("a", None, 1.0), ("b", Some("a"), 2.0), ("c", Some("b"), 3.0), ("x", None, 4.0)]);
    for id in ["a", "b", "c"] {
        assert_eq!(project_scoped_members(&index, id), ["a", "b", "c"], "from {id}");
    }
    assert_eq!(project_scoped_members(&index, "x"), ["x"]);
    assert_eq!(project_scoped_members(&index, "gone"), ["gone"]);
}

#[test]
fn an_edge_into_another_project_or_a_discovered_session_is_not_followed() {
    let mut index = rows(&[("a", None, 1.0), ("b", Some("a"), 2.0), ("c", Some("b"), 3.0)]);
    index[1].insert("projectId".into(), json!("other"));
    assert_eq!(project_scoped_members(&index, "a"), ["a"]);
    assert_eq!(project_scoped_members(&index, "c"), ["c"]);
    let mut index = rows(&[("a", None, 1.0), ("b", Some("a"), 2.0)]);
    index[0].insert("discovered".into(), json!(true));
    assert_eq!(project_scoped_members(&index, "b"), ["b"]);
}

#[test]
fn a_forks_losing_branch_never_claims_the_shared_source() {
    // `b` and `c` both continue `a`; `c`, created last, wins.
    let index = rows(&[("a", None, 1.0), ("b", Some("a"), 2.0), ("c", Some("a"), 3.0)]);
    assert_eq!(project_scoped_members(&index, "b"), ["b"]);
    assert_eq!(project_scoped_members(&index, "c"), ["a", "c"]);
    assert_eq!(project_scoped_members(&index, "a"), ["a", "c"]);
    // A tie on `createdAt` goes to the larger id.
    let index = rows(&[("a", None, 1.0), ("b", Some("a"), 2.0), ("c", Some("a"), 2.0)]);
    assert_eq!(project_scoped_members(&index, "a"), ["a", "c"]);
}

#[test]
fn a_cycle_keeps_each_member_on_its_own() {
    let index = rows(&[("a", Some("b"), 1.0), ("b", Some("a"), 2.0)]);
    assert_eq!(project_scoped_members(&index, "a"), ["a"]);
    assert_eq!(project_scoped_members(&index, "b"), ["b"]);
}

#[test]
fn a_live_switch_target_whose_edge_has_not_landed_is_deleted_too() {
    let mut state = State {
        session_index: rows(&[("a", None, 1.0), ("b", Some("a"), 2.0), ("z", None, 5.0)]).into(),
        ..State::default()
    };
    let link = |source: &str, target: &str| (source.to_owned(), json!({ "newSessionId": target }));
    state.book.switch.live_sources.insert("n".into(), link("b", "n"));
    state.book.switch.live_sources.insert("m".into(), link("z", "m"));
    assert_eq!(state.conversation_delete_ids("a"), ["a", "b", "n"]);
    assert_eq!(state.conversation_delete_ids("z"), ["z", "m"]);
    // A second hop out of the first target, keyed before it: `n` -> `c`.
    state.book.switch.live_sources.insert("c".into(), link("n", "c"));
    assert_eq!(state.conversation_delete_ids("a"), ["a", "b", "n", "c"]);
}

#[test]
fn a_listed_chat_maps_like_from_persisted_session_summary() {
    let row = json!({
        "sessionId": "b", "runtimeAgentId": "agent-1", "stableAgentNamespace": "config:claude",
        "title": null, "projectId": "p", "createdAt": 2.0, "lastActivityAt": 3.0,
        "discovered": false, "continuedFrom": "a", "kind": "quick"
    });
    let entry = super::chain::index_entry_from_summary(&row).expect("an entry");
    assert_eq!(
        Value::Object(entry),
        json!({
            "id": "b", "sessionId": "b", "runtimeAgentId": "agent-1", "stableAgentNamespace": "config:claude",
            "agentId": "agent-1", "agentConfigId": "claude", "title": "Untitled Chat",
            "projectId": "p", "createdAt": 2.0, "lastActivityAt": 3.0, "discovered": false,
            "continuedFrom": "a", "kind": "quick"
        })
    );
    // The host's other fields stay (`agents` feeds the rail's agent stack); a project kind goes.
    let row = json!({ "sessionId": "d", "agents": ["claude", "codex"], "kind": "project", "messageCount": 4 });
    let entry = super::chain::index_entry_from_summary(&row).expect("an entry");
    assert_eq!(entry["agents"], json!(["claude", "codex"]));
    assert_eq!(entry["messageCount"], json!(4));
    assert!(!entry.contains_key("kind"));
    let row = json!({ "sessionId": "m", "kind": "crew", "messageCount": 4 });
    let entry = super::chain::index_entry_from_summary(&row).expect("an entry");
    assert_eq!((&entry["kind"], &entry["projectId"]), (&json!("crew"), &json!("")));
    // No `discovered` flag: an empty log reads as discovered.
    let bare = json!({ "sessionId": "c", "messageCount": 0, "toolCount": 0, "lastSeq": 0 });
    let entry = super::chain::index_entry_from_summary(&bare).expect("an entry");
    assert_eq!(entry["discovered"], json!(true));
    assert_eq!(entry["agentId"], json!(""));
    assert_eq!(entry["projectId"], json!(""));
    assert!(super::chain::index_entry_from_summary(&json!({ "title": "x" })).is_none());
}

#[test]
fn listed_rows_fill_the_index_so_an_unopened_chain_is_deleted_whole() {
    // `b` was opened here: its row has no edge. `a` was never opened.
    let mut state = State {
        session_index: vec![row(json!({ "id": "b", "projectId": "p", "agentConfigId": "claude" }))].into(),
        ..State::default()
    };
    assert_eq!(state.conversation_delete_ids("b"), ["b"]);
    let listed = [
        json!({ "sessionId": "a", "runtimeAgentId": "agent-1", "projectId": "p", "createdAt": 1.0, "discovered": false }),
        json!({ "sessionId": "b", "runtimeAgentId": "agent-1", "projectId": "p", "createdAt": 2.0, "discovered": false, "continuedFrom": "a", "stableAgentNamespace": "config:codex" }),
    ];
    let rows: Vec<Object> = listed.iter().filter_map(super::chain::index_entry_from_summary).collect();
    state.adopt_listed_index(&rows);
    assert_eq!(state.conversation_delete_ids("b"), ["a", "b"]);
    let b = state.session_index.iter().find(|e| e["id"] == json!("b")).expect("b");
    assert_eq!(b["agentConfigId"], json!("claude"), "a field the row has is kept");
    assert_eq!(b["agentId"], json!("agent-1"), "a field it lacks is filled");
    // Adopting twice adds nothing.
    state.adopt_listed_index(&rows);
    assert_eq!(state.session_index.len(), 2);
}

/// A chat's notes are looked up by its conversation. A quick chat has no project, which the host and this window write differently.
#[test]
fn a_conversation_is_found_in_the_index_the_hosts_list_and_a_live_switch() {
    let mut state = State {
        session_index: vec![
            row(json!({ "id": "b", "projectId": "" })),
            row(json!({ "id": "q", "projectId": "p" })),
            row(json!({ "id": "z", "projectId": "", "continuedFrom": "y" })),
        ]
        .into(),
        ..State::default()
    };
    let listed = [
        row(json!({ "id": "a", "projectId": "__unassigned__", "createdAt": 1.0 })),
        row(json!({ "id": "b", "projectId": "__unassigned__", "createdAt": 2.0, "continuedFrom": "a" })),
        row(json!({ "id": "y", "projectId": "__unassigned__", "createdAt": 1.0 })),
        row(json!({ "id": "r", "projectId": "other", "createdAt": 3.0, "continuedFrom": "q" })),
    ];
    assert_eq!(state.conversation_member_ids("b", &[]), ["b"]);
    assert_eq!(state.conversation_member_ids("b", &listed), ["a", "b"]);
    assert_eq!(state.conversation_member_ids("z", &listed), ["y", "z"], "the host doesn't list the new chat yet");
    assert_eq!(state.conversation_member_ids("q", &listed), ["q"], "a chat of another project is not part of it");
    assert_eq!(state.conversation_member_ids("unknown", &listed), ["unknown"]);
    state.book.switch.live_sources.insert("c".into(), ("b".into(), json!({})));
    for id in ["a", "b", "c"] {
        assert_eq!(state.conversation_member_ids(id, &listed), ["a", "b", "c"], "from {id}");
    }
    // Switched again before the host lists any of the new chats.
    state.book.switch.live_sources.insert("bb".into(), ("c".into(), json!({})));
    assert_eq!(state.conversation_member_ids("bb", &listed), ["a", "b", "c", "bb"]);
}
