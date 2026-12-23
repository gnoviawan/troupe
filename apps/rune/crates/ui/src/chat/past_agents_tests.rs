//! A past turn's subagents in the transcript: one folded line in the turn once the agents tray no
//! longer lists them, whose rows open the detail; never a second entry for one the tray or a
//! sub-agent update already lists.

use rune::{Cx, El, Env, Key, KeyEvent, Mods, Runtime};
use serde_json::{Value, json};

use super::agents_tray_view_tests::{S, dispatch, lenses, obj, settled};
use super::{agents_tray, transcript_on};
use crate::markdown::Hooks;

type Object = model::acp::types::Object;

pub(super) fn desktop(s: &S, _cx: &mut Cx<S>) -> El {
    transcript_on(theme::tokens("termul", true), s, "c1", lenses(), Hooks::default(), false)
}

pub(super) fn phone(s: &S, _cx: &mut Cx<S>) -> El {
    transcript_on(theme::tokens("termul", true), s, "c1", lenses(), Hooks::default(), true)
}

pub(super) fn message(id: &str, role: &str, seq: f64) -> Value {
    json!({ "id": id, "role": role, "streaming": false, "timestamp": seq * 1000.0, "seq": seq, "blocks": [{ "type": "text", "text": id }] })
}

/// A turn that made `tools` and ended without a reply, so its steps show; `later` is what follows.
pub(super) fn chat(tools: Vec<Object>, later: Vec<Value>) -> S {
    let mut s = S::default();
    let session = json!({ "id": "c1", "agentId": "agent-1", "cwd": "/w", "status": "active", "activeTurn": false });
    s.acp.sessions.insert("c1".into(), serde_json::from_value(session).unwrap());
    let messages = std::iter::once(message("u1", "user", 1.0)).chain(later);
    s.acp.messages.insert("c1".into(), messages.map(|m| serde_json::from_value(m).unwrap()).collect());
    s.acp.tool_calls.insert("c1".into(), tools);
    s
}

/// `tools` in a turn the user has moved on from.
fn past(tools: Vec<Object>) -> S {
    chat(tools, vec![message("u2", "user", 50.0)])
}

fn run(s: S) -> Runtime<S> {
    run_as(s, desktop, 800.0)
}

pub(super) fn run_as(s: S, view: fn(&S, &mut Cx<S>) -> El, width: f32) -> Runtime<S> {
    let mut rt = Runtime::new(s, view, (width, 900.0), Env::new(true, 1.0));
    settle(&mut rt);
    rt
}

fn settle(rt: &mut Runtime<S>) {
    for _ in 0..60 {
        rt.frame(1.0 / 60.0);
    }
}

pub(super) fn find(rt: &Runtime<S>, key: &str) -> Option<rune::ElementInfo> {
    rt.elements().into_iter().find(|e| !e.exiting && e.key.as_deref() == Some(key))
}

pub(super) fn at(rt: &Runtime<S>, key: &str) -> rune::ElementInfo {
    find(rt, key).unwrap_or_else(|| panic!("no {key}"))
}

pub(super) fn press(rt: &mut Runtime<S>, key: &str) {
    let [x, y, w, h] = at(rt, key).rect;
    rt.pointer_down(x + w / 2.0, y + h / 2.0);
    rt.pointer_up(x + w / 2.0, y + h / 2.0);
    settle(rt);
}

fn focus_and(rt: &mut Runtime<S>, key: &str, press: Key) {
    let to = key.to_owned();
    rt.update_if(|_, tx| {
        tx.focus(to, true);
        true
    });
    rt.frame(0.1);
    assert!(at(rt, key).focused, "{key} takes focus");
    rt.key(KeyEvent { key: press, mods: Mods::default() });
    settle(rt);
}

/// The transcript's lines of subagents, by their label.
fn lines(rt: &Runtime<S>) -> Vec<String> {
    let line = |k: &str| k.starts_with("agents-") && k.ends_with("-toggle");
    rt.elements().into_iter().filter(|e| !e.exiting && e.key.as_deref().is_some_and(line)).filter_map(|e| e.label).collect()
}

