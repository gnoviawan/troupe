//! The read-only server gate on Git writes (`*.write-gate.test.tsx`): every control is off
//! with the single reason, and every handler refuses on its own, so a key never gets past a
//! disabled button.

use rune::Runtime;
use serde_json::Value;

use crate::State;
use crate::first_run::Gate;
use crate::git::*;
use crate::git_tests::{TWO_HUNK_DIFF, answer_all, host, runtime_with_diff};
use crate::tests::{present, read_reply, tap};

pub(crate) fn read_only(s: &mut State) {
    s.first_run.gate = Gate::Ok;
    s.first_run.writes = model::setup::Writes::Refused;
}

/// `expectWriteGated`: the control is inert and one of its ancestors carries the reason.
pub(crate) fn assert_write_gated(rt: &Runtime<State>, key: &str) {
    let elements = rt.elements();
    let at = elements.iter().position(|e| e.key.as_deref() == Some(key) && !e.exiting).unwrap_or_else(|| panic!("no element keyed {key}"));
    assert!(elements[at].inert, "{key} is inert");
    let mut up = elements[at].parent;
    while let Some(i) = up {
        if elements[i].help.as_deref() == Some(ui::READ_ONLY_SERVER_REASON) {
            return;
        }
        up = elements[i].parent;
    }
    panic!("{key} has no ancestor carrying the read-only reason");
}

/// `expectNotWriteGated`: no ancestor carries the reason.
pub(crate) fn assert_not_write_gated(rt: &Runtime<State>, key: &str) {
    let elements = rt.elements();
    let at = elements.iter().position(|e| e.key.as_deref() == Some(key) && !e.exiting).unwrap_or_else(|| panic!("no element keyed {key}"));
    assert!(!elements[at].inert, "{key} is not inert");
    let mut up = elements[at].parent;
    while let Some(i) = up {
        assert_ne!(elements[i].help.as_deref(), Some(ui::READ_ONLY_SERVER_REASON), "{key} sits in a write gate");
        up = elements[i].parent;
    }
}

fn hunk_keys(rt: &Runtime<State>) -> Vec<String> {
    let keys: std::collections::BTreeSet<String> = rt.elements().into_iter().filter(|e| !e.exiting).filter_map(|e| e.key).filter(|k| k.starts_with("git-hunk-")).collect();
    keys.into_iter().collect()
}

fn git_tab(refused: bool) -> Runtime<State> {
    let mut rt = crate::tests::runtime_at((1280.0, 800.0));
    for call in 7..=10 {
        rt.state.apply(read_reply(call, Value::Null));
    }
    if refused {
        read_only(&mut rt.state);
    }
    rt.state.now = 1.0;
    rt.state.git_tick();
    answer_all(&mut rt.state, host);
    rt.state.session.workspace.step(model::workspace::Event::AddGitTab("/w/alpha".into(), None));
    rt.invalidate();
    rt.frame(0.05);
    rt.frame(0.066);
    rt
}


#[test]
fn a_read_only_server_refuses_every_git_write_handler() {
    let mut rt = git_tab(true);
    let s = &mut rt.state;
    s.session.git.dialog_cwd = Some("/w/alpha".into());
    s.session.git.discard = vec!["src/a.rs".into()];
    s.session.git.pending_branch = Some("main".into());
    s.session.git.new_branch = rune::TextEdit::new("topic");
    s.session.git.summary = rune::TextEdit::new("msg");
    s.git_index(true, "/w/alpha".into(), vec!["src/a.rs".into()], None);
    s.git_index(false, "/w/alpha".into(), vec!["src/a.rs".into()], None);
    s.git_stage_hunk("/w/alpha".into(), "src/a.rs".into(), "patch".into());
    s.git_unstage_hunk("/w/alpha".into(), "src/a.rs".into(), "patch".into());
    s.git_request_discard("/w/alpha".into(), vec!["src/a.rs".into()]);
    s.git_confirm_discard();
    s.git_chat_discard("chat".into(), "/w/alpha".into(), "/w/alpha".into(), vec!["src/a.rs".into()]);
    s.git_commit_in("/w/alpha", false);
    s.git_commit_in("/w/alpha", true);
    s.git_push("/w/alpha".into());
    s.git_switch_branch("/w/alpha".into(), "main".into());
    s.git_execute_switch(true);
    s.git_execute_switch(false);
    s.git_create_branch();
    s.git_open_dialog("/w/alpha".into(), CREATE_BRANCH);
    s.git_open_dialog("/w/alpha".into(), STASH_DIALOG);
    s.git_stash_save();
    s.git_stash("/w/alpha".into(), StashOp::Apply, 0);
    s.git_stash("/w/alpha".into(), StashOp::Pop, 0);
    s.git_stash("/w/alpha".into(), StashOp::Drop, 0);
    assert!(s.session.git.unsent.is_empty(), "no call went out: {:?}", s.session.git.unsent.iter().map(|(_, r)| r.path.clone()).collect::<Vec<_>>());
    assert!(!s.session.git.mutating && !s.session.git.committing && !s.session.git.pushing, "no write started");
    assert!(!s.overlays.is_open(DISCARD_CONFIRM) && !s.overlays.is_open(CREATE_BRANCH) && !s.overlays.is_open(STASH_DIALOG));
}

