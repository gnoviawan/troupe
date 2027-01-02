use std::time::Duration;

use serde_json::{json, Value};

use crate::acp::session_trace::SIGNAL;
use crate::acp::vendor::opencode::tests::{init_result, options, Rig};
use crate::acp::vendor::opencode::{Chat, Launch, Role};
use crate::acp::vendor::{note, reply, Out, Side};

fn chat(rig: &Rig) -> &Chat {
    match &rig.adapter.side {
        Side::OpenCode(side) => &side.ctx.chats["ses_1"],
        _ => unreachable!(),
    }
}

fn rig_with(role: Role, init: Value) -> Rig {
    let mut rig = Rig::bare(Launch {
        role,
        ..Launch::default()
    });
    rig.host(
        0,
        "initialize",
        json!({ "protocolVersion": 1, "clientCapabilities": {} }),
    );
    rig.reply(0, init);
    let cwd = rig.cwd();
    rig.host(1, "session/new", json!({ "cwd": cwd, "mcpServers": [] }));
    let mut opened = options("build");
    opened["sessionId"] = json!("ses_1");
    rig.reply(1, opened);
    rig.update(
        json!({ "sessionUpdate": "available_commands_update", "availableCommands": [
        { "name": "review", "description": "" }, { "name": "goal", "description": "" },
        { "name": "mine", "description": "" }, { "name": "compact", "description": "" } ] }),
    );
    rig
}

fn rig(role: Role) -> Rig {
    rig_with(role, init_result("2.7.0"))
}

fn blind() -> Rig {
    let mut init = init_result("2.7.0");
    init["_meta"] = json!({});
    rig_with(Role::Chat, init)
}

fn secs(n: u64) -> Duration {
    Duration::from_secs(n)
}

fn end(rig: &mut Rig, id: u64) -> Out {
    rig.reply(id, json!({ "stopReason": "end_turn", "_meta": {} }))
}

fn say(rig: &mut Rig, words: &str) -> Out {
    rig.update(json!({ "sessionUpdate": "agent_message_chunk", "messageId": "m", "content": { "type": "text", "text": words } }))
}

fn tool(rig: &mut Rig, id: &str) -> Out {
    rig.update(
        json!({ "sessionUpdate": "tool_call", "toolCallId": id, "name": "shell", "title": "sleep 9",
        "kind": "execute", "status": "in_progress", "rawInput": { "command": "sleep 9" } }),
    )
}

fn sent<'a>(out: &'a Out, method: &str) -> &'a Value {
    out.agent
        .iter()
        .find(|f| f["method"] == method)
        .unwrap_or_else(|| panic!("no {method} in {:?}", out.agent))
}

fn answer(rig: &mut Rig, out: &Out, method: &str, result: Value) -> Out {
    let id = sent(out, method)["id"].clone();
    rig.agent(reply(id, result))
}

fn idle(rig: &mut Rig, out: &Out) -> Out {
    answer(
        rig,
        out,
        "_session/steering",
        json!({ "outcome": "promptRequired", "reason": "noRunningTurn" }),
    )
}

fn busy(rig: &mut Rig, out: &Out) -> Out {
    let id = sent(out, "_session/steering")["id"].clone();
    rig.agent(json!({ "jsonrpc": "2.0", "id": id, "error": { "code": -32602,
        "message": "Invalid params: image content has no data or uri", "data": { "field": "prompt" } } }))
}

fn replied(out: &Out, id: u64) -> Option<&Value> {
    out.host
        .iter()
        .find(|f| f["id"] == json!(id))
        .map(|f| &f["result"])
}

fn signals(out: &Out) -> Vec<&Value> {
    out.host
        .iter()
        .filter_map(|f| f["params"]["update"]["_meta"].get(SIGNAL))
        .collect()
}

fn traces(out: &Out) -> Vec<&Value> {
    signals(out)
        .into_iter()
        .filter_map(|s| s.get("trace"))
        .collect()
}