/// The subagent rows that show, by their label.
fn rows(rt: &Runtime<S>) -> Vec<String> {
    let row = |k: &str| k.starts_with("past-agent-");
    rt.elements().into_iter().filter(|e| !e.exiting && e.role == "button" && e.key.as_deref().is_some_and(row)).filter_map(|e| e.label).collect()
}

fn background(id: &str, seq: f64, rec: Value) -> Object {
    let mut tool = settled(id, seq, "completed");
    tool["subagent"]["background"] = json!(true);
    for (k, v) in rec.as_object().unwrap() {
        tool["subagent"][k] = v.clone();
    }
    tool
}

/// An orchestrated run as the host's card keeps it: `id` is its run, `parent` the one that started it.
fn orchestrated(id: &str, seq: f64, parent: Option<&str>) -> Object {
    let mut tool = settled(id, seq, "completed");
    tool["subagent"]["source"] = json!("orchestrated");
    tool.insert("toolCallId".into(), json!(format!("termul-subagent:{id}")));
    if let Some(parent) = parent {
        tool.insert("parentToolCallId".into(), json!(format!("termul-subagent:{parent}")));
    }
    tool
}

/// The host's update that `run` finished.
fn update(run: &str, seq: f64) -> Value {
    let item = json!({ "kind": "settled", "runId": run, "title": run, "agentName": "Codex", "state": "completed" });
    json!({ "id": format!("wake-{run}"), "role": "user", "streaming": false, "timestamp": seq * 1000.0, "seq": seq,
        "blocks": [{ "type": "text", "text": "[Troupe] 1 reported back.", "_meta": { "troupe.dev/subagentUpdate": { "version": 1, "items": [item] } } }] })
}

#[test]
fn a_past_turns_agents_are_one_folded_line_in_their_place() {
    let read = obj(json!({ "toolCallId": "t", "kind": "read", "title": "Read a.rs", "status": "completed", "seq": 6.0, "timestamp": 6000.0 }));
    let mut rt = run(past(vec![settled("a", 2.0, "completed"), settled("b", 3.0, "completed"), settled("c", 4.0, "completed"), read]));
    assert_eq!(lines(&rt), ["Ran 3 agents"]);
    assert!(rows(&rt).is_empty(), "folded by default");
    let (line, tools) = (at(&rt, "agents-a-toggle"), at(&rt, "run-t-toggle"));
    assert!(line.rect[1] < tools.rect[1], "in the group's place, before the later tool call");
    assert_eq!((line.rect[3], line.expanded), (tools.rect[3], Some(false)), "it is the tool group's line");
    let style = |label: &str| rt.elements().into_iter().find(|e| e.text.as_deref() == Some(label)).map(|e| (e.text_style, e.text_color));
    assert_eq!(style("Ran 3 agents"), style("Read 1 file"));

    press(&mut rt, "agents-a-toggle");
    assert_eq!(rows(&rt), ["Task a, Done", "Task b, Done", "Task c, Done"]);
    assert_eq!(at(&rt, "past-agent-a-elapsed").text.as_deref(), Some("1m 01s"));
    assert!(!rt.elements().iter().any(|e| e.text.as_deref() == Some("Done")), "only a failure or a stop shows its word");
    press(&mut rt, "agents-a-toggle");
    assert!(rows(&rt).is_empty(), "a second press folds it");
}

#[test]
fn one_agent_and_background_ones_are_worded_as_tool_groups_are() {
    assert_eq!(lines(&run(past(vec![settled("a", 2.0, "completed")]))), ["Ran 1 agent"]);
    assert_eq!(lines(&run(past(vec![background("a", 2.0, json!({}))]))), ["Ran 1 background agent"]);
    let mixed = vec![settled("a", 2.0, "completed"), background("b", 3.0, json!({})), background("c", 4.0, json!({}))];
    assert_eq!(lines(&run(past(mixed))), ["Ran 1 agent, ran 2 background agents"]);
}

