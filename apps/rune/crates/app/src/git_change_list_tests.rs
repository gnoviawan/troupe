//! The Changes list's multi-selection (`use-git-selection.ts`) through the headless runtime:
//! Shift and Cmd/Ctrl clicks, the selected rows' look, the section header's count, and the
//! row actions acting on the whole selection.

use rune::{Mods, PhysicalInput, Runtime};
use serde_json::{Value, json};

use crate::State;
use crate::git_tests::host;
use crate::tests::{present, read_reply, tap};

fn status(path: &str) -> Value {
    match path {
        "/git/status" => json!([
            { "path": "a.rs", "status": "modified", "staged": false },
            { "path": "b.rs", "status": "modified", "staged": false },
            { "path": "c.rs", "status": "modified", "staged": false },
            { "path": "d.rs", "status": "untracked", "staged": false },
            { "path": "s.rs", "status": "added", "staged": true },
            { "path": "t.rs", "status": "added", "staged": true }
        ]),
        p => host(p),
    }
}

/// The side panel's Changes list on `/w/alpha`, answered with four unstaged and two staged files.
fn changes() -> Runtime<State> {
    let mut rt = crate::tests::runtime_at((1280.0, 800.0));
    for call in 7..=10 {
        rt.state.apply(read_reply(call, Value::Null));
    }
    rt.state.now = 1.0;
    rt.state.git_tick();
    crate::git_tests::answer_all(&mut rt.state, status);
    rt.invalidate();
    rt.frame(0.05);
    tap(&mut rt, "tool-strip-changes");
    assert!(present(&rt, "git-unstaged-a.rs"));
    rt
}

fn frames(rt: &mut Runtime<State>) {
    rt.invalidate();
    rt.frame(0.016);
    rt.frame(0.032);
}

fn hold(rt: &mut Runtime<State>, mods: Mods) {
    rt.physical_input(PhysicalInput::Modifiers(mods));
}

fn click(rt: &mut Runtime<State>, key: &str, mods: Mods) {
    hold(rt, mods);
    tap(rt, key);
    hold(rt, Mods::default());
}

fn shift() -> Mods {
    Mods { shift: true, ..Mods::default() }
}

fn cmd() -> Mods {
    Mods { cmd: true, ctrl: !cfg!(target_os = "macos"), ..Mods::default() }
}

fn header_text(rt: &Runtime<State>, needle: &str) -> bool {
    rt.elements().iter().any(|e| e.text.as_deref().is_some_and(|t| t.contains(needle)))
}

/// The paths of the writes to `route` in flight, answering each until none is left.
fn written(rt: &mut Runtime<State>, route: &str) -> Vec<String> {
    let mut paths = Vec::new();
    while !rt.state.session.git.unsent.is_empty() {
        let calls = std::mem::take(&mut rt.state.session.git.unsent);
        for (task, request) in calls {
            if request.path == route {
                paths.push(request.body.as_ref().and_then(|b| b["path"].as_str()).unwrap_or_default().to_owned());
            }
            let reply = status(&request.path);
            rt.state.git_replied(task, Ok(reply));
        }
    }
    paths.sort();
    paths
}

#[test]
fn shift_click_selects_a_range_and_the_header_counts_it() {
    let mut rt = changes();
    tap(&mut rt, "git-unstaged-a.rs");
    click(&mut rt, "git-unstaged-c.rs", shift());
    assert!(header_text(&rt, "\u{b7} 3 selected"), "the Changes header counts the selection");
    assert_eq!(rt.state.session.git.cache.selected_file.as_deref(), Some("c.rs"), "the selected file follows the last row clicked");
    let diff_tabs: Vec<String> = model::workspace::leaves(rt.state.session.workspace.root())
        .into_iter()
        .flat_map(|l| l.tabs.iter())
        .filter_map(|t| match t {
            model::workspace::Tab::Diff { path, .. } => Some(path.clone()),
            _ => None,
        })
        .collect();
    assert_eq!(diff_tabs, ["a.rs"], "only the plain click opened a Diff tab");
}

