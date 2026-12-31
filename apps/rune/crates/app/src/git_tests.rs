use rune::Runtime;
use serde_json::{Value, json};

use crate::State;
use crate::git::*;
use crate::tests::{connected, projects_frame, read_reply, runtime_with};

/// A live state on project alpha (`/w/alpha`), with the first refresh's calls answered.
pub(crate) fn on_alpha() -> State {
    let mut s = connected();
    s.apply(read_reply(2, Value::Null));
    s.apply(read_reply(3, Value::Null));
    s.apply(projects_frame());
    for call in 4..=10 {
        s.apply(read_reply(call, Value::Null));
    }
    assert!(s.session.workspace.record().is_some(), "alpha's tree is on screen");
    s.now = 1.0;
    s.git_tick();
    s
}

/// The routes the driver sent since the last call, oldest first.
fn sent(s: &mut State) -> Vec<String> {
    s.session.git.unsent.drain(..).map(|(_, route)| route.path).collect()
}

/// Answers every call in flight with `answer(path)`, until none is left.
pub(crate) fn answer_all(s: &mut State, answer: impl Fn(&str) -> Value) -> Vec<String> {
    let mut paths = Vec::new();
    while !s.session.git.unsent.is_empty() {
        let calls = std::mem::take(&mut s.session.git.unsent);
        for (task, route) in calls {
            let reply = answer(&route.path);
            paths.push(route.path);
            s.git_replied(task, Ok(reply));
        }
    }
    paths
}

pub(crate) const TWO_HUNK_DIFF: &str = "diff --git a/src/a.rs b/src/a.rs\n--- a/src/a.rs\n+++ b/src/a.rs\n@@ -1,2 +1,2 @@\n ctx1\n-old one\n+new one\n@@ -10,2 +11,2 @@\n ctx2\n-old two\n+new two\n";

/// A rendered workspace with `src/a.rs`'s diff open and answered.
pub(crate) fn runtime_with_diff(diff: &str, staged: bool) -> Runtime<State> {
    let mut rt = crate::tests::runtime_at((1280.0, 800.0));
    for call in 7..=10 {
        rt.state.apply(read_reply(call, Value::Null));
    }
    rt.state.now = 1.0;
    rt.state.git_tick();
    answer_all(&mut rt.state, host);
    rt.state.git_open_diff("src/a.rs".into(), staged);
    rt.state.git_tick();
    let at = rt.state.session.git.unsent.iter().position(|(_, route)| route.path == "/git/diff").expect("the open tab reads its diff");
    let (task, _) = rt.state.session.git.unsent.remove(at);
    rt.state.git_replied(task, Ok(json!(diff)));
    rt.state.git_tick();
    rt.invalidate();
    rt.frame(0.05);
    rt.frame(0.066);
    rt
}

fn hunk_keys(rt: &Runtime<State>) -> Vec<String> {
    let mut keys: Vec<String> = rt
        .elements()
        .iter()
        .filter_map(|e| e.key.as_deref())
        .filter(|key| key.starts_with("git-hunk-"))
        .map(str::to_owned)
        .collect();
    keys.sort();
    keys
}

pub(crate) fn take_hunk_write(rt: &mut Runtime<State>, path: &str) -> (u64, String, Option<String>) {
    let at = rt.state.session.git.unsent.iter().position(|(_, route)| route.path == path).unwrap_or_else(|| panic!("a {path} write"));
    let (task, route) = rt.state.session.git.unsent.remove(at);
    let patch = route.body.clone().expect("a hunk patch body")["hunkPatch"].as_str().expect("a text patch").to_owned();
    (task, patch, route.command_id)
}

fn context(branch: &str, staged: u32) -> Value {
    json!({ "branch": branch, "hasUpstream": true, "ahead": 0, "behind": 0, "stagedCount": staged, "hasHead": true, "lastSubject": "last", "lastBody": "" })
}

pub(crate) fn host(path: &str) -> Value {
    match path {
        "/git/status" => json!([{ "path": "src/a.rs", "status": "modified", "staged": false }, { "path": "b.md", "status": "untracked", "staged": false }]),
        "/git/commit-context" => context("feature/login", 1),
        "/git/log" => json!([{ "hash": "abc123" }]),
        "/git/diff-stat" => json!({ "added": 2, "removed": 1 }),
        p if p.starts_with("/git/branch-list") => json!(["main", "feature/login"]),
        p if p.starts_with("/git/stash-list") => json!([]),
        _ => Value::Null,
    }
}

#[test]
fn the_active_project_reads_its_working_copy_and_names_its_branch() {
    let mut s = on_alpha();
    let paths = answer_all(&mut s, host);
    assert!(paths.contains(&"/git/stash-list?cwd=%2Fw%2Falpha".to_owned()), "{paths:?}");
    assert!(paths.contains(&"/git/status".to_owned()));
    s.git_tick();
    let alpha = s.active_project().unwrap();
    assert_eq!(alpha.client.git_branch.as_deref(), Some("feature/login"));
    assert_eq!(alpha.client.is_git_repo, Some(true));
    assert_eq!(model::git::changed_file_count(&s.session.git.cache, "/w/alpha"), 2);
}

#[test]
fn the_poll_rereads_after_30_seconds_only() {
    let mut s = on_alpha();
    answer_all(&mut s, host);
    s.now = 20.0;
    s.git_tick();
    assert!(sent(&mut s).is_empty());
    s.now = 31.5;
    s.git_tick();
    let paths = sent(&mut s);
    assert!(paths.contains(&"/git/status".to_owned()), "{paths:?}");
}

#[test]
fn staging_a_row_posts_the_stage_then_refreshes() {
    let mut s = on_alpha();
    answer_all(&mut s, host);
    s.git_index(true, "/w/alpha".into(), vec!["src/a.rs".into()], None);
    assert!(s.session.git.mutating);
    let paths = answer_all(&mut s, host);
    assert_eq!(paths[..2], ["/git/stage".to_owned(), "/git/status".to_owned()]);
    assert!(!s.session.git.mutating, "the settle clears the busy flag");
}

#[test]
fn a_commit_sends_the_head_and_clears_the_box() {
    let mut s = on_alpha();
    answer_all(&mut s, host);
    s.session.git.summary = rune::TextEdit::new("fix: login");
    assert!(s.git_can_commit());
    s.git_commit(false);
    let (_, route) = s.session.git.unsent.first().cloned().expect("a commit call");
    assert_eq!(route.path, "/git/commit");
    assert_eq!(route.body.unwrap()["expectedHead"], "abc123");
    answer_all(&mut s, host);
    assert!(s.session.git.summary.text.is_empty());
    assert!(!s.session.git.committing);
}