#[test]
fn the_transcript_lists_an_agent_only_once_the_tray_does_not() {
    let live = background("live", 4.0, json!({ "activity": "running", "end": null }));
    let mut live = live;
    live["subagent"]["caps"]["liveProgress"] = json!(true);
    let tools = vec![settled("a", 2.0, "completed"), settled("b", 3.0, "failed"), live];
    let in_tray = |rt: &Runtime<S>| agents_tray::tray(&rt.state.acp, "c1").rows.iter().map(|r| super::subagents::tool_id(r.tool)).collect::<Vec<_>>();
    let mut rt = run(chat(tools, vec![]));
    assert_eq!(in_tray(&rt), ["a", "b", "live"]);
    assert!(lines(&rt).is_empty(), "the tray lists the latest turn's: {:?}", lines(&rt));

    let next = serde_json::from_value(message("u2", "user", 50.0)).unwrap();
    rt.update(|s, _| s.acp.messages.get_mut("c1").unwrap().push(next));
    settle(&mut rt);
    assert_eq!(in_tray(&rt), ["live"], "one still runs in the background");
    assert_eq!(lines(&rt), ["Ran 2 agents"]);
    press(&mut rt, "agents-a-toggle");
    assert_eq!(rows(&rt), ["Task a, Done", "Task b, Failed"], "the one in the tray is not here too");

    rt.update(|s, _| {
        let run = &mut s.acp.tool_calls.get_mut("c1").unwrap()[2]["subagent"];
        run["activity"] = json!("idle");
        run["end"] = json!({ "reason": "completed" });
    });
    settle(&mut rt);
    assert!(in_tray(&rt).is_empty());
    assert_eq!(rows(&rt), ["Task a, Done", "Task b, Failed", "Task live, Done"], "it settled: the open line takes it");
}

#[test]
fn a_run_with_an_update_row_has_no_second_entry() {
    let runs = || vec![orchestrated("port", 2.0, None), orchestrated("copy", 3.0, None)];
    let mut rt = run(chat(runs(), vec![update("port", 20.0), message("u2", "user", 50.0)]));
    press(&mut rt, "agents-termul-subagent:port-toggle");
    assert_eq!(rows(&rt), ["Task copy, Done"], "only the run no update opens");
    let rt = run(chat(runs(), vec![update("port", 20.0), update("copy", 21.0), message("u2", "user", 50.0)]));
    assert!(lines(&rt).is_empty(), "{:?}", lines(&rt));
}

#[test]
fn failed_and_stopped_agents_say_so() {
    let mut rt = run(past(vec![settled("f", 2.0, "failed"), settled("s", 3.0, "cancelled")]));
    let red = theme::tokens("termul", true).colors.destructive;
    let color = |rt: &Runtime<S>, words: &str| rt.elements().into_iter().find(|e| e.text.as_deref() == Some(words)).unwrap_or_else(|| panic!("no {words}")).text_color;
    assert_eq!(color(&rt, "Ran 2 agents"), Some(red), "a failure turns the line red, as a failed tool call does");
    press(&mut rt, "agents-f-toggle");
    assert_eq!(rows(&rt), ["Task f, Failed", "Task s, Stopped"]);
    assert_eq!(color(&rt, "Failed"), Some(red));
    assert_ne!(color(&rt, "Stopped"), Some(red));
}

/// Neither the detail nor an update lists the subagents a subagent started, so the line does.
#[test]
fn nested_agents_are_rows_under_the_one_that_started_them() {
    let runs = || vec![orchestrated("port", 2.0, None), orchestrated("copy", 3.0, None), orchestrated("deep", 4.0, Some("port"))];
    let mut rt = run(past(runs()));
    assert_eq!(lines(&rt), ["Ran 3 agents"]);
    press(&mut rt, "agents-termul-subagent:port-toggle");
    assert_eq!(rows(&rt), ["Task port, Done", "Task deep, Done", "Task copy, Done"]);
    let title = |rt: &Runtime<S>, words: &str| rt.elements().into_iter().find(|e| e.text.as_deref() == Some(words)).expect("a title").rect[0];
    assert_eq!(title(&rt, "Task deep") - title(&rt, "Task port"), 16.0, "one level in");
    let tree = rt.accessibility_json().to_string();
    assert!(tree.contains("Subagent of Task port"), "{tree}");

    let mut rt = run(chat(runs(), vec![update("port", 20.0), update("copy", 21.0), message("u2", "user", 50.0)]));
    press(&mut rt, "agents-termul-subagent:port-toggle");
    assert_eq!(rows(&rt), ["Task deep, Done"], "its parent has an update row, it has none");
}