#[test]
fn cmd_click_toggles_rows() {
    let mut rt = changes();
    tap(&mut rt, "git-unstaged-a.rs");
    click(&mut rt, "git-unstaged-c.rs", cmd());
    click(&mut rt, "git-unstaged-d.rs", cmd());
    assert!(header_text(&rt, "\u{b7} 3 selected"));
    click(&mut rt, "git-unstaged-c.rs", cmd());
    assert!(header_text(&rt, "\u{b7} 2 selected"), "a second Cmd-click takes the row out");
    tap(&mut rt, "git-stage-a.rs");
    assert_eq!(written(&mut rt, "/git/stage"), ["a.rs", "d.rs"]);
}

#[test]
fn a_plain_click_selects_one_row_again() {
    let mut rt = changes();
    tap(&mut rt, "git-unstaged-a.rs");
    click(&mut rt, "git-unstaged-c.rs", shift());
    assert!(header_text(&rt, "\u{b7} 3 selected"));
    tap(&mut rt, "git-unstaged-b.rs");
    assert!(!header_text(&rt, "selected"), "one selected row shows no count");
    tap(&mut rt, "git-stage-a.rs");
    assert_eq!(written(&mut rt, "/git/stage"), ["a.rs"]);
}

#[test]
fn a_selected_rows_stage_stages_the_selection_then_clears_it() {
    let mut rt = changes();
    tap(&mut rt, "git-unstaged-a.rs");
    click(&mut rt, "git-unstaged-c.rs", shift());
    tap(&mut rt, "git-stage-b.rs");
    assert_eq!(written(&mut rt, "/git/stage"), ["a.rs", "b.rs", "c.rs"]);
    frames(&mut rt);
    assert!(!header_text(&rt, "selected"), "a landed stage clears the selection");
}

#[test]
fn a_row_outside_the_selection_stages_alone() {
    let mut rt = changes();
    tap(&mut rt, "git-unstaged-a.rs");
    click(&mut rt, "git-unstaged-b.rs", shift());
    tap(&mut rt, "git-stage-d.rs");
    assert_eq!(written(&mut rt, "/git/stage"), ["d.rs"]);
}

#[test]
fn the_staged_section_unstages_its_selection() {
    let mut rt = changes();
    tap(&mut rt, "git-staged-s.rs");
    click(&mut rt, "git-staged-t.rs", shift());
    let counts: Vec<String> = rt.elements().into_iter().filter_map(|e| e.text).filter(|t| t.contains("selected")).collect();
    assert_eq!(counts, ["\u{b7} 2 selected"], "only the Staged header counts the selection");
    tap(&mut rt, "git-unstage-s.rs");
    assert_eq!(written(&mut rt, "/git/unstage"), ["s.rs", "t.rs"]);
}

#[test]
fn a_selected_rows_discard_names_the_whole_selection() {
    let mut rt = changes();
    tap(&mut rt, "git-unstaged-b.rs");
    click(&mut rt, "git-unstaged-d.rs", cmd());
    tap(&mut rt, "git-discard-d.rs");
    assert_eq!(rt.state.session.git.discard, ["b.rs", "d.rs"], "the confirm names the selection");
    rt.state.git_confirm_discard();
    assert_eq!(written(&mut rt, "/git/discard"), ["b.rs", "d.rs"]);
    frames(&mut rt);
    assert!(!header_text(&rt, "selected"), "a landed discard clears the selection");
}

#[test]
fn a_failed_stage_keeps_the_selection() {
    let mut rt = changes();
    tap(&mut rt, "git-unstaged-a.rs");
    click(&mut rt, "git-unstaged-b.rs", shift());
    tap(&mut rt, "git-stage-a.rs");
    let calls = std::mem::take(&mut rt.state.session.git.unsent);
    for (task, request) in calls {
        let reply = if request.path == "/git/stage" { Err(client::http::HttpError::Network("lost".into())) } else { Ok(status(&request.path)) };
        rt.state.git_replied(task, reply);
    }
    crate::git_tests::answer_all(&mut rt.state, status);
    frames(&mut rt);
    assert!(header_text(&rt, "\u{b7} 2 selected"), "the selection stays for a retry");
}