#[test]
fn a_refused_commit_toasts_the_host_message() {
    let mut s = on_alpha();
    answer_all(&mut s, host);
    s.session.git.summary = rune::TextEdit::new("fix");
    s.git_commit(false);
    let (task, _) = s.session.git.unsent.remove(0);
    s.git_replied(task, Err(client::http::HttpError::Refused { status: 500, code: "GIT_ERROR".into(), message: "hook failed".into() }));
    assert!(s.toasts.visible().iter().any(|t| t.title == "Failed to commit: Error: hook failed"), "{:?}", s.toasts.visible());
    assert_eq!(s.session.git.summary.text, "fix", "the draft stays");
}

#[test]
fn switching_with_changes_asks_first_and_stash_switch_pops_after() {
    let mut s = on_alpha();
    answer_all(&mut s, host);
    s.git_switch_branch("/w/alpha".into(), "main".into());
    assert!(s.overlays.is_open(SWITCH_BRANCH));
    assert!(s.session.git.unsent.is_empty());
    s.git_execute_switch(true);
    let paths = answer_all(&mut s, host);
    let order: Vec<&str> = paths.iter().map(String::as_str).filter(|p| ["/git/stash-save", "/git/branch-switch", "/git/stash-pop"].contains(p)).collect();
    assert_eq!(order, ["/git/stash-save", "/git/branch-switch", "/git/stash-pop"]);
    assert!(s.toasts.visible().iter().any(|t| t.title == "Switched to branch main and reapplied changes"));
}

#[test]
fn an_open_diff_tab_reads_its_diff_quietly_once() {
    let mut s = on_alpha();
    answer_all(&mut s, host);
    s.git_open_diff("src/a.rs".into(), false);
    s.git_tick();
    s.git_tick();
    let diffs: Vec<_> = s.session.git.unsent.iter().filter(|(_, r)| r.path == "/git/diff").cloned().collect();
    assert_eq!(diffs.len(), 1, "one read in flight");
    let (task, _) = diffs[0].clone();
    s.session.git.unsent.clear();
    s.git_replied(task, Ok(json!("diff --git a/src/a.rs b/src/a.rs\n--- a/src/a.rs\n+++ b/src/a.rs\n@@ -1 +1 @@\n-old\n+new\n")));
    s.git_tick();
    let view = &s.session.git.diff_views.values().next().expect("a built view").view;
    assert_eq!(view.files().len(), 1);
    assert_eq!(view.files()[0].additions(), 1);
}

#[test]
fn the_git_tab_shows_the_changed_file_count_and_the_panel_lists_the_files() {
    let mut rt = crate::tests::runtime_at((1280.0, 800.0));
    for call in 7..=10 {
        rt.state.apply(read_reply(call, Value::Null));
    }
    assert!(rt.state.session.workspace.record().is_some(), "alpha's tree is on screen");
    rt.state.now = 1.0;
    rt.state.git_tick();
    answer_all(&mut rt.state, host);
    rt.state.session.workspace.step(model::workspace::Event::AddGitTab("/w/alpha".into(), None));
    rt.invalidate();
    rt.frame(0.05);
    rt.frame(0.066);
    let badge = rt.elements().iter().find(|e| e.key.as_deref().is_some_and(|k| k.starts_with("tab-badge-"))).map(|e| e.label.clone());
    assert!(badge.is_some(), "the Git tab draws its badge");
    crate::tests::tap(&mut rt, "tool-strip-changes");
    assert!(crate::tests::present(&rt, "git-unstaged-src/a.rs"));
    assert!(crate::tests::present(&rt, "git-unstaged-b.md"));
    crate::tests::tap(&mut rt, "git-unstaged-src/a.rs");
    let opened = model::workspace::leaves(rt.state.session.workspace.root())
        .iter()
        .flat_map(|l| l.tabs.iter())
        .any(|t| matches!(t, model::workspace::Tab::Diff { path, staged: false, .. } if path == "src/a.rs"));
    assert!(opened, "a row click opens its diff tab");
}

#[test]
fn the_git_tab_lists_the_files_and_shows_the_picked_ones_diff_in_place() {
    let mut rt = crate::tests::runtime_at((1280.0, 800.0));
    for call in 7..=10 {
        rt.state.apply(read_reply(call, Value::Null));
    }
    rt.state.now = 1.0;
    rt.state.git_tick();
    answer_all(&mut rt.state, host);
    rt.state.session.workspace.step(model::workspace::Event::AddGitTab("/w/alpha".into(), None));
    rt.invalidate();
    rt.frame(0.05);
    rt.frame(0.066);
    assert!(crate::tests::present(&rt, "git-tab-changes"), "the Git tab has a body");
    assert!(crate::tests::present(&rt, "git-tab-commit-box"), "with the commit composer");
    crate::tests::tap(&mut rt, "git-tab-unstaged-src/a.rs");
    assert_eq!(rt.state.session.git.cache.selected_file.as_deref(), Some("src/a.rs"));
    let diff_tab = model::workspace::leaves(rt.state.session.workspace.root())
        .iter()
        .flat_map(|l| l.tabs.iter())
        .any(|t| matches!(t, model::workspace::Tab::Diff { .. }));
    assert!(!diff_tab, "the Git tab shows the diff beside its list instead of opening a tab");
}

#[test]
fn clicking_the_second_stage_hunk_posts_exactly_that_hunks_patch() {
    let mut rt = runtime_with_diff(TWO_HUNK_DIFF, false);
    let keys = hunk_keys(&rt);
    assert_eq!(keys.len(), 2, "one control per hunk");
    assert!(rt.elements().iter().any(|e| e.label.as_deref() == Some("Stage hunk")), "React's hunk label");
    crate::tests::tap(&mut rt, &keys[1]);
    let (_, patch, command_id) = take_hunk_write(&mut rt, "/git/stage-hunk");
    assert!(patch.starts_with("--- a/src/a.rs\n+++ b/src/a.rs\n"), "{patch}");
    assert!(patch.contains("@@ -10,2 +11,2 @@"), "the clicked hunk, not the first: {patch}");
    assert!(patch.contains("-old two\n+new two"), "{patch}");
    assert!(!patch.contains("-old one"), "only the clicked hunk is sent: {patch}");
    assert!(command_id.is_some(), "hunk writes join the command ledger");
    assert!(rt.state.session.git.mutating, "the write disables another hunk click");
}