#[test]
fn a_row_opens_its_detail_among_the_line_and_takes_focus_back() {
    for how in [None, Some(Key::Enter), Some(Key::Text(" ".into()))] {
        let mut rt = run(past(vec![settled("a", 2.0, "completed"), settled("b", 3.0, "completed")]));
        let mut go = |key: &str| match &how {
            None => press(&mut rt, key),
            Some(k) => focus_and(&mut rt, key, k.clone()),
        };
        go("agents-a-toggle");
        go("past-agent-b");
        let reader = &rt.state.reader;
        assert_eq!(reader.subagent_panel("c1"), Some("b"), "{how:?}");
        assert_eq!(reader.subagent_siblings("c1"), ["a", "b"]);
        assert_eq!(reader.subagent_opener("c1"), Some("past-agent-b"));
    }
}

#[test]
fn a_line_counts_as_one_step_and_a_turn_of_agents_alone_unfolds() {
    let mut rt = run(past(vec![settled("a", 2.0, "completed"), settled("b", 3.0, "completed")]));
    press(&mut rt, "activity-toggle-activity:u1");
    assert!(lines(&rt).is_empty(), "the turn's own section folds it away");
    press(&mut rt, "activity-toggle-activity:u1");
    assert_eq!(lines(&rt), ["Ran 2 agents"]);

    // A group, then 40 lines of narration with one more subagent among them.
    let tools = vec![settled("a", 2.0, "completed"), settled("b", 2.5, "completed")];
    let words = (0..40).map(|n| message(&format!("n{n}"), "agent", 3.0 + f64::from(n)));
    let s = chat(tools.clone(), words.clone().chain([message("u2", "user", 90.0)]).collect());
    let mut rt = run(s);
    // The last narration is the turn's reply, so 39 stay in the turn, and the group is the 40th.
    press(&mut rt, "activity-toggle-activity:u1");
    assert!(find(&rt, "activity-earlier-activity:u1").is_none());
    let more = settled("c", 3.5, "completed");
    let mut rt = run(chat(tools.into_iter().chain([more]).collect(), words.chain([message("u2", "user", 90.0)]).collect()));
    press(&mut rt, "activity-toggle-activity:u1");
    assert_eq!(at(&rt, "activity-earlier-activity:u1").label.as_deref(), Some("Show 1 earlier step"));
}

#[test]
fn the_phone_has_44_point_targets_at_its_text_size() {
    let tools = vec![settled("a", 2.0, "failed"), dispatch("b", 3.0, json!({ "activity": "idle", "end": { "reason": "completed" }, "title": "A long title that has to give way to the word and the time beside it" }))];
    for width in [390.0, 320.0] {
        let mut rt = run_as(past(tools.clone()), phone, width);
        assert_eq!(at(&rt, "agents-a-toggle").rect[3], 44.0);
        press(&mut rt, "agents-a-toggle");
        for key in ["past-agent-a", "past-agent-b"] {
            let rect = at(&rt, key).rect;
            assert!(rect[3] >= 44.0 && rect[0] + rect[2] <= width, "{key} at {width}: {rect:?}");
        }
        let small: Vec<_> = rt.elements().into_iter().filter(|e| e.path.contains("agents-a") && e.text_style.as_ref().is_some_and(|s| s.size < 15.0)).map(|e| e.text).collect();
        assert!(small.is_empty(), "{small:?}");
    }
}

#[test]
fn reduced_motion_unfolds_it_at_once() {
    let mut rt = run(past(vec![settled("a", 2.0, "completed")]));
    rt.set_system_reduced_motion(true);
    settle(&mut rt);
    let [x, y, _, h] = at(&rt, "agents-a-toggle").rect;
    rt.pointer_down(x + 4.0, y + h / 2.0);
    rt.pointer_up(x + 4.0, y + h / 2.0);
    rt.frame(1.0 / 120.0);
    let first = at(&rt, "past-agent-a").rect;
    settle(&mut rt);
    assert_eq!(first, at(&rt, "past-agent-a").rect);
}
