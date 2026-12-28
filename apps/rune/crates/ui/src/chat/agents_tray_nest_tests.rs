//! Nested subagents in the agents tray, its phone sheet and the detail: the host's own cards
//! (`orchestrated_updates`: a nested run names its parent's dispatch, `termul-subagent:{run id}`,
//! in `_meta.claudeCode.parentToolUseId`) go through the chat's ingest, so the parent link under
//! test is the one a real session carries.

use model::acp;
use rune::{Env, Runtime};
use serde_json::{Value, json};

use super::agents_tray::{Tray, tray};
use super::agents_tray_view_tests::{NoIds, S, find, phone_view_fn, settle, tap, texts, view_fn};
use super::subagent_detail::footer_words;
use super::subagents::{Status, parent_of, tool_id};

fn dispatch_id(run: &str) -> String {
    format!("termul-subagent:{run}")
}

/// The card the host announces for an orchestrated run.
fn card(run: &str, parent: Option<&str>, state: Value) -> Value {
    let mut record = json!({
        "id": run, "rootSessionId": "c1", "dispatchToolCallId": dispatch_id(run), "source": "orchestrated",
        "title": format!("Task {run}"), "prompt": "Do it.", "background": true, "activity": "running", "startedAt": 10,
        "agent": { "name": "Codex", "configId": "acp-registry:codex-acp", "agentId": "agent-child" },
        "caps": { "stop": "session-cancel", "transcript": "live", "liveProgress": true, "usage": true },
    });
    for (k, v) in state.as_object().unwrap() {
        record[k] = v.clone();
    }
    let status = if record["activity"] == "idle" { "completed" } else { "in_progress" };
    let mut meta = json!({ "termul/subagent": record });
    if let Some(parent) = parent {
        meta["termul/subagent"]["parentId"] = json!(parent);
        meta["claudeCode"] = json!({ "parentToolUseId": dispatch_id(parent) });
    }
    json!({ "toolCallId": dispatch_id(run), "title": format!("Task {run}"), "kind": "think", "status": status, "_meta": meta })
}

fn running(run: &str, parent: Option<&str>) -> Value {
    card(run, parent, json!({}))
}

fn done(run: &str, parent: Option<&str>) -> Value {
    card(run, parent, json!({ "activity": "idle", "end": { "reason": "completed" }, "endedAt": 62_010 }))
}

fn step(s: &mut acp::State, event: Value) {
    let event: acp::Event = serde_json::from_value(event).expect("an event");
    acp::step(s, event, &mut acp::Env { now: 0.0, ids: &mut NoIds, server_history: true });
}

fn prompt(s: &mut acp::State, seq: usize) {
    step(s, json!({ "_onUserPrompt": [{ "agentId": "agent-1", "sessionId": "c1", "turnId": format!("t{seq}"), "content": [{ "type": "text", "text": "Go on" }] }, seq] }));
}

fn launch(s: &mut acp::State, seq: usize, cards: Vec<Value>) {
    for (n, call) in cards.into_iter().enumerate() {
        step(s, json!({ "_onToolCall": [{ "agentId": "agent-1", "sessionId": "c1", "toolCall": call }, seq + n] }));
    }
}

fn chat(cards: Vec<Value>) -> acp::State {
    let mut s = acp::State::default();
    s.sessions.insert("c1".into(), serde_json::from_value(json!({ "id": "c1", "agentId": "agent-1", "cwd": "/w", "status": "active", "activeTurn": true })).unwrap());
    prompt(&mut s, 1);
    launch(&mut s, 10, cards);
    s
}

/// Each row as "{indent}{run}", in the order it shows.
fn shape(t: &Tray<'_>) -> Vec<String> {
    t.rows.iter().map(|r| format!("{}{}", "  ".repeat(r.nest.depth), tool_id(r.tool).trim_start_matches("termul-subagent:"))).collect()
}

/// "47 Agents Tray Nested": seven runs, launched parents first.
fn nested_chat() -> acp::State {
    chat(vec![
        running("audit", None),
        done("port", None),
        running("review", None),
        running("flaky", Some("audit")),
        done("parity", Some("audit")),
        running("cargo", Some("port")),
        running("diff", Some("parity")),
    ])
}

const NESTED: [&str; 7] = ["audit", "flaky", "parity", "diff", "port", "cargo", "review"];

#[test]
fn a_nested_run_sits_under_the_run_that_started_it_and_siblings_keep_their_order() {
    let s = nested_chat();
    let t = tray(&s, "c1");
    assert_eq!(shape(&t), ["audit", "  flaky", "  parity", "    diff", "port", "  cargo", "review"]);
    let children: Vec<usize> = t.rows.iter().map(|r| r.nest.children).collect();
    assert_eq!(children, [2, 0, 1, 0, 1, 0, 0], "each counts what it started itself");
    assert_eq!(t.summary(), "5 working · 2 done");
    assert_eq!(t.background_running, 5);
}