#[test]
fn the_staged_side_unstages_the_clicked_hunk() {
    let mut rt = runtime_with_diff(TWO_HUNK_DIFF, true);
    let keys = hunk_keys(&rt);
    assert_eq!(keys.len(), 2);
    assert!(rt.elements().iter().any(|e| e.label.as_deref() == Some("Unstage hunk")), "React's staged-side label");
    crate::tests::tap(&mut rt, &keys[0]);
    let (_, patch, _) = take_hunk_write(&mut rt, "/git/unstage-hunk");
    assert!(patch.contains("@@ -1,2 +1,2 @@"), "{patch}");
    assert!(patch.contains("-old one\n+new one"), "{patch}");
    assert!(!rt.state.session.git.unsent.iter().any(|(_, r)| r.path == "/git/stage-hunk"));
}

#[test]
fn a_stale_hunk_toasts_reacts_failure_without_the_patch() {
    let mut rt = runtime_with_diff(TWO_HUNK_DIFF, false);
    let keys = hunk_keys(&rt);
    crate::tests::tap(&mut rt, &keys[0]);
    let (task, _, _) = take_hunk_write(&mut rt, "/git/stage-hunk");
    rt.state.git_replied(
        task,
        Err(client::http::HttpError::Refused { status: 409, code: "GIT_ERROR".into(), message: "patch does not apply".into() }),
    );
    answer_all(&mut rt.state, host);
    assert!(
        rt.state.toasts.visible().iter().any(|t| t.title == "Failed to stage hunk: Error: patch does not apply"),
        "{:?}",
        rt.state.toasts.visible()
    );
    assert!(!rt.state.toasts.visible().iter().any(|t| t.title.contains("-old one")), "the toast never carries the patch");
}

#[test]
fn picking_another_file_in_the_sheet_drops_the_prior_files_hunks() {
    let mut s = on_alpha();
    answer_all(&mut s, host);
    s.overlays.open(GIT_SHEET);
    s.session.git.diff_views.insert(GIT_SHEET.to_owned(), WorkingDiffView::empty());
    s.git_open_diff("b.md".into(), false);
    assert!(!s.session.git.diff_views.contains_key(GIT_SHEET), "the next file never acts on the prior file's patches");
    assert!(s.session.git.unsent.iter().any(|(_, r)| r.path == "/git/diff"), "the next file's diff is read");
}

#[test]
fn a_binary_diff_shows_no_hunk_control_and_sends_no_hunk_write() {
    let diff = "diff --git a/src/a.rs b/src/a.rs\nindex 1111111..2222222 100644\nBinary files a/src/a.rs and b/src/a.rs differ\n";
    let rt = runtime_with_diff(diff, false);
    assert!(hunk_keys(&rt).is_empty(), "binary files have no hunks to stage");
    assert!(!rt.elements().iter().any(|e| e.label.as_deref() == Some("Stage hunk")));
    assert!(!rt.state.session.git.unsent.iter().any(|(_, r)| r.path == "/git/stage-hunk"));
}

#[test]
fn ledgered_routes_carry_a_command_id() {
    let commit = super::git::tests_request("/git/commit");
    assert!(commit.command_id.is_some_and(|id| !id.is_empty()));
    assert!(super::git::tests_request("/git/status").command_id.is_none());
}

#[test]
fn switching_projects_clears_the_commit_box_amend_and_selection() {
    let mut s = on_alpha();
    answer_all(&mut s, host);
    s.git_toggle_amend();
    assert!(s.session.git.amend);
    assert_eq!(s.session.git.summary.text, "last", "amend fills the last subject");
    s.git_open_diff("src/a.rs".into(), false);
    s.overlays.open(AMEND_CONFIRM);
    s.select_project("p-b");
    s.git_tick();
    assert!(!s.session.git.amend);
    assert!(s.session.git.summary.text.is_empty() && s.session.git.description.text.is_empty());
    assert!(!s.overlays.is_open(AMEND_CONFIRM));
    assert_eq!(s.session.git.cache.selected_file, None);
    s.session.git.unsent.clear();
    s.git_commit(true);
    assert!(!s.session.git.unsent.iter().any(|(_, r)| r.path == "/git/commit"), "nothing to commit in beta");
}

#[test]
fn a_lost_stash_drop_rereads_the_list_and_its_retry_resends_the_same_id() {
    let mut s = on_alpha();
    answer_all(&mut s, host);
    s.git_stash("/w/alpha".into(), StashOp::Drop, 0);
    let (task, first) = s.session.git.unsent.remove(0);
    assert_eq!(first.path, "/git/stash-drop");
    let id = first.command_id.clone().expect("a ledgered drop");
    s.git_replied(task, Err(client::http::HttpError::Network("connection reset".into())));
    assert!(s.session.git.unsent.iter().any(|(_, r)| r.path.starts_with("/git/stash-list")), "the list is read again");
    s.session.git.unsent.clear();
    s.git_stash("/w/alpha".into(), StashOp::Drop, 0);
    let (task, retry) = s.session.git.unsent.remove(0);
    assert_eq!(retry.command_id.as_deref(), Some(id.as_str()), "the host answers the retry from its ledger");
    s.git_replied(task, Ok(Value::Null));
    s.session.git.unsent.clear();
    s.git_stash("/w/alpha".into(), StashOp::Drop, 0);
    let (_, next) = s.session.git.unsent.remove(0);
    assert_ne!(next.command_id.as_deref(), Some(id.as_str()), "a settled id is not reused");
}

#[test]
fn a_fresh_route_never_reuses_an_unresolved_id() {
    let mut s = on_alpha();
    answer_all(&mut s, host);
    s.session.git.summary = rune::TextEdit::new("fix");
    s.git_commit(false);
    let (task, first) = s.session.git.unsent.remove(0);
    s.git_replied(task, Err(client::http::HttpError::Network("lost".into())));
    answer_all(&mut s, host);
    s.session.git.summary = rune::TextEdit::new("fix");
    s.git_commit(false);
    let retry = s.session.git.unsent.iter().find(|(_, r)| r.path == "/git/commit").map(|(_, r)| r.command_id.clone());
    assert!(retry.is_some());
    assert_ne!(retry.unwrap(), first.command_id, "a commit carries content its key cannot name");
}