fn ended(out: &Out) -> bool {
    signals(out).iter().any(|s| s["ended"] == json!(true))
}

fn cancel(rig: &mut Rig) -> Out {
    rig.notify("session/cancel", json!({ "sessionId": "ses_1" }))
}

fn child(rig: &mut Rig, status: &str) -> Out {
    rig.agent(note("opencode/session/child_update", json!({ "rootSessionId": "ses_1", "childSessionId": "ses_k",
        "parentSessionId": "ses_1", "depth": 1, "title": "Kid", "type": "status", "status": status })))
}

fn shell(rig: &mut Rig, pid: u32) -> Out {
    tool(rig, "sh");
    rig.update(json!({ "sessionUpdate": "tool_call_update", "toolCallId": "sh", "status": "completed",
        "rawOutput": { "metadata": { "shellID": "sh_1", "status": "running", "truncated": false, "pid": pid } } }))
}

/// A process id nothing uses.
fn dead_pid() -> u32 {
    let mut done = if cfg!(windows) {
        std::process::Command::new("cmd")
            .args(["/C", "exit"])
            .spawn()
            .unwrap()
    } else {
        std::process::Command::new("true").spawn().unwrap()
    };
    done.wait().unwrap();
    done.id()
}

/// A chat whose first turn is over.
fn after_turn(mut rig: Rig) -> Rig {
    rig.prompt(2, "hi");
    say(&mut rig, "hello");
    assert!(replied(&end(&mut rig, 2), 2).is_some());
    rig
}

#[test]
fn a_command_turn_lasts_until_its_work_is_done() {
    let mut rig = rig(Role::Chat);
    rig.prompt(2, "/review main");
    let out = end(&mut rig, 2);
    assert!(replied(&out, 2).is_none(), "the turn stays open");
    assert_eq!(
        sent(&out, "_session/steering")["params"]["prompt"][0]["data"],
        ""
    );
    assert!(chat(&rig).turn);
    busy(&mut rig, &out);
    let out = say(&mut rig, "looks fine");
    assert!(
        traces(&out).is_empty(),
        "command output belongs to the turn"
    );
    assert!(!chat(&rig).working);
    let probe = rig.tick(secs(1));
    let out = idle(&mut rig, &probe);
    assert_eq!(replied(&out, 2).unwrap()["stopReason"], "end_turn");
    assert!(traces(&out).is_empty());
    assert!(!chat(&rig).turn);
}

#[test]
fn output_before_the_reply_counts() {
    let mut rig = rig(Role::Chat);
    rig.prompt(2, "/review");
    say(&mut rig, "early");
    let probe = end(&mut rig, 2);
    let probe = if probe.agent.is_empty() {
        rig.tick(secs(1))
    } else {
        probe
    };
    let out = idle(&mut rig, &probe);
    assert!(replied(&out, 2).is_some());
    assert!(traces(&out).is_empty());
}

#[test]
fn output_during_a_probe_voids_its_idle_answer() {
    let mut rig = rig(Role::Chat);
    rig.prompt(2, "/review");
    let probe = end(&mut rig, 2);
    say(&mut rig, "late");
    assert!(replied(&idle(&mut rig, &probe), 2).is_none());
    let probe = rig.tick(secs(1));
    assert!(replied(&idle(&mut rig, &probe), 2).is_some());
}

fn silent(rig: &mut Rig, words: &str) -> Out {
    rig.prompt(2, words);
    let probe = end(rig, 2);
    let out = idle(rig, &probe);
    assert!(replied(&out, 2).is_none(), "a short wait for output");
    let probe = rig.tick(secs(3));
    idle(rig, &probe)
}

#[test]
fn a_command_with_no_output_is_reported() {
    let mut rig = rig(Role::Chat);
    let out = silent(&mut rig, "/review");
    assert!(replied(&out, 2).is_some());
    assert_eq!(traces(&out)[0]["title"], "/review gave no output");
}