#[test]
fn a_guide_line_runs_on_only_while_a_later_sibling_follows() {
    let s = nested_chat();
    let t = tray(&s, "c1");
    let runs_on: Vec<[bool; 3]> = t.rows.iter().map(|r| r.nest.runs_on).collect();
    assert_eq!(runs_on[1], [true, false, false], "flaky: parity follows");
    assert_eq!(runs_on[2], [false; 3], "parity is audit's last");
    assert_eq!(runs_on[3], [false; 3], "nothing of audit's follows diff");
    assert_eq!(runs_on[5], [false; 3]);

    let s = chat(vec![running("a", None), running("b", Some("a")), running("c", Some("a")), running("d", Some("b"))]);
    let t = tray(&s, "c1");
    assert_eq!(shape(&t), ["a", "  b", "    d", "  c"]);
    assert_eq!(t.rows[2].nest.runs_on, [true, false, false], "a's line passes d on its way to c");
}

#[test]
fn the_host_limit_of_four_levels_nests_and_a_deeper_run_stays_on_the_last() {
    let s = chat(vec![running("a", None), running("b", Some("a")), running("c", Some("b")), running("d", Some("c")), running("e", Some("d")), running("f", Some("c"))]);
    let t = tray(&s, "c1");
    assert_eq!(shape(&t), ["a", "  b", "    c", "      d", "      e", "      f"]);
}

#[test]
fn unknown_parents_and_cycles_are_flat_rows_and_none_is_lost() {
    let s = chat(vec![running("a", Some("gone")), running("x", Some("y")), running("b", None), running("y", Some("x")), running("tail", Some("x")), running("self", Some("self"))]);
    let t = tray(&s, "c1");
    assert_eq!(shape(&t), ["a", "x", "b", "y", "tail", "self"], "each once, in its own place");
    assert!(t.rows.iter().all(|r| r.nest.children == 0 && r.nest.under.is_none()));
    assert_eq!(t.summary(), "6 working");
}

#[test]
fn a_running_child_stays_when_its_settled_parent_is_from_an_older_turn() {
    let mut s = chat(vec![done("old", None), running("child", Some("old")), running("live", None), running("kid", Some("live"))]);
    prompt(&mut s, 30);
    launch(&mut s, 31, vec![running("new", None)]);
    let t = tray(&s, "c1");
    assert_eq!(shape(&t), ["new", "child", "live", "  kid"], "flat without its parent; a parent that still runs keeps its child under it");
    assert_eq!(t.summary(), "4 working");
}

fn runtime(phone: bool, width: f32, acp: acp::State) -> Runtime<S> {
    let mut s = S::default();
    (s.acp, s.open, s.sheet) = (acp, !phone, phone);
    let mut rt = Runtime::new(s, if phone { phone_view_fn } else { view_fn }, (width, 900.0), Env::new(true, 1.0));
    settle(&mut rt);
    rt
}

fn rect(rt: &Runtime<S>, key: &str) -> [f32; 4] {
    find(rt, key).unwrap_or_else(|| panic!("no {key}")).rect
}

#[test]
fn the_rows_step_in_32_points_a_level_with_a_count_on_each_parent() {
    let rt = runtime(false, 816.0, nested_chat());
    let left = |run: &str| rect(&rt, &format!("subagent-{}-avatar", dispatch_id(run)))[0];
    assert_eq!(left("flaky") - left("audit"), 32.0);
    assert_eq!(left("diff") - left("audit"), 64.0);
    let count = |run: &str| find(&rt, &format!("subagent-{}-children", dispatch_id(run))).map(|e| e.rect[3]);
    assert_eq!(count("audit"), Some(18.0), "the parent's count chip");
    assert_eq!(count("flaky"), None, "none without children");
    let tops: Vec<f32> = NESTED.iter().map(|run| rect(&rt, &format!("subagent-row-{}", dispatch_id(run)))[1]).collect();
    assert!(tops.windows(2).all(|w| w[0] < w[1]), "drawn in the tree's order: {tops:?}");
}

#[test]
fn the_detail_walks_the_rows_in_the_order_they_show() {
    let want: Vec<String> = NESTED.iter().map(|run| dispatch_id(run)).collect();
    for (phone, row) in [(false, "subagent-row"), (true, "agents-sheet-row")] {
        let mut rt = runtime(phone, if phone { 390.0 } else { 816.0 }, nested_chat());
        tap(&mut rt, &format!("{row}-{}", dispatch_id("cargo")));
        assert_eq!(rt.state.reader.subagent_siblings("c1"), want, "phone {phone}");
        assert_eq!(rt.state.reader.subagent_panel("c1"), Some(dispatch_id("cargo").as_str()));
    }
}