#[test]
fn a_partly_staged_file_lights_only_the_side_shown() {
    let mut s = on_alpha();
    answer_all(&mut s, |path| match path {
        "/git/status" => json!([{ "path": "src/a.rs", "status": "modified", "staged": true }, { "path": "src/a.rs", "status": "modified", "staged": false }]),
        p => host(p),
    });
    s.git_open_diff("src/a.rs".into(), false);
    use crate::git_change_list::{PANEL, row_state};
    use ui::git::RowState;
    assert_eq!(row_state(&s, PANEL, "/w/alpha", "src/a.rs", false), RowState::Active);
    assert_eq!(row_state(&s, PANEL, "/w/alpha", "src/a.rs", true), RowState::Idle, "the staged row stays unlit");
    assert_eq!(row_state(&s, PANEL, "/w/other", "src/a.rs", false), RowState::Idle, "another working copy's row stays unlit");
}

#[test]
fn a_multi_selected_row_lights_as_selected_under_the_open_diffs_row() {
    use crate::git_change_list::{PANEL, row_state};
    use model::git::selection::ClickMods;
    use ui::git::RowState;
    let mut s = on_alpha();
    answer_all(&mut s, host);
    let rows = vec!["src/a.rs".to_owned(), "b.md".to_owned()];
    s.git_click_row(PANEL, "/w/alpha", "src/a.rs", false, &rows, ClickMods::default());
    s.git_click_row(PANEL, "/w/alpha", "b.md", false, &rows, ClickMods { shift: true, toggle: false });
    s.git_open_diff("b.md".into(), false);
    assert_eq!(row_state(&s, PANEL, "/w/alpha", "src/a.rs", false), RowState::Selected);
    assert_eq!(row_state(&s, PANEL, "/w/alpha", "b.md", false), RowState::Active, "the open diff's row keeps the solid fill");
    assert_eq!(row_state(&s, PANEL, "/w/alpha", "src/a.rs", true), RowState::Idle, "the other section is not selected");
}

#[test]
fn the_panel_and_the_git_tab_open_menus_of_their_own() {
    let mut rt = crate::tests::runtime_at((1280.0, 800.0));
    for call in 7..=10 {
        rt.state.apply(read_reply(call, Value::Null));
    }
    rt.state.now = 1.0;
    rt.state.git_tick();
    answer_all(&mut rt.state, host);
    rt.state.session.workspace.step(model::workspace::Event::AddGitTab("/w/alpha".into(), None));
    rt.invalidate();
    rt.frame(0.05);
    rt.frame(0.066);
    crate::tests::tap(&mut rt, "git-tab-branch-button");
    assert!(rt.state.overlays.is_open(TAB_BRANCH_MENU));
    assert!(!rt.state.overlays.is_open(BRANCH_MENU), "the side panel's menu stays shut");
}

#[test]
fn a_git_tab_on_a_worktree_reads_and_writes_its_own_working_copy() {
    let mut s = on_alpha();
    answer_all(&mut s, host);
    s.session.workspace.step(model::workspace::Event::AddGitTab("/w/alpha-wt".into(), None));
    s.git_tick();
    let bodies: Vec<String> = s.session.git.unsent.iter().map(|(_, r)| format!("{:?}", r.body)).collect();
    assert!(bodies.iter().any(|b| b.contains("/w/alpha-wt")), "the worktree's status is read: {bodies:?}");
    answer_all(&mut s, |path| match path {
        "/git/status" => json!([{ "path": "wt.rs", "status": "modified", "staged": false }]),
        p => host(p),
    });
    assert!(s.session.git.cache.statuses("/w/alpha-wt").iter().any(|f| f.path == "wt.rs"));
    s.git_index(true, "/w/alpha-wt".into(), vec!["wt.rs".into()], None);
    let stage = s.session.git.unsent.iter().find(|(_, r)| r.path == "/git/stage").map(|(_, r)| format!("{:?}", r.body)).expect("a stage call");
    assert!(stage.contains("/w/alpha-wt"), "the stage goes to the tab's working copy");
}

#[test]
fn a_git_tab_on_a_worktree_commits_and_amends_with_its_own_message() {
    let mut s = on_alpha();
    answer_all(&mut s, host);
    s.session.workspace.step(model::workspace::Event::AddGitTab("/w/alpha-wt".into(), None));
    s.git_tick();
    answer_all(&mut s, host);
    s.session.git.summary = rune::TextEdit::new("panel message");
    *s.git_draft_mut("/w/alpha-wt").0 = rune::TextEdit::new("fix: in the worktree");
    assert_eq!(s.git_summary("/w/alpha").text, "panel message", "the panel keeps its own message");
    assert_eq!(s.git_summary("/w/alpha-wt").text, "fix: in the worktree");
    assert!(s.git_can_commit_in("/w/alpha-wt"));
    s.git_commit_in("/w/alpha-wt", false);
    let (_, route) = s.session.git.unsent.first().cloned().expect("a commit call");
    assert_eq!(route.path, "/git/commit");
    let body = route.body.expect("a body");
    assert_eq!(body["cwd"], "/w/alpha-wt");
    assert_eq!(body["summary"], "fix: in the worktree");
    answer_all(&mut s, host);
    assert!(s.git_summary("/w/alpha-wt").text.is_empty(), "the tab's box clears");
    assert_eq!(s.session.git.summary.text, "panel message", "the panel's box is left alone");
    s.git_toggle_amend_in("/w/alpha-wt");
    assert!(s.git_amend("/w/alpha-wt"));
    assert!(!s.session.git.amend, "amend is the tab's only");
    let (pane, tab) = git_tab(&s);
    s.session.workspace.step(model::workspace::Event::CloseTab(pane, tab));
    s.now = 2.0;
    s.git_tick();
    assert!(s.session.git.others.is_empty(), "a closed Git tab's message goes with it");
}

/// The pane and id of the Git tab.
fn git_tab(s: &State) -> (String, String) {
    model::workspace::leaves(s.session.workspace.root())
        .into_iter()
        .find_map(|leaf| {
            let tab = leaf.tabs.iter().find(|t| matches!(t, model::workspace::Tab::Git { .. }))?;
            Some((leaf.id.clone(), tab.id().to_owned()))
        })
        .expect("a Git tab")
}