#[test]
fn quiet_commands_are_no_failure() {
    for words in ["/goal pause", "/goal clear", "/goal"] {
        let mut rig = rig(Role::Chat);
        rig.prompt(2, words);
        let out = end(&mut rig, 2);
        assert!(replied(&out, 2).is_some());
        assert!(traces(&out).is_empty());
    }

    let mut rig = self::rig(Role::Chat);
    let out = silent(&mut rig, "/mine");
    assert!(replied(&out, 2).is_some());
    assert!(traces(&out).is_empty());
}

#[test]
fn a_command_that_starts_a_child_ends_its_turn() {
    let mut rig = rig(Role::Chat);
    rig.prompt(2, "/review");
    let probe = end(&mut rig, 2);
    child(&mut rig, "created");
    let out = idle(&mut rig, &probe);
    assert!(replied(&out, 2).is_some());
    assert!(traces(&out).is_empty());
}

#[test]
fn older_opencode_holds_only_while_busy_and_reports_nothing() {
    let mut rig = rig_with(Role::Chat, init_result("2.6.0"));
    rig.prompt(2, "/review");
    let probe = end(&mut rig, 2);
    assert!(replied(&busy(&mut rig, &probe), 2).is_none());
    let probe = rig.tick(secs(2));
    let out = idle(&mut rig, &probe);
    assert!(replied(&out, 2).is_some());
    assert!(traces(&out).is_empty());

    rig.prompt(3, "/review");
    let probe = end(&mut rig, 3);
    let out = idle(&mut rig, &probe);
    assert!(replied(&out, 3).is_some(), "no wait when idle");
    assert!(traces(&out).is_empty());
}

#[test]
fn without_the_probe_quiet_periods_end_the_turn() {
    let mut rig = blind();
    rig.prompt(2, "/review");
    let out = end(&mut rig, 2);
    assert!(out.agent.is_empty() && replied(&out, 2).is_none());
    say(&mut rig, "done");
    assert!(replied(&rig.tick(secs(4)), 2).is_none());
    assert!(replied(&rig.tick(secs(9)), 2).is_some());
}

#[test]
fn an_unknown_probe_answer_falls_back_to_quiet_periods() {
    let mut rig = rig(Role::Chat);
    rig.prompt(2, "/review");
    let probe = end(&mut rig, 2);
    let out = answer(
        &mut rig,
        &probe,
        "_session/steering",
        json!({ "outcome": "injected" }),
    );
    assert!(replied(&out, 2).is_none());
    let out = rig.tick(secs(30));
    assert!(out.agent.is_empty());
    assert!(replied(&out, 2).is_some());
}

#[test]
fn a_failed_or_in_turn_command_is_not_held() {
    let mut rig = rig(Role::Chat);
    rig.prompt(2, "/review");
    let out = rig
        .agent(json!({ "jsonrpc": "2.0", "id": 2, "error": { "code": -32603, "message": "no" } }));
    assert!(out.host.iter().any(|f| f["id"] == 2));
    rig.prompt(3, "/review");
    let out = rig.reply(
        3,
        json!({ "stopReason": "end_turn", "usage": { "totalTokens": 5 } }),
    );
    assert!(replied(&out, 3).is_some());
    rig.prompt(4, "/compact");
    assert!(replied(&end(&mut rig, 4), 4).is_some());
}

#[test]
fn work_outside_a_turn_is_marked_and_ended() {
    let mut rig = after_turn(rig(Role::Chat));
    let out = say(&mut rig, "follow-up");
    assert!(chat(&rig).working);
    let id = traces(&out)[0]["toolCallId"].as_str().unwrap();
    assert!(id.starts_with("troupe-trace:info:followup-"), "{id}");
    assert_eq!(
        out.host.last().unwrap()["params"]["update"]["sessionUpdate"],
        "agent_message_chunk"
    );
    assert_eq!(say(&mut rig, " more").host.len(), 1);
    let probe = rig.tick(secs(1));
    let out = idle(&mut rig, &probe);
    assert!(ended(&out));
    assert!(!chat(&rig).working);
}

