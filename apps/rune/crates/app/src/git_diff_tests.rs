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
    rt.elements().iter().find_map(|e| {
        e.key
            .as_ref()
            .filter(|k| k.starts_with(prefix) && !e.exiting)
            .cloned()
    })
}

/// The `git/diff-view-mode` store calls sent so far: call id, kind and payload.
fn mode_calls(s: &State) -> Vec<(u64, WsRequestType, Value)> {
    s.sync
        .sent
        .iter()
        .filter_map(|command| match command {
            Command::Call {
                call,
                kind,
                payload,
                ..
            } if payload["key"]
                .as_str()
                .is_some_and(|k| k.ends_with("/git/diff-view-mode")) =>
            {
                Some((*call, *kind, payload.clone()))
            }
            _ => None,
        })
        .collect()
}

fn modes(s: &State) -> Vec<DiffMode> {
    s.git
        .diff_views
        .values()
        .map(|diff| diff.view.mode())
        .collect()
}

fn select(rt: &mut Runtime<State>, at: LineRef) {
    for diff in rt.state.git.diff_views.values_mut() {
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

fn focusable(rt: &Runtime<State>, key: &str) -> bool {
    rt.elements()
        .iter()
        .find(|e| e.key.as_deref() == Some(key))
        .is_some_and(|e| e.focusable)
}

#[test]
fn the_layout_toggle_switches_every_diff_and_saves_the_choice() {
    let mut rt = runtime_with_diff(TWO_HUNK_DIFF, false);
    let toggle = key_starting(&rt, "diff-mode-").expect("layout toggle");
    tap(&mut rt, &toggle);
    assert_eq!(modes(&rt.state), [DiffMode::Split]);
    let (_, kind, payload) = mode_calls(&rt.state).pop().expect("the layout is written");
    assert_eq!(kind, WsRequestType::StoreWrite);
    assert_eq!(payload["value"]["data"], json!("split"));
    tap(&mut rt, &toggle);
    assert_eq!(modes(&rt.state), [DiffMode::Unified]);
    assert_eq!(
        mode_calls(&rt.state).pop().expect("written again").2["value"]["data"],
        json!("inline")
    );
}

#[test]
fn the_side_by_side_layout_survives_a_diff_refresh() {
    let mut rt = runtime_with_diff(TWO_HUNK_DIFF, false);
    press(&mut rt, "diff-mode-", "layout toggle");
    press(&mut rt, "git-hunk-", "a hunk button");
    let (task, _, _) = take_hunk_write(&mut rt, "/git/stage-hunk");
    rt.state.git_replied(task, Ok(Value::Null));
    for _ in 0..3 {
        answer_all(&mut rt.state, |path| {
            if path == "/git/diff" {
                json!(ONE_HUNK_DIFF)
            } else {
                host(path)
            }
        });
        rt.state.git_tick();
    }
    let texts: Vec<&str> = rt
        .state
        .git
        .diff_views
        .values()
        .map(|diff| diff.text.as_str())
        .collect();
    assert_eq!(
        texts,
        [ONE_HUNK_DIFF],
        "the view was rebuilt from the refreshed diff"
    );
    assert_eq!(modes(&rt.state), [DiffMode::Split]);
}

#[test]
fn a_saved_side_by_side_layout_is_read_once_and_shown() {
    let mut rt = runtime_with_diff(TWO_HUNK_DIFF, false);
    let calls = mode_calls(&rt.state);
    assert_eq!(calls.len(), 1, "one read as the first diff shows");
    let (call, kind, _) = calls[0].clone();
    assert_eq!(kind, WsRequestType::StoreRead);
    rt.state
        .apply(read_reply(call, json!({ "_version": 1, "data": "split" })));
    assert_eq!(modes(&rt.state), [DiffMode::Split]);
    assert_eq!(
        rt.state.git.diff_mode.mode,
        DiffMode::Split,
        "new diff views take it"
    );
    rt.state.git_tick();
    assert_eq!(mode_calls(&rt.state).len(), 1, "never read again");
}

#[test]
fn a_toggle_before_the_read_lands_wins() {
    let mut rt = runtime_with_diff(TWO_HUNK_DIFF, false);
    let (call, _, _) = mode_calls(&rt.state)[0].clone();
    press(&mut rt, "diff-mode-", "layout toggle");
    rt.state
        .apply(read_reply(call, json!({ "_version": 1, "data": "inline" })));
    assert_eq!(modes(&rt.state), [DiffMode::Split]);
}

#[test]
fn selected_lines_get_their_own_button_that_sends_only_those_lines() {
    let mut rt = runtime_with_diff(TWO_HUNK_DIFF, false);
    select(&mut rt, LineRef::new(Side::New, 2));
    let lines = key_starting(&rt, "git-lines-").expect("the selected-lines button");
    assert!(lines.ends_with("-0"), "on the selected hunk: {lines}");
    let button = rt
        .elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some(lines.as_str()))
        .expect("button");
    assert_eq!(button.label.as_deref(), Some("Stage selected lines"));
    assert!(
        rt.elements()
            .iter()
            .any(|e| e.text.as_deref() == Some("STAGE SELECTED (1)")),
        "React's visible count"
    );
    tap(&mut rt, &lines);
    let (_, patch, _) = take_hunk_write(&mut rt, "/git/stage-hunk");
    assert_eq!(
        patch,
        "--- a/src/a.rs\n+++ b/src/a.rs\n@@ -1,2 +1,3 @@\n ctx1\n old one\n+new one\n"
    );
    assert!(
        rt.state
            .git
            .diff_views
            .values()
            .all(|diff| diff.view.selection().is_none()),
        "an apply clears the selection"
    );
}

#[test]
fn selected_lines_unstage_only_those_lines() {
    let mut rt = runtime_with_diff(TWO_HUNK_DIFF, true);
    select(&mut rt, LineRef::new(Side::Old, 2));
    press(&mut rt, "git-lines-", "the selected-lines button");
    let (_, patch, _) = take_hunk_write(&mut rt, "/git/unstage-hunk");
    assert_eq!(
        patch,
        "--- a/src/a.rs\n+++ b/src/a.rs\n@@ -1,3 +1,2 @@\n ctx1\n-old one\n new one\n"
    );
}

#[test]
fn a_selection_in_one_hunk_leaves_every_hunk_button_enabled() {
    let mut rt = runtime_with_diff(TWO_HUNK_DIFF, false);
    select(&mut rt, LineRef::new(Side::New, 2));
    let mut hunks: Vec<String> = rt
        .elements()
        .iter()
        .filter_map(|e| e.key.clone())
        .filter(|k| k.starts_with("git-hunk-"))
        .collect();
    hunks.sort();
    assert_eq!(hunks.len(), 2);
    assert!(
        hunks.iter().all(|k| focusable(&rt, k)),
        "both Stage hunk buttons stay enabled"
    );
    let lines: Vec<String> = rt
        .elements()
        .iter()
        .filter_map(|e| e.key.clone())
        .filter(|k| k.starts_with("git-lines-"))
        .collect();
    assert_eq!(
        lines.len(),
        1,
        "only the selected hunk offers selected lines: {lines:?}"
    );
}

#[test]
fn side_by_side_offers_no_selected_lines() {
    let mut rt = runtime_with_diff(TWO_HUNK_DIFF, false);
    press(&mut rt, "diff-mode-", "layout toggle");
    select(&mut rt, LineRef::new(Side::New, 2));
    assert_eq!(key_starting(&rt, "git-lines-"), None);
    let hunks: std::collections::BTreeSet<String> = rt
        .elements()
        .into_iter()
        .filter(|e| !e.exiting)
        .filter_map(|e| e.key)
        .filter(|k| k.starts_with("git-hunk-"))
        .collect();
    assert_eq!(hunks.len(), 2, "whole-hunk actions stay: {hunks:?}");
}