#[test]
fn the_phone_git_sheet_keeps_commit_on_screen() {
    let mut s = on_alpha();
    answer_all(&mut s, host);
    s.open_git_sheet(Some("/w/alpha".into()));
    answer_all(&mut s, host);
    let rt = crate::tests::runtime_with(s, (390.0, 844.0));
    let (commit, _) = rt.presented("git-commit").expect("the commit button");
    assert!(
        commit[1] + commit[3] <= 844.5,
        "Commit stays on the 844-point screen: {commit:?}"
    );
    assert!(commit[3] >= 40.0, "the whole 44-point button is drawn: {commit:?}");
}

#[test]
fn on_a_phone_commit_and_push_share_a_row_that_fits() {
    for (ahead, push) in [(2, "Push 2"), (0, "Up to date")] {
        let long = |path: &str| match path {
            "/git/commit-context" => {
                let mut context = context("feature/new-login", 1);
                context["ahead"] = json!(ahead);
                context
            }
            _ => host(path),
        };
        let mut s = on_alpha();
        answer_all(&mut s, long);
        s.open_git_sheet(Some("/w/alpha".into()));
        answer_all(&mut s, long);
        let rt = runtime_with(s, (360.0, 740.0));
        let rect = |key: &str| rt.presented(key).unwrap_or_else(|| panic!("no {key}")).0;
        let words = |words: &str| rt.elements().into_iter().find(|e| e.text.as_deref() == Some(words)).unwrap_or_else(|| panic!("no {words}")).rect;
        let (commit, right) = (rect("git-commit"), rect("git-push"));
        let label = words("Commit to feature/new-login");
        assert!(label[0] >= commit[0] && label[0] + label[2] <= commit[0] + commit[2], "{label:?} in {commit:?}");
        assert!(label[2] > 80.0, "it still says where: {label:?}");
        assert!(commit[0] + commit[2] <= right[0], "{commit:?} beside {right:?}");
        assert!(right[0] + right[2] <= 360.0 && words(push)[2] > 0.0, "{right:?}");
    }
}

#[test]
fn the_phone_sheet_on_a_worktree_ignores_another_working_copys_selected_file() {
    let mut s = on_alpha();
    answer_all(&mut s, host);
    s.git_step(model::git::Event::SetSelectedFile(Some("src/a.rs".into())));
    s.session.git.selected_cwd = Some("/w/alpha".into());
    s.open_git_sheet(Some("/w/alpha".into()));
    assert!(s.sheet_diff().is_some(), "the project's own selection shows in its sheet");
    s.open_git_sheet(Some("/w/alpha-wt".into()));
    assert_eq!(s.git_sheet_cwd().as_deref(), Some("/w/alpha-wt"));
    assert!(s.sheet_diff().is_none(), "alpha's selected file is not the worktree sheet's");
}

#[test]
fn the_sheet_closes_on_a_project_switch_even_offline_and_without_a_project_path() {
    let mut s = on_alpha();
    answer_all(&mut s, host);
    s.open_git_sheet(Some("/w/alpha-wt".into()));
    s.session.status = client::link::Status::Connecting;
    s.session.git.sheet = Some(("/w/alpha-wt".into(), "another-project".into()));
    s.git_tick();
    assert!(!s.overlays.is_open(GIT_SHEET), "another project is active: the sheet closes while offline");
    assert!(s.session.git.sheet.is_none());
    s.session.status = client::link::Status::Live;
    s.open_git_sheet(Some("/w/alpha-wt".into()));
    assert!(s.overlays.is_open(GIT_SHEET));
    let active = s.session.projects.store.active_project_id.clone();
    s.session.projects.store.projects.iter_mut().filter(|p| p.id == active).for_each(|p| p.path = None);
    s.git_tick();
    assert!(!s.overlays.is_open(GIT_SHEET), "a project with no path has no sheet");
}

#[test]
fn the_amend_confirm_closes_with_a_toast_when_its_working_copy_is_gone() {
    let mut s = on_alpha();
    answer_all(&mut s, host);
    s.session.git.amend_cwd = Some("/w/closed-worktree".into());
    s.overlays.open(AMEND_CONFIRM);
    s.git_confirm_amend();
    assert!(!s.overlays.is_open(AMEND_CONFIRM));
    assert!(s.session.git.unsent.iter().all(|(_, r)| r.path != "/git/commit"), "nothing is committed");
    assert!(s.toasts.visible().iter().any(|t| t.title == "This working copy is no longer open"));
}

#[test]
fn drafts_match_working_copies_by_normalized_path() {
    let mut s = on_alpha();
    answer_all(&mut s, host);
    s.session.workspace.step(model::workspace::Event::AddGitTab("/w/alpha-wt".into(), None));
    *s.git_draft_mut("/w/alpha-wt/").0 = rune::TextEdit::new("typed");
    assert_eq!(s.git_summary("/w/alpha-wt").text, "typed", "a trailing slash is the same working copy");
    *s.git_draft_mut("/w/alpha/").0 = rune::TextEdit::new("panel");
    assert_eq!(s.session.git.summary.text, "panel", "the panel's folder, however it is written");
}

#[test]
fn a_closed_sheet_drops_its_diff_view() {
    let mut s = on_alpha();
    answer_all(&mut s, host);
    s.open_git_sheet(Some("/w/alpha".into()));
    s.session.git.diff_views.insert(GIT_SHEET.into(), WorkingDiffView::empty());
    s.close(GIT_SHEET);
    s.git_tick();
    assert!(!s.session.git.diff_views.contains_key(GIT_SHEET), "a closed sheet's diff goes with it");
    s.session.git.diff_views.insert(GIT_SHEET.into(), WorkingDiffView::empty());
    s.session.git.sheet = None;
    s.open_git_sheet(Some("/w/alpha-wt".into()));
    assert!(!s.session.git.diff_views.contains_key(GIT_SHEET), "reopening on a folder starts with no diff");
}

#[test]
fn a_commit_from_a_slash_spelled_panel_folder_is_not_taken_as_stale() {
    let mut s = on_alpha();
    answer_all(&mut s, host);
    s.session.git.summary = rune::TextEdit::new("fix");
    s.git_commit_in("/w/alpha/", false);
    assert!(s.session.git.unsent.iter().any(|(_, r)| r.path == "/git/commit"), "the panel's draft commits");
    assert_eq!(s.session.git.summary.text, "fix");
}

