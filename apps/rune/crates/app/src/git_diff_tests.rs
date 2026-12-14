use client::ws::Command;
use rune::Runtime;
use rune_kit::diff::{DiffMode, LineRange, LineRef, Side};
use serde_json::{Value, json};
use troupe_protocol::ws::WsRequestType;

use crate::State;
use crate::git_tests::{TWO_HUNK_DIFF, answer_all, host, runtime_with_diff, take_hunk_write};
use crate::tests::{read_reply, tap};

const ONE_HUNK_DIFF: &str = "diff --git a/src/a.rs b/src/a.rs\n--- a/src/a.rs\n+++ b/src/a.rs\n@@ -10,2 +11,2 @@\n ctx2\n-old two\n+new two\n";

fn key_starting(rt: &Runtime<State>, prefix: &str) -> Option<String> {
    rt.elements().iter().find_map(|e| e.key.as_ref().filter(|k| k.starts_with(prefix) && !e.exiting).cloned())
}

/// The `git/diff-view-mode` store calls sent so far: call id, kind and payload.
fn mode_calls(s: &State) -> Vec<(u64, WsRequestType, Value)> {
    s.session.sync
        .sent
        .iter()
        .filter_map(|command| match command {
            Command::Call { call, kind, payload, .. } if payload["key"].as_str().is_some_and(|k| k.ends_with("/git/diff-view-mode")) => Some((*call, *kind, payload.clone())),
            _ => None,
        })
        .collect()
}

fn modes(s: &State) -> Vec<DiffMode> {
    s.session.git.diff_views.values().map(|diff| diff.view.mode()).collect()
}

fn select(rt: &mut Runtime<State>, at: LineRef) {
    for diff in rt.state.session.git.diff_views.values_mut() {
        diff.view.set_selection(Some(LineRange::line(0, at)));
    }
    rt.invalidate();
    rt.frame(0.1);
    rt.frame(0.116);
}

/// Taps the element whose key starts with `prefix`.
fn press(rt: &mut Runtime<State>, prefix: &str, what: &str) {
    let key = key_starting(rt, prefix).unwrap_or_else(|| panic!("no {what}"));
    tap(rt, &key);
}

/// Taps the Split segment of the Inline | Split track.
fn press_split(rt: &mut Runtime<State>) {
    let inline = key_starting(rt, "diff-mode-").expect("the layout track");
    tap(rt, &inline.replace("/0", "/1"));
}

fn focusable(rt: &Runtime<State>, key: &str) -> bool {
    rt.elements().iter().find(|e| e.key.as_deref() == Some(key)).is_some_and(|e| e.focusable)
}

#[test]
fn the_layout_toggle_switches_every_diff_and_saves_the_choice() {
    let mut rt = runtime_with_diff(TWO_HUNK_DIFF, false);
    let inline = key_starting(&rt, "diff-mode-").expect("the Inline segment");
    assert!(inline.ends_with("/0"), "{inline}");
    let split = inline.replace("/0", "/1");
    tap(&mut rt, &split);
    assert_eq!(modes(&rt.state), [DiffMode::Split]);
    let (_, kind, payload) = mode_calls(&rt.state).pop().expect("the layout is written");
    assert_eq!(kind, WsRequestType::StoreWrite);
    assert_eq!(payload["value"]["data"], json!("split"));
    tap(&mut rt, &inline);
    assert_eq!(modes(&rt.state), [DiffMode::Unified]);
    assert_eq!(mode_calls(&rt.state).pop().expect("written again").2["value"]["data"], json!("inline"));
}

