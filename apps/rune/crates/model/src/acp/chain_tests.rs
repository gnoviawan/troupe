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
        session_index: rows(&[("a", None, 1.0), ("b", Some("a"), 2.0), ("z", None, 5.0)]),
        ..State::default()
    };
    let link = |source: &str, target: &str| (source.to_owned(), json!({ "newSessionId": target }));
    state.book.switch.live_sources.insert("n".into(), link("b", "n"));
    state.book.switch.live_sources.insert("m".into(), link("z", "m"));
    assert_eq!(state.conversation_delete_ids("a"), ["a", "b", "n"]);
    assert_eq!(state.conversation_delete_ids("z"), ["z", "m"]);
}
