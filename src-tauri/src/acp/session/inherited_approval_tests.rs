use serde_json::json;

use super::*;
use crate::acp::manager::ChildOrigin;
use crate::acp::session::ToolAllowlist;

fn run(state: &mut DriverState, session: &str, root: &str, parent: &str) {
    let origin = ChildOrigin {
        root_session_id: root.to_string(),
        parent_session_id: parent.to_string(),
        parent_dispatch_id: (root != parent).then(|| format!("termul-subagent:{parent}")),
        dispatch_id: format!("termul-subagent:{session}"),
        depth: 1,
        auto_approve: false,
        work: Default::default(),
    };
    state.seed_child_route(&origin, session);
}

fn approves(state: &DriverState, session: &str, call: Value) -> bool {
    let call = serde_json::from_value(call).unwrap();
    let options: Vec<PermissionOption> =
        serde_json::from_value(json!([{ "optionId": "y", "name": "Y", "kind": "allow_once" }]))
            .unwrap();
    state.auto_approval(session, &call, &options).is_some()
}

fn seen(state: &mut DriverState, session: &str, update: Value) {
    state.note_child_call_kind(session, update.as_object().unwrap());
}

#[test]
fn the_nearest_ancestor_with_a_policy_decides() {
    let mut state = DriverState::new();
    run(&mut state, "run", "chat", "chat");
    state.register_subagent("run", "a");
    state.register_subagent("a", "b");
    assert_eq!(state.approval_owner("b"), None);
    state.auto_approve("run".into());
    assert_eq!(state.approval_owner("run"), Some("run"));
    assert_eq!(state.approval_owner("b"), Some("run"));
    state.auto_approve("a".into());
    assert_eq!(state.approval_owner("b"), Some("a"));
}

#[test]
fn the_walk_stops_at_a_run_and_at_another_policy() {
    let mut state = DriverState::new();
    run(&mut state, "outer", "chat", "chat");
    run(&mut state, "inner", "chat", "outer");
    state.register_subagent("inner", "kid");
    state.auto_approve("outer".into());
    state.auto_approve("chat".into());
    assert_eq!(state.approval_owner("inner"), None);
    assert_eq!(state.approval_owner("kid"), None);
    assert_eq!(state.approval_owner("stranger"), None);

    state.register_subagent("outer", "a");
    state.register_subagent("a", "b");
    state.set_tool_allowlist("a".into(), ToolAllowlist::new([ToolKind::Read]));
    assert_eq!(state.approval_owner("b"), None);
}

#[test]
fn an_inherited_answer_reads_the_kind_of_the_askers_own_call() {
    let mut state = DriverState::new();
    run(&mut state, "run", "chat", "chat");
    state.auto_approve("run".into());
    state.register_subagent("run", "kid");
    let sparse = json!({ "toolCallId": "t" });
    seen(
        &mut state,
        "run",
        json!({ "sessionUpdate": "tool_call", "toolCallId": "t", "kind": "edit" }),
    );
    assert!(approves(&state, "run", sparse.clone()));
    assert!(
        !approves(&state, "kid", sparse.clone()),
        "the run's call is not the child's"
    );

    seen(
        &mut state,
        "kid",
        json!({ "sessionUpdate": "tool_call", "toolCallId": "t", "kind": "switch_mode" }),
    );
    assert!(!approves(&state, "kid", sparse.clone()));
    seen(
        &mut state,
        "kid",
        json!({ "sessionUpdate": "tool_call_update", "toolCallId": "t", "kind": "execute" }),
    );
    seen(
        &mut state,
        "kid",
        json!({ "sessionUpdate": "tool_call_update", "toolCallId": "t" }),
    );
    assert!(approves(&state, "kid", sparse.clone()));

    state.remove_session_root("chat");
    assert!(state.inherited_calls.0.is_empty());
}
