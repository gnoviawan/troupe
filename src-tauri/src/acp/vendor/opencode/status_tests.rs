use super::*;
use crate::acp::vendor::opencode::tests::Rig;
use crate::acp::vendor::opencode::{fail, Launch};

fn updates(out: &Out) -> Vec<Value> {
    out.host
        .iter()
        .filter_map(|frame| frame.pointer("/params/update").cloned())
        .collect()
}

fn trace(out: &Out) -> Option<Value> {
    updates(out)
        .iter()
        .find_map(|u| u["_meta"][session_trace::SIGNAL].get("trace").cloned())
}

fn told(out: &Out) -> Vec<Value> {
    updates(out)
        .iter()
        .filter_map(|u| u["_meta"][session_trace::SIGNAL].get("opencode").cloned())
        .collect()
}

fn line(out: &Out) -> Option<Value> {
    updates(out)
        .iter()
        .find_map(|u| u["_meta"].get(COMPACTION_META).cloned())
}

fn compaction(id: &str, status: &str) -> Value {
    json!({ "sessionUpdate": "compaction_update", "compactionId": id, "status": status })
}

fn done(id: &str) -> Value {
    let mut update = compaction(id, "completed");
    update["summary"] = json!([{ "type": "text", "text": "## Objective\n- Ship" }]);
    update
}

fn goal() -> Value {
    json!({ "id": "g1", "objective": "Ship it", "status": "active", "rounds": 2,
        "maxRounds": 50, "stalls": 1, "boot": "b", "updatedAt": 5 })
}

fn usage() -> Value {
    json!({ "sessionUpdate": "usage_update", "used": 500, "size": 1000 })
}

#[test]
fn the_adapter_asks_for_standard_compaction_updates() {
    let mut rig = Rig::bare(Launch::default());
    let out = rig.host(
        0,
        "initialize",
        json!({ "protocolVersion": 1, "clientCapabilities": { "session": { "configOptions": {} } } }),
    );
    let caps = &out.agent[0]["params"]["clientCapabilities"]["session"];
    assert_eq!(caps["compaction"], json!({}));
    assert_eq!(caps["configOptions"], json!({}));
}

#[test]
fn a_compaction_shows_live_and_leaves_a_divider_with_its_summary() {
    let mut rig = Rig::new();
    rig.prompt(2, "/compact");
    let out = rig.update(compaction("c1", "in_progress"));
    assert_eq!(
        line(&out),
        Some(json!({ "messageId": "c1", "status": "started", "reason": "manual" }))
    );
    let chunk = json!({ "sessionUpdate": "compaction_summary_chunk", "compactionId": "c1",
        "content": { "type": "text", "text": "## Obj" } });
    assert!(rig.update(chunk).host.is_empty());
    let out = rig.update(done("c1"));
    assert_eq!(line(&out).unwrap()["status"], "completed");
    let row = trace(&out).unwrap();
    assert_eq!(row["toolCallId"], "troupe-trace:compaction:c1");
    assert_eq!(row["title"], "Context compacted");
    assert_eq!(row["content"][0]["content"]["text"], "## Objective\n- Ship");
    assert_eq!(told(&out), [json!({ "kind": "status.compacted" })]);
    assert!(rig.update(done("c1")).host.is_empty(), "told once");
}

#[test]
fn a_failed_compaction_stays_with_its_reason() {
    let mut rig = Rig::new();
    rig.prompt(2, "/compact");
    rig.update(compaction("c1", "in_progress"));
    let mut failed = compaction("c1", "failed");
    failed["summary"] = Value::Null;
    failed["error"] = json!("Nothing to compact yet");
    let out = rig.update(failed);
    assert_eq!(line(&out).unwrap()["status"], "failed");
    let row = trace(&out).unwrap();
    assert_eq!(row["status"], "failed");
    assert_eq!(row["title"], "Compaction failed · Nothing to compact yet");
    assert!(told(&out).is_empty(), "usage stays valid");

    let long = failed_trace("c2", &"word ".repeat(40));
    assert!(long["content"][0]["content"]["text"].is_string());
    assert_eq!(
        failed_trace("c3", "Compaction failed")["title"],
        "Compaction failed"
    );
}

#[test]
fn a_cancelled_compaction_only_clears_the_line() {
    let mut rig = Rig::new();
    rig.prompt(2, "/compact");
    rig.update(compaction("c1", "in_progress"));
    let out = rig.update(compaction("c1", "cancelled"));
    assert_eq!(line(&out).unwrap()["status"], "completed");
    assert!(trace(&out).is_none() && told(&out).is_empty());
}

