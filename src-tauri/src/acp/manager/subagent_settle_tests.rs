//! #2205: a settled subagent closes the tool calls it left open, and a dead
//! agent's teardown ends the subagent work it still showed active.

use parking_lot::Mutex;
use serde_json::{json, Value};

use super::native_subagents::{route_session_update, SessionRoute};
use super::subagent_settle::{native_work_ends, settle_child_turn_calls};
use super::*;

const ROOT: &str = "sess-root";
const CHILD: &str = "sess-child";
const DISPATCH: &str = "termul-subagent:sess-child";

fn update(session_id: &str, update: Value) -> Value {
    json!({ "sessionId": session_id, "update": update })
}

fn route(state: &Mutex<DriverState>, raw: Value, now: u64) -> Vec<Value> {
    match route_session_update(state, &raw, now) {
        SessionRoute::Claimed(values) => values,
        SessionRoute::PassThrough => panic!("expected the update to be claimed"),
    }
}

fn spawn_child(state: &Mutex<DriverState>) {
    route(
        state,
        update(
            ROOT,
            json!({
                "sessionUpdate": "subagent_spawned",
                "subagentSessionId": CHILD,
                "name": "Explore repo",
                "task": "Read every file under src/",
                "capabilities": {},
            }),
        ),
        1,
    );
}

fn child_call(state: &Mutex<DriverState>, kind: &str, id: &str, status: Option<&str>) {
    let mut call = json!({ "sessionUpdate": kind, "toolCallId": id, "title": "bash" });
    if let Some(status) = status {
        call["status"] = json!(status);
    }
    route(state, update(CHILD, call), 2);
}

fn closed(id: &str, status: &str) -> Value {
    json!({
        "sessionId": ROOT,
        "update": {
            "sessionUpdate": "tool_call_update",
            "toolCallId": id,
            "status": status,
            "_meta": { "claudeCode": { "parentToolUseId": DISPATCH } },
        },
    })
}

#[test]
fn a_failed_child_closes_its_open_calls_as_failed() {
    let state = Mutex::new(DriverState::new());
    spawn_child(&state);
    child_call(&state, "tool_call", "call-watch", Some("in_progress"));
    child_call(&state, "tool_call", "call-pending", None);
    child_call(&state, "tool_call", "call-done", Some("in_progress"));
    child_call(&state, "tool_call_update", "call-done", Some("completed"));

    let end = route(
        &state,
        update(
            ROOT,
            json!({
                "sessionUpdate": "subagent_state_update",
                "subagentSessionId": CHILD,
                "state": "failed",
            }),
        ),
        3,
    );
    assert_eq!(end.len(), 3);
    assert_eq!(end[0]["update"]["toolCallId"], DISPATCH);
    assert_eq!(end[0]["update"]["status"], "failed");
    assert_eq!(
        end[1..],
        [
            closed("call-watch", "failed"),
            closed("call-pending", "failed")
        ]
    );

    let again = route(
        &state,
        update(
            ROOT,
            json!({
                "sessionUpdate": "subagent_state_update",
                "subagentSessionId": CHILD,
                "state": "failed",
            }),
        ),
        4,
    );
    assert_eq!(again, Vec::<Value>::new(), "a repeated end closes nothing");
}

#[test]
fn an_orchestrated_child_turn_end_closes_its_open_calls() {
    use agent_client_protocol::schema::v1::StopReason;
    let state = Mutex::new(DriverState::new());
    let origin = ChildOrigin {
        root_session_id: ROOT.to_string(),
        parent_session_id: ROOT.to_string(),
        parent_dispatch_id: None,
        dispatch_id: DISPATCH.to_string(),
        depth: 1,
        auto_approve: false,
        work: Default::default(),
    };
    state.lock().seed_child_route(&origin, CHILD);
    child_call(&state, "tool_call", "gh-checks", Some("in_progress"));

    assert_eq!(
        settle_child_turn_calls(&mut state.lock(), ROOT, &Ok(StopReason::EndTurn)),
        Vec::<Value>::new(),
        "a chat session's own turn closes nothing"
    );
    assert_eq!(
        settle_child_turn_calls(&mut state.lock(), CHILD, &Ok(StopReason::EndTurn)),
        vec![closed("gh-checks", "completed")]
    );
    assert_eq!(
        settle_child_turn_calls(&mut state.lock(), CHILD, &Ok(StopReason::EndTurn)),
        Vec::<Value>::new()
    );

    child_call(&state, "tool_call", "gh-retry", Some("pending"));
    assert_eq!(
        settle_child_turn_calls(&mut state.lock(), CHILD, &Ok(StopReason::Cancelled)),
        vec![closed("gh-retry", "failed")]
    );
}

#[test]
fn a_dead_agent_ends_its_running_subagents_and_open_child_calls() {
    let state = Mutex::new(DriverState::new());
    spawn_child(&state);
    child_call(&state, "tool_call", "call-watch", Some("in_progress"));

    let ends = native_work_ends(&mut state.lock(), 50);
    assert_eq!(ends.len(), 2);
    assert_eq!(ends[0]["sessionId"], ROOT);
    assert_eq!(ends[0]["update"]["toolCallId"], DISPATCH);
    assert_eq!(ends[0]["update"]["status"], "failed");
    let record = &ends[0]["update"]["_meta"]["termul/subagent"];
    assert_eq!(record["activity"], "idle");
    assert_eq!(
        record["end"],
        json!({ "reason": "failed", "error": "the agent process exited before finishing" })
    );
    assert_eq!(record["endedAt"], 50);
    assert_eq!(ends[1], closed("call-watch", "failed"));

    assert_eq!(
        native_work_ends(&mut state.lock(), 60),
        Vec::<Value>::new(),
        "a second teardown pass writes nothing"
    );
}