#[test]
fn the_side_by_side_layout_survives_a_diff_refresh() {
    let mut rt = runtime_with_diff(TWO_HUNK_DIFF, false);
    press_split(&mut rt);
    press(&mut rt, "git-hunk-", "a hunk button");
    let (task, _, _) = take_hunk_write(&mut rt, "/git/stage-hunk");
    rt.state.git_replied(task, Ok(Value::Null));
    for _ in 0..3 {
        answer_all(&mut rt.state, |path| if path == "/git/diff" { json!(ONE_HUNK_DIFF) } else { host(path) });
        rt.state.git_tick();
    }
    let texts: Vec<&str> = rt.state.session.git.diff_views.values().map(|diff| diff.text.as_str()).collect();
    assert_eq!(texts, [ONE_HUNK_DIFF], "the view was rebuilt from the refreshed diff");
    assert_eq!(modes(&rt.state), [DiffMode::Split]);
}

#[test]
fn a_saved_side_by_side_layout_is_read_once_and_shown() {
    let mut rt = runtime_with_diff(TWO_HUNK_DIFF, false);
    let calls = mode_calls(&rt.state);
    assert_eq!(calls.len(), 1, "one read as the first diff shows");
    let (call, kind, _) = calls[0].clone();
    assert_eq!(kind, WsRequestType::StoreRead);
    rt.state.apply(read_reply(call, json!({ "_version": 1, "data": "split" })));
    assert_eq!(modes(&rt.state), [DiffMode::Split]);
    assert_eq!(rt.state.session.git.diff_mode.mode, DiffMode::Split, "new diff views take it");
    rt.state.git_tick();
    assert_eq!(mode_calls(&rt.state).len(), 1, "never read again");
}

#[test]
fn a_toggle_before_the_read_lands_wins() {
    let mut rt = runtime_with_diff(TWO_HUNK_DIFF, false);
    let (call, _, _) = mode_calls(&rt.state)[0].clone();
    press_split(&mut rt);
    rt.state.apply(read_reply(call, json!({ "_version": 1, "data": "inline" })));
    assert_eq!(modes(&rt.state), [DiffMode::Split]);
}

#[test]
fn selected_lines_get_their_own_button_that_sends_only_those_lines() {
    let mut rt = runtime_with_diff(TWO_HUNK_DIFF, false);
    select(&mut rt, LineRef::new(Side::New, 2));
    let lines = key_starting(&rt, "git-lines-").expect("the selected-lines button");
    assert!(lines.ends_with("-0"), "on the selected hunk: {lines}");
    let button = rt.elements().into_iter().find(|e| e.key.as_deref() == Some(lines.as_str())).expect("button");
    assert_eq!(button.label.as_deref(), Some("Stage selected lines"));
    assert!(rt.elements().iter().any(|e| e.text.as_deref() == Some("STAGE SELECTED (1)")), "React's visible count");
    tap(&mut rt, &lines);
    let (_, patch, _) = take_hunk_write(&mut rt, "/git/stage-hunk");
    assert_eq!(patch, "--- a/src/a.rs\n+++ b/src/a.rs\n@@ -1,2 +1,3 @@\n ctx1\n old one\n+new one\n");
    assert!(rt.state.session.git.diff_views.values().all(|diff| diff.view.selection().is_none()), "an apply clears the selection");
}

#[test]
fn selected_lines_unstage_only_those_lines() {
    let mut rt = runtime_with_diff(TWO_HUNK_DIFF, true);
    select(&mut rt, LineRef::new(Side::Old, 2));
    press(&mut rt, "git-lines-", "the selected-lines button");
    let (_, patch, _) = take_hunk_write(&mut rt, "/git/unstage-hunk");
    assert_eq!(patch, "--- a/src/a.rs\n+++ b/src/a.rs\n@@ -1,3 +1,2 @@\n ctx1\n-old one\n new one\n");
}

#[test]
fn a_selection_in_one_hunk_leaves_every_hunk_button_enabled() {
    let mut rt = runtime_with_diff(TWO_HUNK_DIFF, false);
    select(&mut rt, LineRef::new(Side::New, 2));
    let mut hunks: Vec<String> = rt.elements().iter().filter_map(|e| e.key.clone()).filter(|k| k.starts_with("git-hunk-")).collect();
    hunks.sort();
    assert_eq!(hunks.len(), 2);
    assert!(hunks.iter().all(|k| focusable(&rt, k)), "both Stage hunk buttons stay enabled");
    let lines: Vec<String> = rt.elements().iter().filter_map(|e| e.key.clone()).filter(|k| k.starts_with("git-lines-")).collect();
    assert_eq!(lines.len(), 1, "only the selected hunk offers selected lines: {lines:?}");
}