/// The Changes and Git tab filters key their input itself, so a right-click on it opens the
/// text field menu (a wrapper's key would leave the picked input unkeyed and open none).
#[test]
fn a_right_click_on_the_changes_filters_opens_the_text_field_menu() {
    let mut rt = crate::tests::runtime_at((1280.0, 800.0));
    for call in 7..=10 {
        rt.state.apply(read_reply(call, Value::Null));
    }
    rt.state.now = 1.0;
    rt.state.git_tick();
    answer_all(&mut rt.state, host);
    rt.state.session.workspace.step(model::workspace::Event::AddGitTab("/w/alpha".into(), None));
    rt.invalidate();
    rt.frame(0.05);
    rt.frame(0.066);
    crate::tests::tap(&mut rt, "tool-strip-changes");
    let menu = format!("{}-menu", ui::overlay::text_menu::MENU);
    let tab = model::workspace::leaves(rt.state.session.workspace.root())
        .into_iter()
        .flat_map(|l| l.tabs.iter())
        .find_map(|t| match t {
            model::workspace::Tab::Git { id, .. } => Some(id.clone()),
            _ => None,
        })
        .expect("a Git tab");
    for (i, key) in ["git-filter".to_owned(), format!("git-tab-{tab}-filter")].iter().map(String::as_str).enumerate() {
        ui::overlay::text_menu::close();
        rt.invalidate();
        rt.frame(0.1 + i as f64);
        let (_, y) = rt.find(key).unwrap_or_else(|| panic!("{key} on screen"));
        let left = rt.presented(key).expect("drawn").0[0];
        // Over the search icon on the field's left inset: the press still lands on the field.
        let x = left + 16.0;
        rt.secondary_down(x, y);
        rt.secondary_up(x, y);
        rt.frame(0.2 + i as f64);
        rt.frame(0.3 + i as f64);
        assert!(crate::tests::present(&rt, &menu), "{key} opens the menu");
    }
    ui::overlay::text_menu::close();
}

/// `unstageFiles` awaits each path before the next and refreshes once after: no read lands
/// between the writes, where a `git diff` would race the next write for `.git/index.lock`.
#[test]
fn unstage_all_sends_no_read_between_its_writes() {
    let staged = |path: &str| match path {
        "/git/status" => json!([{ "path": "src/a.rs", "status": "modified", "staged": true }, { "path": "b.md", "status": "added", "staged": true }]),
        p => host(p),
    };
    let mut s = on_alpha();
    answer_all(&mut s, staged);
    s.git_open_diff("src/a.rs".into(), true);
    s.git_tick();
    answer_all(&mut s, |p| if p == "/git/diff" { json!("diff --git a/src/a.rs b/src/a.rs\n") } else { staged(p) });
    s.git_index(false, "/w/alpha".into(), vec!["src/a.rs".into(), "b.md".into()], None);
    // Every route in the order it was sent, up to the second write.
    let (mut order, mut pending) = (Vec::new(), std::collections::VecDeque::new());
    loop {
        for (task, route) in s.session.git.unsent.drain(..) {
            order.push(route.path.clone());
            pending.push_back((task, route.path));
        }
        if order.iter().filter(|p| *p == "/git/unstage").count() == 2 {
            break;
        }
        let (task, path) = pending.pop_front().expect("a call in flight");
        s.git_replied(task, Ok(staged(&path)));
        // A frame between replies, with the poll due as well.
        s.now += 31.0;
        s.git_tick();
    }
    assert_eq!(order, ["/git/unstage", "/git/unstage"], "nothing between the writes");
    for (task, path) in pending {
        s.git_replied(task, Ok(staged(&path)));
    }
    let rest = answer_all(&mut s, staged);
    assert_eq!(rest.first().map(String::as_str), Some("/git/status"), "{rest:?}");
    assert!(!s.session.git.mutating);
    s.git_tick();
    assert!(s.session.git.unsent.iter().any(|(_, r)| r.path == "/git/diff"), "the open diff reads again once the batch settles");
}

/// `StashMenu`'s `DropdownMenuSub`: the stash row opens Apply / Pop / Drop beside it.
#[test]
fn a_stash_row_opens_its_apply_pop_and_drop_submenu() {
    let stashed = |path: &str| match path {
        p if p.starts_with("/git/stash-list") => json!([{ "index": 0, "name": "stash@{0}", "message": "WIP on main: first" }, { "index": 1, "name": "stash@{1}", "message": "WIP on main: second" }]),
        p => host(p),
    };
    let mut rt = crate::tests::runtime_at((1280.0, 800.0));
    for call in 7..=10 {
        rt.state.apply(read_reply(call, Value::Null));
    }
    rt.state.now = 1.0;
    rt.state.git_tick();
    answer_all(&mut rt.state, stashed);
    rt.invalidate();
    rt.frame(0.05);
    crate::tests::tap(&mut rt, "tool-strip-changes");
    crate::tests::tap(&mut rt, "git-stash-button");
    assert!(rt.state.overlays.is_open(STASH_MENU));
    // Stash changes, the separator, the label, then stash@{0} and stash@{1}.
    crate::tests::tap(&mut rt, "git-stash-menu-item3");
    assert!(crate::tests::present(&rt, "git-stash-menu-0-menu"), "stash@{{0}}'s actions open");
    crate::tests::tap(&mut rt, "git-stash-menu-item4");
    assert!(crate::tests::present(&rt, "git-stash-menu-1-menu"), "stash@{{1}}'s actions open");
    assert!(!crate::tests::present(&rt, "git-stash-menu-0-menu"), "one stash's actions at a time");
    // Apply, Pop, the separator, Drop.
    crate::tests::tap(&mut rt, "git-stash-menu-1-item3");
    assert!(!rt.state.overlays.is_open(STASH_MENU), "an action closes the menu");
    assert!(rt.state.session.git.unsent.is_empty(), "Drop asks first");
    crate::tests::tap(&mut rt, "confirm");
    let (_, route) = rt.state.session.git.unsent.first().cloned().expect("a stash write");
    assert_eq!(route.path, "/git/stash-drop");
    assert_eq!(route.body.unwrap()["index"], 1);
}