#[test]
fn usage_from_before_an_automatic_compaction_is_stale() {
    let mut rig = Rig::new();
    rig.prompt(2, "work");
    let out = rig.update(done("c1"));
    assert_eq!(
        trace(&out).unwrap()["title"],
        "Context compacted automatically"
    );
    assert_eq!(updates(&rig.update(usage()))[0]["_meta"][STALE_META], true);

    rig.update(done("c2"));
    rig.update(
        json!({ "sessionUpdate": "agent_message_chunk", "messageId": "m",
        "content": { "type": "text", "text": "after" } }),
    );
    assert_eq!(updates(&rig.update(usage())), [usage()]);
}

#[test]
fn replayed_compactions_leave_only_dividers() {
    let mut rig = Rig::new();
    let cwd = rig.cwd();
    rig.host(
        2,
        "session/load",
        json!({ "sessionId": "ses_1", "cwd": cwd, "mcpServers": [] }),
    );
    let out = rig.update(done("c1"));
    assert_eq!(trace(&out).unwrap()["title"], "Context compacted");
    assert!(line(&out).is_none() && told(&out).is_empty());
    assert!(told(&rig.reply(2, json!({}))).is_empty());
}

#[tokio::test]
async fn a_reopened_chat_with_a_store_has_its_goal_checked() {
    let dir = tempfile::tempdir().unwrap();
    let store = crate::acp::session_persistence::SessionPersistence::open(dir.path().join("s"))
        .await
        .unwrap();
    let mut rig = Rig::with(Launch {
        store: Some(store),
        ..Launch::default()
    });
    let cwd = rig.cwd();
    rig.host(
        2,
        "session/resume",
        json!({ "sessionId": "ses_1", "cwd": cwd }),
    );
    let out = rig.reply(2, json!({}));
    assert_eq!(told(&out), [json!({ "kind": "status.reopened" })]);
}

#[test]
fn older_markers_become_dividers_and_child_markers_do_not() {
    let mut rig = Rig::new();
    rig.prompt(2, "work");
    let old = |status: &str| {
        marker(
            COMPACTION_META,
            json!({ "status": status, "messageId": "c1", "reason": "auto" }),
        )
    };
    let mut child = old("started");
    child["_meta"][CHILD_META] = json!({ "id": "ses_2" });
    assert!(rig.update(child).host.is_empty());
    assert_eq!(line(&rig.update(old("started"))).unwrap()["reason"], "auto");
    assert!(trace(&rig.update(old("completed"))).is_some());

    let stopped = marker(
        COMPACTION_META,
        json!({ "status": "failed", "messageId": "c2", "reason": "manual",
            "error": { "type": "aborted", "message": "Compaction cancelled" } }),
    );
    assert!(trace(&rig.update(stopped)).is_none());
}

#[test]
fn a_status_left_outside_a_turn_does_not_leak_into_the_next() {
    let mut rig = Rig::new();
    let retry = marker(RETRY_META, json!({ "attempt": 2 }));
    assert_eq!(updates(&rig.update(retry.clone())), [retry]);
    rig.update(compaction("c1", "in_progress"));
    let out = rig.prompt(2, "next");
    assert_eq!(updates(&out)[0], marker(RETRY_META, Value::Null));
    assert_eq!(line(&out).unwrap()["status"], "completed");
}

#[test]
fn goals_reach_the_driver() {
    let mut rig = Rig::new();
    let out = rig.update(marker(GOAL_META, goal()));
    assert_eq!(updates(&out).len(), 1);
    assert_eq!(
        told(&out),
        [
            json!({ "kind": "status.goal", "goal": { "id": "g1", "objective": "Ship it",
            "status": "active", "rounds": 2, "maxRounds": 50 } })
        ]
    );
    let out = rig.update(marker(GOAL_META, Value::Null));
    assert_eq!(told(&out), [json!({ "kind": "status.goal", "goal": null })]);
    assert!(rig
        .update(marker(GOAL_META, json!({ "status": "odd" })))
        .host
        .is_empty());

    let mut titled = marker(GOAL_META, goal());
    titled["title"] = json!("Title");
    assert_eq!(updates(&rig.update(titled))[1]["title"], "Title");
}

#[test]
fn a_refused_goal_control_is_reported() {
    let mut rig = Rig::new();
    rig.prompt(2, "/goal clear");
    let mut refused = fail(json!(2), -32603, "Internal error: No goal is set.");
    refused["error"]["data"] = json!({ "service": "command" });
    let out = rig.agent(refused);
    assert_eq!(
        told(&out),
        [json!({ "kind": "status.goalRefused", "refusal": "none" })]
    );
    assert!(out.host.last().unwrap().get("error").is_some());
}

#[test]
fn runs_nobody_watches_pass_untouched() {
    for role in [Role::Headless, Role::Orchestrated] {
        let mut rig = Rig::with(Launch {
            role,
            ..Launch::default()
        });
        let update = marker(GOAL_META, goal());
        assert_eq!(updates(&rig.update(update.clone())), [update]);
    }
}