#[test]
fn side_by_side_offers_no_selected_lines() {
    let mut rt = runtime_with_diff(TWO_HUNK_DIFF, false);
    press_split(&mut rt);
    select(&mut rt, LineRef::new(Side::New, 2));
    assert_eq!(key_starting(&rt, "git-lines-"), None);
    let hunks: std::collections::BTreeSet<String> = rt.elements().into_iter().filter(|e| !e.exiting).filter_map(|e| e.key).filter(|k| k.starts_with("git-hunk-")).collect();
    assert_eq!(hunks.len(), 2, "whole-hunk actions stay: {hunks:?}");
}

fn texts(rt: &Runtime<State>) -> Vec<String> {
    rt.elements().into_iter().filter(|e| !e.exiting).filter_map(|e| e.text).collect()
}

#[test]
fn an_empty_diff_shows_react_no_diff_available_card() {
    let rt = runtime_with_diff("", false);
    let shown = texts(&rt);
    assert!(shown.iter().any(|t| t == "No diff available"), "{shown:?}");
    assert!(shown.iter().any(|t| t == crate::git_diff_pane::EMPTY_DETAIL), "{shown:?}");
    assert!(!shown.iter().any(|t| t == "No changes to show"));
}

#[test]
fn a_failed_load_shows_couldnt_load_this_diff_with_the_reason_and_a_retry() {
    let mut rt = crate::tests::runtime_at((1280.0, 800.0));
    for call in 7..=10 {
        rt.state.apply(read_reply(call, Value::Null));
    }
    rt.state.now = 1.0;
    rt.state.git_tick();
    answer_all(&mut rt.state, host);
    rt.state.git_open_diff("src/a.rs".into(), false);
    rt.state.git_tick();
    let at = rt.state.session.git.unsent.iter().position(|(_, route)| route.path == "/git/diff").expect("the open tab reads its diff");
    let (task, _) = rt.state.session.git.unsent.remove(at);
    rt.state.git_replied(task, Err(client::http::HttpError::Refused { status: 500, code: "GIT_ERROR".into(), message: "bad object".into() }));
    rt.state.git_tick();
    rt.invalidate();
    rt.frame(0.05);
    rt.frame(0.066);
    let shown = texts(&rt);
    assert!(shown.iter().any(|t| t == "Couldn't load this diff."), "{shown:?}");
    assert!(shown.iter().any(|t| t.contains("bad object")), "{shown:?}");
    let retry = key_starting(&rt, "diff-retry-").expect("a Retry button");
    tap(&mut rt, &retry);
    assert!(rt.state.session.git.unsent.iter().any(|(_, route)| route.path == "/git/diff"), "Retry reads the diff again");
}

#[test]
fn the_header_names_the_side_and_carries_the_inline_and_split_track() {
    let mut rt = runtime_with_diff(TWO_HUNK_DIFF, false);
    let shown = texts(&rt);
    assert!(shown.iter().any(|t| t == "Working tree"), "{shown:?}");
    assert!(shown.iter().any(|t| t == "+2 \u{2212}2"), "React's +added \u{2212}removed: {shown:?}");
    let labels: Vec<String> = rt.elements().into_iter().filter(|e| e.key.as_deref().is_some_and(|k| k.starts_with("diff-mode-"))).filter_map(|e| e.label).collect();
    assert!(labels.iter().any(|l| l == "Inline") && labels.iter().any(|l| l == "Split"), "{labels:?}");
    press_split(&mut rt);
    assert_eq!(modes(&rt.state), [DiffMode::Split]);
}
