use serde_json::{Value, json};

use super::asking::AskingChild;
use super::{Env, Event, State, step};
use crate::Ids;

struct NoIds;

impl Ids for NoIds {
    fn next_id(&mut self) -> String {
        unreachable!("these steps draw no ids")
    }
}

fn apply(state: &mut State, event: Value) {
    let event: Event = serde_json::from_value(event).expect("an event");
    let mut ids = NoIds;
    let mut env = Env { now: 1_000.0, ids: &mut ids, server_history: true };
    step(state, event, &mut env);
}

/// An orchestrated dispatch card of `chat-1` whose child is `child-codex`.
fn dispatch(activity: &str, workspace: Option<&str>, seq: u32) -> Value {
    let mut record = json!({
        "id": "sub-1",
        "rootSessionId": "chat-1",
        "dispatchToolCallId": "termul-subagent:sub-1",
        "source": "orchestrated",
        "title": "Fix the router",
        "background": true,
        "caps": { "stop": "session-cancel", "transcript": "live", "liveProgress": true, "usage": false },
        "activity": activity,
        "agent": { "name": "Codex", "agentId": "child-codex", "configId": "codex-cfg" },
    });
    if activity == "idle" {
        record["end"] = json!({ "reason": "completed" });
        record["caps"]["stop"] = Value::Null;
    }
    if let Some(mode) = workspace {
        record["workspace"] = json!({ "mode": mode });
    }
    json!({ "_onToolCall": [{
        "agentId": "agent-1",
        "sessionId": "chat-1",
        "toolCall": {
            "toolCallId": "termul-subagent:sub-1",
            "title": "Fix the router",
            "status": "in_progress",
            "_meta": { "termul/subagent": record },
        },
    }, seq] })
}

fn state() -> State {
    let mut s = State::default();
    let session = json!({ "id": "chat-1", "agentId": "agent-1", "status": "active", "title": null, "activeTurn": false, "openTurnId": null, "lastError": null });
    s.sessions.insert("chat-1".into(), serde_json::from_value(session).expect("a session"));
    s
}

#[test]
fn a_running_childs_request_names_the_child_and_its_worktree() {
    let mut s = state();
    apply(&mut s, dispatch("running", Some("worktree"), 10));
    assert_eq!(
        s.asking_subagent("chat-1", "child-codex"),
        Some(AskingChild {
            name: "Codex".into(),
            agent_id: "child-codex".into(),
            config_id: Some("codex-cfg".into()),
            title: "Fix the router".into(),
            worktree: true,
        })
    );
    apply(&mut s, dispatch("requires_action", Some("shared"), 11));
    let asking = s.asking_subagent("chat-1", "child-codex").expect("a waiting child asks too");
    assert!(!asking.worktree, "a shared workspace is not its worktree");
}

#[test]
fn the_chats_own_agent_or_a_settled_child_is_not_a_sub_agent_asking() {
    let mut s = state();
    assert_eq!(s.asking_subagent("chat-1", "agent-1"), None, "no dispatch: the chat's own agent asks");
    apply(&mut s, dispatch("running", None, 10));
    assert_eq!(s.asking_subagent("chat-1", "agent-1"), None, "another agent id is not the child");
    assert_eq!(s.asking_subagent("chat-2", "child-codex"), None, "another chat's cards don't count");
    apply(&mut s, dispatch("idle", None, 11));
    assert_eq!(s.asking_subagent("chat-1", "child-codex"), None, "a settled child no longer asks");
}

#[test]
fn bidi_and_zero_width_marks_never_reach_the_card() {
    let mut s = state();
    let mut event = dispatch("running", None, 10);
    let record = &mut event["_onToolCall"][0]["toolCall"]["_meta"]["termul/subagent"];
    record["agent"]["name"] = json!("Co\u{202E}xedoc\u{200B}");
    record["title"] = json!("Fix\u{2066} the\u{0007} router");
    apply(&mut s, event);
    let asking = s.asking_subagent("chat-1", "child-codex").expect("the child asks");
    assert_eq!(asking.name, "Coxedoc");
    assert_eq!(asking.title, "Fix the router");
}