#[test]
fn four_levels_keep_their_words_and_stop_on_the_phone() {
    for width in [390.0, 360.0, 320.0] {
        let rt = runtime(true, width, chat(vec![running("a", None), running("b", Some("a")), running("c", Some("b")), running("d", Some("c"))]));
        let stop = rect(&rt, &format!("agents-sheet-stop-{}", dispatch_id("d")));
        assert_eq!((stop[2], stop[3]), (44.0, 44.0));
        assert!(stop[0] + stop[2] <= width, "Stop stays on the sheet at {width}: {stop:?}");
        let row = rect(&rt, &format!("agents-sheet-row-{}", dispatch_id("d")));
        assert!(row[0] + row[2] <= stop[0] + 4.0, "the words end before Stop at {width}: {row:?} {stop:?}");
        assert!(row[3] >= 44.0, "a touch target");
        let detail = rect(&rt, &format!("agents-sheet-{}-detail", dispatch_id("d")));
        assert!(detail[2] >= 80.0, "the last level still has room for words at {width}: {detail:?}");
    }
}

#[test]
fn a_nested_run_names_its_parent_and_does_not_report_to_the_chat() {
    let s = nested_chat();
    let tools = &s.tool_calls["c1"];
    let of = |run: &str| tools.iter().find(|t| tool_id(t) == dispatch_id(run)).unwrap();
    assert_eq!(parent_of(tools, of("cargo")).map(tool_id), Some(dispatch_id("port")));
    assert_eq!(parent_of(tools, of("port")).map(tool_id), None);
    assert_eq!(footer_words(of("cargo"), Status::Running), "You can't message it.");
    assert_eq!(footer_words(of("audit"), Status::Running), "You can't message it. It reports back to this chat when it finishes.");
}

#[test]
fn a_settled_run_without_a_result_says_what_it_used() {
    let s = chat(vec![card("a", None, json!({ "activity": "idle", "end": { "reason": "completed" }, "usage": { "toolUses": 12, "totalTokens": 33_000 } }))]);
    let rt = runtime(false, 816.0, s);
    assert!(texts(&rt).iter().any(|t| t == "12 tools · 33k tok"), "{:?}", texts(&rt));
}

#[test]
fn each_level_draws_its_guide_from_its_parent_to_its_own_middle() {
    let rt = runtime(false, 816.0, nested_chat());
    let row = rect(&rt, &format!("subagent-row-{}-item", dispatch_id("diff")));
    let guide = rect(&rt, &format!("subagent-{}-guide-2", dispatch_id("diff")));
    assert_eq!(guide[0] - row[0], 56.0, "47: 24 points in, and 32 more for the second level");
    assert_eq!((guide[2], guide[3]), (12.0, row[3]), "its elbow reaches 12 points and the line spans the row");
    assert!(find(&rt, &format!("subagent-{}-guide-1", dispatch_id("diff"))).is_none(), "audit has no later child to run on to");
    assert!(find(&rt, &format!("subagent-{}-guide-1", dispatch_id("audit"))).is_none());
}

#[test]
fn a_parents_line_leaves_the_child_runs_to_their_own_rows() {
    let rt = runtime(false, 816.0, chat(vec![running("a", None), running("b", Some("a"))]));
    let shown = texts(&rt);
    assert_eq!(shown.iter().filter(|t| t.contains("Task b")).count(), 1, "only its own row's title: {shown:?}");
}

#[test]
fn a_list_cut_off_at_its_height_keeps_a_thin_bar_up_clear_of_stop() {
    let many = |n: usize| chat((0..n).map(|i| running(&format!("r{i}"), None)).collect());
    let edge = |r: [f32; 4]| r[0] + r[2];
    let rt = runtime(false, 816.0, many(14));
    let card = rect(&rt, "agents-tray-c1-card");
    let bar = |n: usize| runtime(false, 816.0, many(n)).elements().into_iter().filter(|e| e.key.as_deref() == Some("thumb") && e.rect[2] > 0.0).map(|e| e.rect).collect::<Vec<_>>();
    let long = bar(14);
    assert_eq!(long.len(), 1, "a thumb shows with no hover: {long:?}");
    assert_eq!(long[0][2], 3.0);
    assert_eq!(edge(card) - edge(long[0]), 1.0, "at the card's edge, 4 points from the Stop buttons");
    assert!(bar(3).iter().all(|r| r[3] == 0.0), "a list that fits has none");
}