#[test]
fn a_long_silence_keeps_the_driver_informed() {
    let mut rig = after_turn(rig(Role::Chat));
    rig.update(json!({ "sessionUpdate": "session_info_update", "_meta": { "opencode/retry": { "attempt": 2 } } }));
    assert!(chat(&rig).working);
    let probe = rig.tick(secs(11));
    assert_eq!(signals(&probe)[0]["opencode"]["kind"], "turns.working");
}

#[test]
fn the_end_of_a_child_shows_the_follow_up_early() {
    let mut rig = rig(Role::Chat);
    rig.prompt(2, "go");
    child(&mut rig, "created");
    assert!(
        replied(&end(&mut rig, 2), 2).is_some(),
        "a chat does not wait"
    );
    child(&mut rig, "completed");
    assert!(!chat(&rig).working);
    let probe = rig.tick(secs(1));
    busy(&mut rig, &probe);
    assert!(chat(&rig).working);
}

#[test]
fn stop_outside_a_turn_closes_and_resumes() {
    let mut rig = after_turn(rig(Role::Chat));
    tool(&mut rig, "t1");
    let out = cancel(&mut rig);
    assert!(out.agent.iter().all(|f| f["method"] != "session/cancel"));
    let settled = out
        .host
        .iter()
        .find(|f| f["params"]["update"]["toolCallId"] == "t1")
        .unwrap();
    assert_eq!(settled["params"]["update"]["status"], "failed");
    assert!(!chat(&rig).working);
    assert!(say(&mut rig, "stray").host.is_empty());

    assert!(rig.prompt(5, "next").agent.is_empty(), "held until resumed");
    let out = answer(&mut rig, &out, "session/close", json!({}));
    let resume = &sent(&out, "session/resume")["params"];
    assert_eq!(resume["sessionId"], "ses_1");
    assert_eq!(resume["cwd"], rig.cwd());
    assert!(resume["mcpServers"].is_array());
    let out = answer(&mut rig, &out, "session/resume", options("build"));
    assert_eq!(sent(&out, "session/prompt")["id"], 5);
    say(&mut rig, "ok");
    assert!(replied(&end(&mut rig, 5), 5).is_some());
}

#[test]
fn stop_in_a_held_command_turn_cancels_it() {
    let mut rig = rig(Role::Chat);
    rig.prompt(2, "/review");
    let probe = end(&mut rig, 2);
    busy(&mut rig, &probe);
    let out = cancel(&mut rig);
    let out = answer(&mut rig, &out, "session/close", json!({}));
    let out = answer(&mut rig, &out, "session/resume", options("build"));
    assert_eq!(replied(&out, 2).unwrap()["stopReason"], "cancelled");
    assert!(!chat(&rig).turn);
}

#[test]
fn a_slow_stop_still_answers_the_turn_in_time() {
    let mut rig = rig(Role::Chat);
    rig.prompt(2, "/review");
    end(&mut rig, 2);
    cancel(&mut rig);
    assert_eq!(
        replied(&rig.tick(secs(4)), 2).unwrap()["stopReason"],
        "cancelled"
    );
    rig.prompt(3, "next");
    assert_eq!(
        replied(&cancel(&mut rig), 3).unwrap()["stopReason"],
        "cancelled"
    );
}

#[test]
fn a_failed_resume_is_tried_again_then_reported() {
    let mut rig = after_turn(rig(Role::Chat));
    say(&mut rig, "x");
    let out = cancel(&mut rig);
    let mut out = answer(&mut rig, &out, "session/close", json!({}));
    for _ in 0..2 {
        let id = sent(&out, "session/resume")["id"].clone();
        out = rig.agent(
            json!({ "jsonrpc": "2.0", "id": id, "error": { "code": -32603, "message": "no" } }),
        );
    }
    assert_eq!(traces(&out).len(), 1);
}