/// `useColumnWorkingCopy`: the Changes panel reads the switcher's worktree pick, while the
/// project keeps its own folder's branch (`useProjectGitBranch`).
#[test]
fn picking_a_worktree_moves_the_changes_panel_to_it() {
    const WT: &str = "/w/alpha/.termul/worktrees/3c913d1e";
    let mut s = on_alpha();
    answer_all(&mut s, host);
    s.git_tick();
    assert_eq!(s.active_project().unwrap().client.git_branch.as_deref(), Some("feature/login"));
    let project = s.session.projects.store.projects.iter_mut().find(|p| p.id == "p-a").expect("alpha");
    project.client.worktrees = Some(vec![serde_json::from_value(json!({ "id": "3c913d1e", "name": "3c913d1e", "branch": "chat/3c913d1e", "path": WT, "createdAt": "2026-12-10T00:00:00Z" })).unwrap()]);
    s.layout.record.worktree_pick_by_project.insert("p-a".into(), WT.into());
    assert_eq!(s.git_cwd().as_deref(), Some(WT));
    s.git_tick();
    let bodies: Vec<String> = s.session.git.unsent.iter().filter(|(_, r)| r.path == "/git/status").map(|(_, r)| format!("{:?}", r.body)).collect();
    assert!(bodies.iter().any(|b| b.contains(WT)), "the worktree's status is read: {bodies:?}");
    while !s.session.git.unsent.is_empty() {
        for (task, route) in std::mem::take(&mut s.session.git.unsent) {
            let in_worktree = format!("{:?}", route.body).contains(WT);
            let reply = if route.path == "/git/commit-context" && in_worktree { context("chat/3c913d1e", 0) } else { host(&route.path) };
            s.git_replied(task, Ok(reply));
        }
    }
    s.git_tick();
    assert_eq!(s.session.git.cache.commit_context(WT).and_then(|c| c.branch.clone()).as_deref(), Some("chat/3c913d1e"), "the panel commits to the worktree's branch");
    assert_eq!(s.active_project().unwrap().client.git_branch.as_deref(), Some("feature/login"), "the project keeps its folder's branch");
}

/// `git_stash` does nothing while a commit message generates, so its actions are off then too.
#[test]
fn stash_actions_stay_off_while_a_message_generates() {
    let stashed = |path: &str| match path {
        p if p.starts_with("/git/stash-list") => json!([{ "index": 0, "name": "stash@{0}", "message": "WIP on main: first" }]),
        p => host(p),
    };
    let mut rt = crate::tests::runtime_at((1280.0, 800.0));
    for call in 7..=10 {
        rt.state.apply(read_reply(call, Value::Null));
    }
    rt.state.now = 1.0;
    rt.state.git_tick();
    answer_all(&mut rt.state, stashed);
    rt.invalidate();
    rt.frame(0.05);
    crate::tests::tap(&mut rt, "tool-strip-changes");
    crate::tests::tap(&mut rt, "git-stash-button");
    crate::tests::tap(&mut rt, "git-stash-menu-item3");
    assert!(crate::tests::present(&rt, "git-stash-menu-0-menu"));
    rt.state.session.git.generating = true;
    rt.invalidate();
    rt.frame(0.5);
    crate::tests::tap(&mut rt, "git-stash-menu-0-item3");
    assert!(rt.state.overlays.is_open(STASH_MENU), "a disabled Drop leaves the menu open");
    assert!(rt.state.session.git.unsent.iter().all(|(_, r)| !r.path.starts_with("/git/stash-")), "no stash write");
}

fn pick_worktree(s: &mut State, wt: &str) {
    let project = s.session.projects.store.projects.iter_mut().find(|p| p.id == "p-a").expect("alpha");
    project.client.worktrees = Some(vec![serde_json::from_value(json!({ "id": "3c913d1e", "name": "3c913d1e", "branch": "chat/3c913d1e", "path": wt, "createdAt": "" })).unwrap()]);
    s.layout.record.worktree_pick_by_project.insert("p-a".into(), wt.into());
}

/// `useProjectGitBranch` keeps polling the project folder while the panel shows a worktree.
#[test]
fn the_project_folder_branch_polls_while_a_worktree_is_picked() {
    const WT: &str = "/w/alpha/.termul/worktrees/3c913d1e";
    let mut s = on_alpha();
    answer_all(&mut s, host);
    pick_worktree(&mut s, WT);
    s.git_tick();
    answer_all(&mut s, host);
    s.now += 31.0;
    s.git_tick();
    let folder_reads = s.session.git.unsent.iter().filter(|(_, r)| r.path == "/git/commit-context" && r.body.as_ref().and_then(|b| b["cwd"].as_str()) == Some("/w/alpha")).count();
    assert_eq!(folder_reads, 1, "{:?}", s.session.git.unsent.iter().map(|(_, r)| (&r.path, &r.body)).collect::<Vec<_>>());
}

/// A worktree picked during a git write resets the commit box then, not after the write, so
/// a summary typed meanwhile stays.
#[test]
fn a_summary_typed_during_a_write_survives_the_write_settling() {
    const WT: &str = "/w/alpha/.termul/worktrees/3c913d1e";
    let mut s = on_alpha();
    answer_all(&mut s, host);
    s.session.git.mutating = true;
    pick_worktree(&mut s, WT);
    s.git_tick();
    assert!(s.session.git.unsent.is_empty(), "no read during the write");
    s.session.git.summary = rune::TextEdit::new("wip");
    s.session.git.mutating = false;
    s.git_tick();
    assert_eq!(s.session.git.summary.text, "wip");
}

/// Each `GitPanel` holds its own message (`use-git-actions`' `useState`): a Git tab's on a
/// worktree survives the Side panel moving onto that worktree and off it again.
#[test]
fn a_worktree_tabs_message_survives_the_panel_moving_onto_its_worktree_and_back() {
    const WT: &str = "/w/alpha/.termul/worktrees/3c913d1e";
    let mut s = on_alpha();
    answer_all(&mut s, host);
    s.session.workspace.step(model::workspace::Event::AddGitTab(WT.into(), None));
    s.git_tick();
    answer_all(&mut s, host);
    *s.git_draft_mut(WT).0 = rune::TextEdit::new("tab message");
    assert_eq!(s.git_summary(WT).text, "tab message");
    pick_worktree(&mut s, WT);
    s.git_tick();
    assert_eq!(s.git_summary(WT).text, "tab message", "the panel moved onto the tab's worktree");
    s.layout.record.worktree_pick_by_project.remove("p-a");
    s.git_tick();
    assert_eq!(s.git_summary(WT).text, "tab message", "the panel moved off it again");
}