#[test]
fn the_side_panel_and_a_git_tab_keep_selections_of_their_own() {
    let mut rt = changes();
    tap(&mut rt, "git-unstaged-a.rs");
    click(&mut rt, "git-unstaged-b.rs", shift());
    rt.state.session.workspace.step(model::workspace::Event::AddGitTab("/w/alpha".into(), None));
    frames(&mut rt);
    // A plain click in the Git tab selects there, and leaves the panel's selection alone.
    tap(&mut rt, "git-tab-unstaged-c.rs");
    tap(&mut rt, "git-stage-a.rs");
    assert_eq!(written(&mut rt, "/git/stage"), ["a.rs", "b.rs"], "the panel stages its own selection");
}

/// Answers `/git/unstage` of `fail` with an error and `/git/status` with `after`.
fn settle_unstage(rt: &mut Runtime<State>, fail: &str, after: Value) -> Vec<String> {
    let mut sent = Vec::new();
    while !rt.state.session.git.unsent.is_empty() {
        let calls = std::mem::take(&mut rt.state.session.git.unsent);
        for (task, request) in calls {
            let path = request.body.as_ref().and_then(|b| b["path"].as_str()).unwrap_or_default().to_owned();
            let reply = match request.path.as_str() {
                "/git/unstage" => {
                    sent.push(path.clone());
                    if path == fail { Err(client::http::HttpError::Network("lost".into())) } else { Ok(Value::Null) }
                }
                "/git/status" => Ok(after.clone()),
                p => Ok(status(p)),
            };
            rt.state.git_replied(task, reply);
        }
    }
    sent.sort();
    sent
}

#[test]
fn a_retry_after_a_partial_unstage_sends_only_the_rows_still_staged() {
    let mut rt = changes();
    tap(&mut rt, "git-staged-s.rs");
    click(&mut rt, "git-staged-t.rs", shift());
    tap(&mut rt, "git-unstage-s.rs");
    // `s.rs` leaves the index, `t.rs` fails: the selection stays for the retry.
    let after = json!([
        { "path": "s.rs", "status": "untracked", "staged": false },
        { "path": "t.rs", "status": "added", "staged": true }
    ]);
    assert_eq!(settle_unstage(&mut rt, "t.rs", after.clone()), ["s.rs", "t.rs"]);
    frames(&mut rt);
    tap(&mut rt, "git-unstage-t.rs");
    assert_eq!(settle_unstage(&mut rt, "", after), ["t.rs"], "the row that already left the section is not sent again");
}

/// The words of the empty Changes list after `/git/status` failed with `error`, or found nothing.
fn empty_list(error: Option<&str>) -> Vec<String> {
    let mut rt = crate::tests::runtime_at((1280.0, 800.0));
    for call in 7..=10 {
        rt.state.apply(read_reply(call, Value::Null));
    }
    rt.state.now = 1.0;
    rt.state.git_tick();
    while !rt.state.session.git.unsent.is_empty() {
        for (task, route) in std::mem::take(&mut rt.state.session.git.unsent) {
            let reply = match (route.path.as_str(), error) {
                ("/git/status", Some(message)) => {
                    Err(client::http::HttpError::Refused { status: 500, code: "GIT_FAILED".into(), message: message.into() })
                }
                ("/git/status", None) => Ok(json!([])),
                (path, _) => Ok(host(path)),
            };
            rt.state.git_replied(task, reply);
        }
    }
    rt.invalidate();
    rt.frame(0.05);
    tap(&mut rt, "tool-strip-changes");
    rt.frame(1.0);
    assert!(present(&rt, "side-panel-changes"), "the Changes panel is open");
    rt.elements().into_iter().filter(|e| !e.exiting).filter_map(|e| e.text).collect()
}

/// "No changes" is an answer people act on. When the status could not be read, the list must say that instead.
#[test]
fn a_failed_status_read_does_not_look_like_a_clean_tree() {
    const CLEAN: &str = "No changes detected";
    const NO_REPO: &str = "This folder is not a git repository.";
    let failed = "Couldn't read changes: index file is corrupt";
    for (error, expected) in [
        (None, CLEAN),
        (Some("index file is corrupt"), failed),
        (Some("fatal: not a git repository (or any of the parent directories)"), NO_REPO),
    ] {
        let shown = empty_list(error);
        for line in [CLEAN, NO_REPO, failed] {
            assert_eq!(shown.iter().any(|t| t == line), line == expected, "{error:?}: {line:?} in {shown:?}");
        }
    }
}
