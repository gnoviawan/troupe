//! Fixtures follow OpenCode 2.7.0 (`packages/core/src/tool/plugin/subagent.ts`).

use serde_json::json;

use super::*;
use crate::acp::subagents::native::{apply_rfd, new_record, rfd_state};
use crate::acp::subagents::{map_tool_event, SubagentRecords, SubagentSource, SUBAGENT_META_KEY};

fn map(records: &mut SubagentRecords, update: Value) -> Option<Value> {
    let kind = update["sessionUpdate"].as_str().unwrap().to_string();
    let mapped = map_tool_event(records, "ses_1", &kind, update.as_object().unwrap(), 10);
    mapped.stamp.map(|(key, value)| {
        assert_eq!(key, SUBAGENT_META_KEY);
        value
    })
}

fn input() -> Value {
    json!({ "agent": "explore", "description": "Look around", "prompt": "Find the bug", "model": "mock/m1" })
}

fn start(records: &mut SubagentRecords) -> Value {
    let pending = json!({ "sessionUpdate": "tool_call", "toolCallId": "c1", "title": "subagent",
        "kind": "think", "status": "pending", "locations": [], "rawInput": {} });
    assert!(map(records, pending).is_none());
    map(
        records,
        json!({ "sessionUpdate": "tool_call_update", "toolCallId": "c1", "status": "in_progress",
        "kind": "think", "title": "subagent", "locations": [], "rawInput": input() }),
    )
    .unwrap()
}

fn records() -> SubagentRecords {
    let mut records = SubagentRecords::default();
    records.set_agent(AgentFamily::from_agent_name(Some("OpenCode")));
    records
}

#[test]
fn a_v2_launch_keeps_its_role_and_runs_in_the_background() {
    let mut records = records();
    let begun = start(&mut records);
    assert_eq!(begun["source"], "opencode-task");
    assert_eq!(begun["role"], "explore");
    assert_eq!(begun["model"], "mock/m1");
    assert_eq!(begun["prompt"], "Find the bug");
    let done = map(&mut records, json!({ "sessionUpdate": "tool_call_update", "toolCallId": "c1",
        "status": "completed", "rawOutput": { "metadata": { "sessionID": "ses_k", "status": "running", "truncated": false } } }))
    .unwrap();
    assert_eq!(done["background"], true);
    assert_eq!(done["activity"], "running");
}

#[test]
fn a_failed_v2_launch_keeps_its_error() {
    let mut records = records();
    start(&mut records);
    let done = map(
        &mut records,
        json!({ "sessionUpdate": "tool_call_update", "toolCallId": "c1",
        "status": "failed", "kind": "think", "title": "subagent", "rawInput": input(),
        "rawOutput": { "metadata": {}, "error": "Unknown agent: explore" } }),
    )
    .unwrap();
    assert_eq!(
        done["end"],
        json!({ "reason": "failed", "error": "Unknown agent: explore" })
    );
}

#[test]
fn other_agents_keep_the_generic_reading() {
    let begun = start(&mut SubagentRecords::default());
    assert_eq!(begun["source"], "tool-heuristic");
}

#[test]
fn a_native_card_takes_the_facts_of_its_launch() {
    let update = json!({ "sessionUpdate": "subagent_update", "sessionId": "ses_k", "title": "Look around",
        "state": { "state": "running" },
        "_meta": { CHILD_META: { "role": "explore", "prompt": "Find the bug", "model": "mock/m1" } } });
    let update = update.as_object().unwrap();
    let mut record = new_record("ses_1", "ses_k", None, "d", SubagentSource::AcpRfd, 1);
    apply_rfd(&mut record, update, rfd_state(update).unwrap(), true, 1);
    assert_eq!(record.role.as_deref(), Some("explore"));
    assert_eq!(record.prompt.as_deref(), Some("Find the bug"));
    assert_eq!(record.model.as_deref(), Some("mock/m1"));
    assert!(!record.caps.usage);
}