/// `branchSwitch` ends in `reconcileWorktreeOwnerOf`: a checkout inside a listed worktree
/// re-lists its project's worktrees, so the composer foot shows the new branch now.
#[test]
fn a_branch_switch_in_a_worktree_relists_its_projects_worktrees() {
    const WT: &str = "/w/alpha/.termul/worktrees/3c913d1e";
    let mut s = on_alpha();
    answer_all(&mut s, host);
    pick_worktree(&mut s, WT);
    s.session.worktrees.sent.clear();
    s.git_switch_branch(WT.into(), "main".into());
    answer_all(&mut s, |p| if p == "/git/status" { json!([]) } else { host(p) });
    let lists: Vec<_> = s.session.worktrees.sent.iter().filter(|r| r.path == "/worktree/list").map(|r| r.body.clone()).collect();
    assert_eq!(lists, [Some(json!({ "projectPath": "/w/alpha" }))]);
    // A switch in the project's own folder is no worktree's: nothing re-lists.
    s.session.worktrees.sent.clear();
    s.git_switch_branch("/w/alpha".into(), "main".into());
    answer_all(&mut s, |p| if p == "/git/status" { json!([]) } else { host(p) });
    assert!(s.session.worktrees.sent.iter().all(|r| r.path != "/worktree/list"), "{:?}", s.session.worktrees.sent);
}

/// #2788 item 1c: React's branch-switch confirmation and stash dialog use sentence case.
#[test]
fn the_branch_switch_and_stash_dialogs_are_sentence_case() {
    let mut s = on_alpha();
    answer_all(&mut s, host);
    s.git_switch_branch("/w/alpha".into(), "main".into());
    let rt = runtime_with(s, (1280.0, 800.0));
    let says = |rt: &Runtime<State>, words: &str| {
        rt.elements().iter().any(|e| e.text.as_deref().is_some_and(|t| t.contains(words)) || e.label.as_deref() == Some(words))
    };
    assert!(says(&rt, "Uncommitted changes"), "the dialog title");
    assert!(says(&rt, "Bring changes"), "the button and the note");

    let mut s = on_alpha();
    answer_all(&mut s, host);
    s.overlays.open(STASH_DIALOG);
    let rt = runtime_with(s, (1280.0, 800.0));
    assert!(says(&rt, "Stash changes"), "the stash dialog title");
}

#[test]
fn a_file_in_the_phones_git_sheet_can_be_shown_inline_or_split() {
    let mut s = on_alpha();
    answer_all(&mut s, host);
    s.open_git_sheet(Some("/w/alpha".into()));
    s.git_step(model::git::Event::SetSelectedFile(Some("src/a.rs".into())));
    s.session.git.selected_cwd = Some("/w/alpha".into());
    answer_all(&mut s, host);
    assert!(s.sheet_diff().is_some());
    let rt = crate::tests::runtime_with(s, (390.0, 844.0));
    let track = rt.elements().into_iter().filter(|e| e.key.as_deref().is_some_and(|k| k.starts_with("diff-mode-"))).filter_map(|e| e.label);
    let track: Vec<String> = track.collect();
    assert!(track.iter().any(|l| l == "Inline") && track.iter().any(|l| l == "Split"), "{track:?}");
}

#[test]
fn on_a_short_phone_the_git_sheet_scrolls_to_commit() {
    let mut s = on_alpha();
    answer_all(&mut s, host);
    s.open_git_sheet(Some("/w/alpha".into()));
    answer_all(&mut s, host);
    let mut rt = crate::tests::runtime_with(s, (390.0, 400.0));
    for n in 1..12 {
        rt.wheel(195.0, 300.0, -400.0);
        rt.frame(0.1 * f64::from(n));
    }
    let (commit, _) = rt.presented("git-commit").expect("the commit button");
    assert!(commit[1] >= 0.0 && commit[1] + commit[3] <= 400.5, "{commit:?}");
    assert!(commit[3] >= 40.0, "the whole button: {commit:?}");
}

#[test]
fn a_hidden_window_polls_no_git_and_catches_up_when_it_shows() {
    let mut s = on_alpha();
    answer_all(&mut s, host);
    s.session.git.hidden = true;
    s.now = 100.0;
    assert_eq!(s.git_tick(), None, "nothing to wake for");
    assert!(sent(&mut s).is_empty());
    s.session.git.hidden = false;
    assert!(s.git_tick().is_some());
    assert!(sent(&mut s).iter().any(|path| path == "/git/status"), "the poll was due");
}

#[test]
fn the_apps_poll_tells_git_whether_the_window_shows() {
    let mut rt = crate::tests::runtime_at((1280.0, 800.0));
    for visible in [false, true] {
        rt.set_live_visible(visible);
        crate::tests::polled(&mut rt);
        assert_eq!(rt.state.session.git.hidden, !visible);
    }
}

#[test]
fn a_stash_drop_asks_first_and_never_takes_another_stash() {
    let mut s = on_alpha();
    answer_all(&mut s, |path| if path.starts_with("/git/stash-list") { json!([{ "index": 0, "name": "stash@{0}", "message": "WIP on main: first", "hash": "abc" }]) } else { host(path) });
    let stash = |index: u32, message: &str| model::git::StashInfo { index, name: format!("stash@{{{index}}}"), message: message.into(), hash: None };
    let listed = s.session.git.cache.stashes("/w/alpha").first().cloned();
    let first = listed.expect("alpha has a stash");
    let drops = |s: &State| s.session.git.unsent.iter().filter(|(_, r)| r.path == "/git/stash-drop").count();
    s.session.git.unsent.clear();

    s.git_ask_drop_stash("/w/alpha".into(), first.clone());
    assert!(s.overlays.is_open(DROP_STASH_CONFIRM));
    assert_eq!(drops(&s), 0, "the menu alone drops nothing");
    s.close(DROP_STASH_CONFIRM);
    s.git_confirm_drop_stash();
    assert_eq!(drops(&s), 0, "a cancelled question has nothing left to confirm");

    s.git_ask_drop_stash("/w/alpha".into(), stash(first.index, "another stash took this place"));
    s.git_confirm_drop_stash();
    assert_eq!(drops(&s), 0, "a stash that moved is not dropped");

    s.git_ask_drop_stash("/w/alpha".into(), first);
    s.git_confirm_drop_stash();
    assert_eq!(drops(&s), 1);
    let sent = s.session.git.unsent.iter().find(|(_, r)| r.path == "/git/stash-drop").and_then(|(_, r)| r.body.clone()).unwrap();
    assert_eq!(sent, json!({ "cwd": "/w/alpha", "index": 0, "expectedHash": "abc" }), "the host checks the commit too");
    assert!(!s.overlays.is_open(DROP_STASH_CONFIRM));
}