#[test]
fn an_admitting_server_still_runs_the_same_writes() {
    let mut rt = git_tab(false);
    let s = &mut rt.state;
    s.git_index(true, "/w/alpha".into(), vec!["src/a.rs".into()], None);
    assert!(s.session.git.unsent.iter().any(|(_, r)| r.path == "/git/stage"), "stage goes out");
    assert!(s.session.git.mutating);
}

#[test]
fn the_summary_fields_enter_key_cannot_commit_on_a_read_only_server() {
    let mut rt = git_tab(true);
    rt.state.session.git.summary = rune::TextEdit::new("msg");
    rt.state.git_draft_mut("/w/alpha").0.text = "msg".into();
    // `onSubmit` of the summary field is `git_commit_in`.
    rt.state.git_commit_in("/w/alpha", false);
    assert!(!rt.state.session.git.committing);
    assert!(rt.state.session.git.unsent.is_empty());
}

#[test]
fn the_git_tab_controls_are_off_with_the_reason_on_a_read_only_server() {
    let rt = git_tab(true);
    for key in ["git-tab-commit", "git-tab-push", "git-tab-stage-src/a.rs", "git-tab-discard-src/a.rs", "git-tab-stage-all", "git-tab-discard-all"] {
        assert_write_gated(&rt, key);
    }
}

#[test]
fn the_git_tab_controls_stay_unwrapped_when_writes_are_admitted() {
    let rt = git_tab(false);
    for key in ["git-tab-commit", "git-tab-push", "git-tab-stage-src/a.rs", "git-tab-discard-src/a.rs", "git-tab-stage-all", "git-tab-discard-all"] {
        assert_not_write_gated(&rt, key);
    }
}

#[test]
fn a_gated_stage_button_does_nothing_when_tapped() {
    let mut rt = git_tab(true);
    tap(&mut rt, "git-tab-stage-src/a.rs");
    assert!(rt.state.session.git.unsent.is_empty());
    assert!(!rt.state.session.git.mutating);
}

#[test]
fn the_hunk_buttons_are_off_with_the_reason_on_a_read_only_server() {
    let mut rt = runtime_with_diff(TWO_HUNK_DIFF, false);
    read_only(&mut rt.state);
    rt.invalidate();
    rt.frame(0.1);
    rt.frame(0.116);
    let keys = hunk_keys(&rt);
    assert_eq!(keys.len(), 2);
    for key in &keys {
        assert_write_gated(&rt, key);
    }
    tap(&mut rt, &keys[0]);
    assert!(!rt.state.session.git.unsent.iter().any(|(_, r)| r.path == "/git/stage-hunk"), "a gated hunk press sends nothing");
}

#[test]
fn the_hunk_buttons_stay_unwrapped_when_writes_are_admitted() {
    let rt = runtime_with_diff(TWO_HUNK_DIFF, false);
    let keys = hunk_keys(&rt);
    assert_eq!(keys.len(), 2);
    for key in &keys {
        assert_not_write_gated(&rt, key);
    }
    assert!(present(&rt, &keys[0]));
}
