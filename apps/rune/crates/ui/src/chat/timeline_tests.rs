use model::acp::types::{ChatMessage, Object};
use serde_json::json;

use super::timeline::{Activity, Item, ParentTurn, Row, RowKind, rows, turn_text};

fn message(id: &str, role: &str, text: &str, seq: f64, ts: f64) -> ChatMessage {
    serde_json::from_value(json!({
        "id": id, "role": role, "streaming": false, "timestamp": ts, "seq": seq,
        "blocks": [{ "type": "text", "text": text }],
    }))
    .unwrap()
}

fn tool(id: &str, seq: f64, ts: f64, status: &str) -> Object {
    serde_json::from_value(json!({ "toolCallId": id, "title": id, "status": status, "seq": seq, "timestamp": ts })).unwrap()
}

fn keys(rows: &[Row]) -> Vec<&str> {
    rows.iter().map(|r| r.key.as_str()).collect()
}

#[test]
fn a_finished_turn_folds_its_work_and_keeps_the_last_reply_outside() {
    let messages = [
        message("u1", "user", "How?", 1.0, 1_000.0),
        message("t1", "thought", "Read the router.", 2.0, 2_000.0),
        message("t2", "thought", " Then answer.", 3.0, 2_500.0),
        message("a1", "agent", "Reading first.", 5.0, 4_000.0),
        message("a2", "agent", "## Answer", 7.0, 13_000.0),
    ];
    let tools = [tool("read", 4.0, 3_000.0, "completed"), tool("grep", 6.0, 9_000.0, "completed")];
    let out = rows(&messages, &tools, &[], false);
    assert_eq!(keys(&out), ["u1", "activity:u1", "a2"]);
    assert_eq!(out[0].kind, RowKind::User(0));
    assert_eq!(
        out[1].kind,
        RowKind::Activity(Activity {
            items: vec![Item::Thoughts(vec![1, 2]), Item::Tool(0), Item::Message(3), Item::Tool(1)],
            active: false,
            duration_ms: Some(12_000.0),
            attention: false,
            has_final: true,
            parent_turn: ParentTurn::Ended,
        })
    );
    assert_eq!(out[2].kind, RowKind::Reply { index: 4, tail: true, turn: vec![3, 4] });
}

#[test]
fn a_running_turn_keeps_every_reply_inside_its_activity() {
    let messages = [message("u1", "user", "Go", 1.0, 1_000.0), message("a1", "agent", "Working on it", 3.0, 2_000.0)];
    let tools = [tool("edit", 2.0, 1_500.0, "in_progress")];
    let out = rows(&messages, &tools, &[], true);
    assert_eq!(keys(&out), ["u1", "activity:u1"]);
    let RowKind::Activity(a) = &out[1].kind else { panic!("{:?}", out[1]) };
    assert_eq!((a.active, a.duration_ms, a.has_final), (true, None, false));
    assert_eq!(a.items, [Item::Tool(0), Item::Message(1)]);
    assert!(a.attention, "an unfinished tool call flags the turn");
}

#[test]
fn seqless_history_sorts_before_live_items_and_plan_tools_draw_no_row() {
    let mut old = message("u0", "user", "Earlier", 0.0, 500.0);
    old.seq = None;
    let messages = [message("a1", "agent", "Live reply", 2.0, 100.0), old];
    let mut plan = tool("todo", 1.0, 50.0, "completed");
    plan.insert("planTool".into(), json!(true));
    let out = rows(&messages, &[plan], &[], false);
    assert_eq!(keys(&out), ["u0", "a1"]);
    assert_eq!(out[1].kind, RowKind::Reply { index: 0, tail: true, turn: vec![0] });
}

#[test]
fn an_empty_session_with_a_running_turn_shows_one_working_row() {
    let out = rows(&[], &[], &[], true);
    assert_eq!(keys(&out), ["activity:0"]);
}

#[test]
fn a_switch_marker_is_a_row_of_its_own_between_turns() {
    let messages = [
        message("switch-splice:s1:u1", "user", "Fix it", -6.0, 1_000.0),
        message("switch-splice:s1:a1", "agent", "Done.", -5.0, 2_000.0),
        message("u2", "user", "carry on", 1.0, 5_000.0),
        message("a2", "agent", "On it.", 2.0, 6_000.0),
    ];
    let switches = [json!({ "id": "switch-splice:s1:switch:seq-4", "seq": -4.0, "timestamp": 3_000.0, "fromConfigId": "claude", "toConfigId": "gemini" })];
    let out = rows(&messages, &[], &switches, false);
    assert_eq!(
        keys(&out),
        ["switch-splice:s1:u1", "switch-splice:s1:a1", "switch-splice:s1:switch:seq-4", "u2", "a2"],
        "the old turn ends at the separator and the new one starts after it"
    );
    assert_eq!(out[2].kind, RowKind::Switch(0));
}