#[test]
fn stop_never_closes_a_session_without_a_prompt() {
    let mut rig = rig(Role::Chat);
    let out = cancel(&mut rig);
    assert_eq!(out.agent[0]["method"], "session/cancel");
    rig.prompt(2, "hi");
    assert_eq!(cancel(&mut rig).agent[0]["method"], "session/cancel");
    let out = rig.reply(2, json!({ "stopReason": "cancelled" }));
    assert!(replied(&out, 2).is_some());
    assert_eq!(
        cancel(&mut rig).agent[0]["method"],
        "session/cancel",
        "nothing runs"
    );
}

#[test]
fn a_stop_that_raced_the_command_reply_still_stops() {
    let mut rig = rig(Role::Chat);
    rig.prompt(2, "/review");
    cancel(&mut rig);
    let out = end(&mut rig, 2);
    sent(&out, "session/close");
}

#[test]
fn background_shells_are_tracked_until_their_process_ends() {
    let mut rig = rig(Role::Chat);
    rig.prompt(2, "go");
    let out = shell(&mut rig, std::process::id());
    assert_eq!(
        out.host[0]["params"]["update"]["_meta"]["terminal_info"]["terminal_id"],
        "sh_1"
    );
    assert_eq!(chat(&rig).shells, 1);
    end(&mut rig, 2);
    rig.tick(secs(2));
    assert_eq!(chat(&rig).shells, 1);

    let mut rig = self::rig(Role::Chat);
    rig.prompt(2, "go");
    shell(&mut rig, dead_pid());
    end(&mut rig, 2);
    let out = rig.tick(secs(2));
    assert_eq!(chat(&rig).shells, 0);
    assert_eq!(
        out.host[0]["params"]["update"]["_meta"]["terminal_exit"]["terminal_id"],
        "sh_1"
    );
}

#[test]
fn child_shells_and_replayed_shells_are_not_tracked() {
    let mut rig = rig(Role::Chat);
    rig.prompt(2, "go");
    child(&mut rig, "created");
    rig.agent(note("opencode/session/child_update", json!({ "rootSessionId": "ses_1", "childSessionId": "ses_k",
        "parentSessionId": "ses_1", "depth": 1, "type": "update", "update": { "sessionUpdate": "tool_call_update",
        "toolCallId": "ses_k:s", "status": "completed",
        "rawOutput": { "metadata": { "shellID": "sh_2", "status": "running", "pid": std::process::id() } } } })));
    assert_eq!(chat(&rig).shells, 0);
    end(&mut rig, 2);
    let cwd = rig.cwd();
    rig.host(
        3,
        "session/load",
        json!({ "sessionId": "ses_1", "cwd": cwd, "mcpServers": [] }),
    );
    shell(&mut rig, std::process::id());
    assert_eq!(chat(&rig).shells, 0);
    assert!(!chat(&rig).working);
}

#[test]
fn a_run_waits_for_children_and_their_follow_up() {
    for role in [Role::Orchestrated, Role::Headless] {
        let mut rig = rig(role);
        rig.prompt(2, "go");
        child(&mut rig, "created");
        say(&mut rig, "launched");
        assert!(replied(&end(&mut rig, 2), 2).is_none());
        assert!(replied(&rig.tick(secs(60)), 2).is_none());
        child(&mut rig, "completed");
        let out = say(&mut rig, "result");
        let words = out.host[0]["params"]["update"]["content"]["text"]
            .as_str()
            .unwrap();
        assert_eq!(
            words,
            if role == Role::Orchestrated {
                "\n\nresult"
            } else {
                "result"
            }
        );
        let probe = rig.tick(secs(1));
        assert_eq!(
            replied(&idle(&mut rig, &probe), 2).unwrap()["stopReason"],
            "end_turn"
        );
    }
}

#[test]
fn a_run_waits_for_shells_within_a_limit() {
    let mut rig = rig(Role::Orchestrated);
    rig.prompt(2, "go");
    shell(&mut rig, std::process::id());
    assert!(replied(&end(&mut rig, 2), 2).is_none());
    assert!(replied(&rig.tick(secs(60)), 2).is_none());
    assert!(replied(&rig.tick(secs(31 * 60)), 2).is_some());
}

#[test]
fn a_run_with_no_background_work_ends_at_once() {
    after_turn(rig(Role::Orchestrated));
}

#[test]
fn stopping_a_held_run_stops_its_children() {
    let mut rig = rig(Role::Orchestrated);
    rig.prompt(2, "go");
    child(&mut rig, "created");
    end(&mut rig, 2);
    let out = cancel(&mut rig);
    let closed: Vec<&Value> = out
        .agent
        .iter()
        .map(|f| &f["params"]["sessionId"])
        .collect();
    assert_eq!(closed, [&json!("ses_k"), &json!("ses_1")]);
    assert_eq!(chat(&rig).children, 0);
}

#[test]
fn a_steer_voids_the_idle_answer_of_a_probe() {
    let mut rig = after_turn(rig(Role::Chat));
    say(&mut rig, "follow-up");
    let probe = rig.tick(secs(1));
    let steer = json!({ "sessionId": "ses_1", "prompt": [{ "type": "text", "text": "more" }] });
    assert_eq!(rig.host(9, "_session/steering", steer).agent.len(), 1);
    assert!(!ended(&idle(&mut rig, &probe)));
    assert!(chat(&rig).working);
}

fn handed(out: &Out) -> bool {
    signals(out)
        .iter()
        .any(|s| s["opencode"]["kind"] == "turns.handover")
}

#[test]
fn a_goal_turn_ends_when_its_work_starts() {
    let mut rig = rig(Role::Chat);
    rig.prompt(2, "/goal ship it");
    let probe = end(&mut rig, 2);
    assert!(replied(&busy(&mut rig, &probe), 2).is_none());
    let out = say(&mut rig, "on it");
    assert!(handed(&out));
    assert_eq!(out.host[1]["id"], 2, "the reply comes before the output");
    assert!(chat(&rig).working && !chat(&rig).turn);
    assert_eq!(say(&mut rig, " more").host.len(), 1, "no divider");
    let probe = rig.tick(secs(1));
    assert!(ended(&idle(&mut rig, &probe)));
}

#[test]
fn a_slow_goal_turn_ends_after_a_short_wait() {
    let mut rig = rig(Role::Chat);
    rig.prompt(2, "/goal resume");
    let probe = end(&mut rig, 2);
    busy(&mut rig, &probe);
    let out = rig.tick(secs(3));
    assert!(replied(&out, 2).is_some() && handed(&out));
    assert!(traces(&out).is_empty());
    assert!(chat(&rig).working);
}

#[test]
fn pausing_a_goal_keeps_watching_its_work() {
    let mut rig = rig(Role::Chat);
    rig.prompt(2, "/goal ship it");
    end(&mut rig, 2);
    tool(&mut rig, "t1");
    rig.prompt(3, "/goal pause");
    let out = end(&mut rig, 3);
    assert!(replied(&out, 3).is_some() && handed(&out));
    assert!(traces(&out).is_empty());

    rig.prompt(4, "/goal resume");
    let out = rig
        .agent(json!({ "jsonrpc": "2.0", "id": 4, "error": { "code": -32603, "message": "no" } }));
    assert!(handed(&out));
    let out = cancel(&mut rig);
    sent(&out, "session/close");
    assert!(out
        .host
        .iter()
        .any(|f| f["params"]["update"]["toolCallId"] == "t1"));
}

#[test]
fn a_run_holds_its_goal_turn_to_the_end() {
    let mut rig = rig(Role::Orchestrated);
    rig.prompt(2, "/goal ship it");
    end(&mut rig, 2);
    assert!(replied(&say(&mut rig, "on it"), 2).is_none());
    assert!(replied(&rig.tick(secs(3)), 2).is_none());
}