#[test]
fn a_line_that_nothing_stands_over_yet_waits_for_what_comes_before_it() {
    let line = |id: &str, seq: f64| json!({ "id": format!("switch-splice:{id}:switch:fabricated:1"), "seq": seq, "newSessionId": "s2", "readsOn": true });
    let switches = [line("s1", -9.0), line("s2", 0.0)];
    let here = message("switch-splice:s2:u2", "user", "Something else", -1.0, 5_000.0);
    let next = message("u3", "user", "And this", 1.0, 6_000.0);
    let out = rows(&[here.clone(), next.clone()], &[], &switches, false);
    assert_eq!(keys(&out), ["switch-splice:s2:u2", "switch-splice:s2:switch:fabricated:1", "u3"]);
    let earlier = message("switch-splice:s1:u1", "user", "Fix it", -10.0, 1_000.0);
    let out = rows(&[earlier, here, next], &[], &switches, false);
    assert_eq!(out[1].kind, RowKind::Switch(0), "it is there once the chat before it is");
}

#[test]
fn the_handoff_card_drops_the_wire_headline_and_preamble() {
    let wire = "# Conversation handoff\n\nYou are taking over a conversation previously handled by Claude. Summary of the prior conversation:\n\nUser: fix it";
    assert_eq!(super::strip_handoff_header(wire), "User: fix it");
    assert_eq!(super::strip_handoff_header("# Conversation handoff\n\nUser: fix it"), "User: fix it");
    assert_eq!(super::strip_handoff_header("plain"), "plain");
}

#[test]
fn a_turn_tail_copies_every_agent_message_of_its_turn() {
    let messages = [
        message("u1", "user", "Check", 1.0, 1_000.0),
        message("a1", "agent", "Checking files", 2.0, 2_000.0),
        message("a2", "agent", "```termul-plan\n{\"entries\":[]}\n```\n", 4.0, 2_500.0),
        message("a3", "agent", "Done", 5.0, 3_000.0),
    ];
    let tools = [tool("read", 3.0, 2_200.0, "completed")];
    let out = rows(&messages, &tools, &[], false);
    let RowKind::Reply { tail: true, turn, .. } = &out[2].kind else { panic!("{:?}", out[2]) };
    // React's turnText: "Checking files\n\nDone", the plan snapshot fence dropped.
    assert_eq!(turn_text(&messages, turn).as_deref(), Some("Checking files\n\nDone"));
    assert_eq!(turn_text(&messages, &[]), None);
}

#[test]
fn the_agents_subagent_start_call_folds_into_the_host_card_for_its_run() {
    let start = |id: &str, seq: f64, run: &str, status: &str| {
        let mut call = tool(id, seq, seq * 1_000.0, status);
        call.insert("title".into(), json!("mcp__troupe__subagent_start"));
        call.insert("rawOutput".into(), json!([{ "type": "text", "text": json!({ "subagentId": run, "state": "running" }).to_string() }]));
        call
    };
    let tools = [
        start("start-a", 2.0, "run-a", "completed"),
        tool("termul-subagent:run-a", 3.0, 3_000.0, "completed"),
        // No card for run-b in this chat (trimmed or another chat's): the call stays.
        start("start-b", 4.0, "run-b", "completed"),
        start("start-c", 5.0, "run-c", "failed"),
        tool("termul-subagent:run-c", 6.0, 6_000.0, "completed"),
    ];
    let out = rows(&[message("u1", "user", "Go", 1.0, 1_000.0)], &tools, &[], false);
    let RowKind::Activity(a) = &out[1].kind else { panic!("{:?}", out[1]) };
    assert_eq!(a.items, [Item::Tool(1), Item::Tool(2), Item::Tool(3), Item::Tool(4)]);
}

/// #2473: the host's card can be announced before the agent's call settles. A settled call
/// still folds into it; a call still launching (its run id unknown) shows beside it.
#[test]
fn a_subagent_start_folds_into_a_card_that_arrived_first_and_a_launching_one_stays() {
    let start = |status: &str| {
        let mut call = tool("start-a", 3.0, 3_000.0, status);
        call.insert("title".into(), json!("mcp__troupe__subagent_start"));
        if status == "completed" {
            call.insert("rawOutput".into(), json!([{ "type": "text", "text": json!({ "subagentId": "run-a", "state": "running" }).to_string() }]));
        }
        call
    };
    let card = tool("termul-subagent:run-a", 2.0, 2_000.0, "in_progress");
    let prompt = [message("u1", "user", "Go", 1.0, 1_000.0)];
    let activity = |tools: &[Object]| {
        let out = rows(&prompt, tools, &[], true);
        out.iter()
            .find_map(|r| match &r.kind {
                RowKind::Activity(a) => Some(a.items.clone()),
                _ => None,
            })
            .unwrap_or_default()
    };
    assert_eq!(activity(&[card.clone(), start("completed")]), [Item::Tool(0)], "settled: the card stands for both");
    assert_eq!(activity(&[card, start("in_progress")]), [Item::Tool(0), Item::Tool(1)], "launching: both show");
}

/// The emptiness shortcut agrees with the full build: a user prompt, a thought, or an agent
/// reply with text always makes a row; an agent message with no text alone does not count.
#[test]
fn a_visible_message_always_makes_a_row() {
    let cases: Vec<(Vec<ChatMessage>, bool)> = vec![
        (vec![message("u", "user", "hi", 1.0, 1.0)], true),
        (vec![message("a", "agent", "Fixed it.", 1.0, 1.0)], true),
        (vec![message("t", "thought", "thinking", 1.0, 1.0)], true),
        (vec![message("e", "agent", "", 1.0, 1.0)], false),
    ];
    for (messages, visible) in cases {
        assert_eq!(super::timeline::has_visible_message(&messages), visible, "{messages:?}");
        if visible {
            assert!(!rows(&messages, &[], &[], false).is_empty(), "the full build agrees: {messages:?}");
        }
    }
}

/// The idle emptiness check agrees with the full build: a visible tool makes a row, a
/// plan-tool-only chat shows none, an empty agent message shows none, a streaming empty tail
/// keeps its row, and a streaming empty message followed by another empty one does not.
#[test]
fn the_idle_emptiness_check_agrees_with_the_full_build() {
    let plan: Object = serde_json::from_value(json!({ "toolCallId": "p", "title": "plan", "status": "completed", "seq": 1.0, "timestamp": 1.0, "planTool": true })).unwrap();
    let read = tool("r", 1.0, 1.0, "completed");
    let empty = |id: &str, seq: f64| message(id, "agent", "", seq, seq);
    let live = |id: &str, seq: f64| {
        let mut m = empty(id, seq);
        m.streaming = true;
        m
    };
    let cases: Vec<(Vec<ChatMessage>, Vec<Object>)> = vec![
        (vec![], vec![read]),
        (vec![], vec![plan.clone()]),
        (vec![empty("e", 1.0)], vec![plan]),
        (vec![live("l", 1.0)], vec![]),
        (vec![live("l", 1.0), empty("e", 2.0)], vec![]),
        (vec![message("u", "user", "hi", 1.0, 1.0)], vec![]),
    ];
    for (messages, tools) in cases {
        assert_eq!(
            super::timeline::idle_rows_empty(&messages, &tools, &[]),
            rows(&messages, &tools, &[], false).is_empty(),
            "{messages:?} {tools:?}"
        );
    }
}

/// Each activity row's parent turn, in order.
fn parent_turns(rows: &[Row]) -> Vec<ParentTurn> {
    rows.iter()
        .filter_map(|row| match &row.kind {
            RowKind::Activity(a) => Some(a.parent_turn),
            _ => None,
        })
        .collect()
}

fn steered(id: &str, seq: f64) -> ChatMessage {
    let mut m = message(id, "user", id, seq, seq);
    m.rest.insert("steered".into(), serde_json::Value::Bool(true));
    m
}

#[test]
fn a_running_turn_stays_active_on_both_sides_of_a_steer() {
    let messages = [message("u1", "user", "go", 1.0, 1.0), message("a1", "agent", "1 2 3", 3.0, 3.0), steered("s1", 4.0)];
    let tools = [tool("first", 2.0, 2.0, "completed"), tool("second", 5.0, 5.0, "in_progress")];
    let out = rows(&messages, &tools, &[], true);
    assert_eq!(parent_turns(&out), [ParentTurn::Active, ParentTurn::Active]);
}

#[test]
fn both_sides_of_a_steer_end_with_their_turn() {
    let messages = [
        message("u1", "user", "go", 1.0, 1.0),
        message("a1", "agent", "1 2 3", 3.0, 3.0),
        steered("s1", 4.0),
        message("a2", "agent", "PINEAPPLE", 6.0, 6.0),
    ];
    let tools = [tool("first", 2.0, 2.0, "completed"), tool("second", 5.0, 5.0, "completed")];
    let out = rows(&messages, &tools, &[], false);
    assert_eq!(parent_turns(&out), [ParentTurn::Ended, ParentTurn::Ended]);
}

#[test]
fn a_steered_turn_is_superseded_by_a_newer_prompt() {
    let messages = [
        message("u1", "user", "go", 1.0, 1.0),
        message("a1", "agent", "1 2 3", 3.0, 3.0),
        steered("s1", 4.0),
        message("a2", "agent", "PINEAPPLE", 6.0, 6.0),
        message("u3", "user", "next", 7.0, 7.0),
    ];
    let tools = [tool("first", 2.0, 2.0, "completed"), tool("second", 5.0, 5.0, "completed")];
    let out = rows(&messages, &tools, &[], true);
    assert_eq!(parent_turns(&out), [ParentTurn::Superseded, ParentTurn::Superseded, ParentTurn::Active]);
}
