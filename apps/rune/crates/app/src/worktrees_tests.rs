use client::http::HttpError;
use model::prefs::{ClientFields, Worktree};
use model::projects::{Event as ProjectEvent, ProjectUpdates};
use rune::{Key, KeyEvent, Mods, Runtime};
use serde_json::{Value, json};

use crate::State;
use crate::tests::{loaded, present, runtime_with, tap};
use crate::worktrees::{NEW_WORKTREE, WorktreeFetch};

fn git_project(s: &mut State, id: &str, worktrees: Option<Vec<Worktree>>) {
    s.projects_step(ProjectEvent::UpdateProject(
        id.into(),
        ProjectUpdates {
            client: ClientFields { is_git_repo: Some(true), worktrees, ..ClientFields::default() },
            ..ProjectUpdates::default()
        },
    ));
}

fn git_project_with_symlinks(s: &mut State, id: &str, dirs: &[&str]) {
    s.projects_step(ProjectEvent::UpdateProject(
        id.into(),
        ProjectUpdates {
            client: ClientFields { is_git_repo: Some(true), symlink_dirs: Some(dirs.iter().map(|d| (*d).to_owned()).collect()), ..ClientFields::default() },
            ..ProjectUpdates::default()
        },
    ));
}

fn desktop() -> Runtime<State> {
    let mut s = loaded();
    git_project(&mut s, "p-a", None);
    runtime_with(s, (1280.0, 800.0))
}

fn frame(rt: &mut Runtime<State>) {
    rt.update_if(|s, _| s.worktree_autoname());
    rt.frame(0.016);
    rt.frame(0.032);
}

fn typed(rt: &mut Runtime<State>, text: &str) {
    for ch in text.chars() {
        rt.key(KeyEvent { key: Key::Text(ch.to_string()), mods: Mods::default() });
    }
    frame(rt);
}

fn open(rt: &mut Runtime<State>) {
    rt.update_if(|s, _| {
        s.worktree_create_shortcut();
        true
    });
    frame(rt);
}

fn progress(rt: &Runtime<State>) -> String {
    rt.state.session.worktrees.dialog.as_ref().and_then(|d| d.creating.clone()).expect("a create in flight")
}

fn reply(rt: &mut Runtime<State>, tag: WorktreeFetch, result: Result<Value, HttpError>) {
    rt.update_if(move |s, _| {
        s.worktree_replied(tag.clone(), result.clone());
        true
    });
    frame(rt);
}

#[test]
fn the_shortcut_opens_the_dialog_for_a_git_project_only() {
    let mut rt = desktop();
    open(&mut rt);
    assert_eq!(rt.state.overlays.top(), Some(NEW_WORKTREE));
    assert!(present(&rt, "new-worktree-dialog"));
    assert!(present(&rt, "worktree-name"));
    tap(&mut rt, "cancel");
    assert!(!rt.state.overlays.is_open(NEW_WORKTREE));
    assert!(rt.state.session.worktrees.dialog.is_none());

    rt.update_if(|s, _| {
        s.select_project("p-b");
        true
    });
    frame(&mut rt);
    open(&mut rt);
    assert!(!rt.state.overlays.is_open(NEW_WORKTREE), "beta is not a git repo");
}

#[test]
fn create_streams_progress_then_opens_a_terminal_and_closes() {
    let mut rt = desktop();
    open(&mut rt);
    typed(&mut rt, "try hero");
    assert_eq!(rt.state.session.worktrees.dialog.as_ref().map(|d| d.name.text.as_str()), Some("try hero"));
    tap(&mut rt, "create");
    let id = progress(&rt);
    assert!(rt.state.session.projects.store.is_worktree_operation_locked);
    assert_eq!(rt.state.session.worktrees.ops[&id].branch.as_deref(), Some("try-hero"));
    let tag = WorktreeFetch::Create { progress: id.clone() };
    rt.update_if(|s, _| {
        s.worktree_frame(&tag, &json!({"type": "preparing"}));
        s.worktree_frame(&tag, &json!({"type": "progress", "line": "Updating files:  50% (1/2)"}));
        true
    });
    frame(&mut rt);
    assert!(present(&rt, "worktree-progress-toggle"), "the creation card shows while git runs");
    assert_eq!(rt.state.session.worktrees.ops[&id].percent, Some(50));

    reply(&mut rt, tag, Ok(json!({"name": "try hero", "branch": "try-hero", "path": "/w/alpha/.termul/worktrees/try hero", "headCommit": "abc"})));
    assert!(!rt.state.overlays.is_open(NEW_WORKTREE));
    assert!(rt.state.session.worktrees.dialog.is_none());
    assert!(rt.state.session.worktrees.ops.is_empty());
    assert!(!rt.state.session.projects.store.is_worktree_operation_locked);
    assert_eq!(rt.state.session.terms.sessions.spawning.len(), 1, "a terminal spawns in the new worktree");

    let request = rt.state.session.worktrees.list_reads["p-a"];
    let stale = WorktreeFetch::List { project: "p-a".into(), root: "/w/alpha".into(), request: request - 1 };
    reply(&mut rt, stale, Ok(json!([])));
    assert!(rt.state.project_by_id("p-a").and_then(|p| p.client.worktrees.clone()).is_none(), "an older listing is ignored");
    reply(
        &mut rt,
        WorktreeFetch::List { project: "p-a".into(), root: "/w/alpha".into(), request },
        Ok(json!([
            {"name": "alpha", "branch": "main", "path": "/w/alpha", "headCommit": "a"},
            {"name": "try hero", "branch": "try-hero", "path": "/w/alpha/.termul/worktrees/try hero", "headCommit": "b"}
        ])),
    );
    let worktrees = rt.state.project_by_id("p-a").and_then(|p| p.client.worktrees.clone()).unwrap_or_default();
    assert_eq!(worktrees.len(), 1);
    assert_eq!(worktrees[0].branch, "try-hero");
}

#[test]
fn a_warning_stays_visible_when_the_project_switched_before_create_finished() {
    let mut rt = desktop();
    open(&mut rt);
    typed(&mut rt, "hero");
    tap(&mut rt, "create");
    let id = progress(&rt);
    rt.update_if(|s, _| {
        s.select_project("p-b");
        true
    });
    frame(&mut rt);
    reply(
        &mut rt,
        WorktreeFetch::Create { progress: id },
        Ok(json!({"name": "hero", "branch": "hero", "path": "/w/alpha/.termul/worktrees/hero", "headCommit": "abc", "warning": "Add .termul/ to .gitignore."})),
    );
    let toasts = rt.state.toasts.visible();
    assert_eq!(toasts.len(), 1, "the terminal notice must not hide the warning in the collapsed stack: {toasts:?}");
    assert_eq!(toasts[0].title, "Worktree created with warnings");
    let detail = toasts[0].description.as_deref().unwrap_or_default();
    assert!(detail.contains("Add .termul/ to .gitignore."), "{detail}");
    assert!(detail.contains("Terminal not opened"), "{detail}");
}

#[test]
fn a_warning_survives_the_symlink_reply_when_the_project_switched() {
    let mut rt = desktop();
    rt.update_if(|s, _| {
        s.select_project("p-b");
        true
    });
    frame(&mut rt);
    reply(
        &mut rt,
        WorktreeFetch::Symlinks {
            name: "hero".into(),
            branch: "hero".into(),
            project: "p-a".into(),
            path: "/w/alpha/.termul/worktrees/hero".into(),
            warning: Some("Add .termul/ to .gitignore.".into()),
        },
        Ok(json!([{"status": "created"}])),
    );
    let toasts = rt.state.toasts.visible();
    assert_eq!(toasts.len(), 1, "one combined toast, not a warning hidden behind the terminal notice: {toasts:?}");
    let detail = toasts[0].description.as_deref().unwrap_or_default();
    assert!(detail.contains("Add .termul/ to .gitignore."), "{detail}");
    assert!(detail.contains("Terminal not opened"), "{detail}");
}

#[test]
fn a_failed_create_keeps_the_dialog_with_the_hosts_reason() {
    let mut rt = desktop();
    open(&mut rt);
    typed(&mut rt, "x");
    tap(&mut rt, "create");
    let id = progress(&rt);
    reply(
        &mut rt,
        WorktreeFetch::Create { progress: id },
        Err(HttpError::Refused { status: 200, code: "BRANCH_EXISTS".into(), message: "branch x exists".into() }),
    );
    assert!(rt.state.overlays.is_open(NEW_WORKTREE));
    assert!(present(&rt, "worktree-error"));
    assert_eq!(rt.state.session.worktrees.dialog.as_ref().and_then(|d| d.error.as_deref()), Some("branch x exists"));
    assert!(!rt.state.session.projects.store.is_worktree_operation_locked);
}

#[test]
fn validation_refuses_an_existing_worktree() {
    let mut s = loaded();
    let old = Worktree {
        id: "wt-1".into(),
        name: "old".into(),
        branch: "old".into(),
        path: "/w/alpha/.termul/worktrees/old".into(),
        created_at: "t".into(),
        outside_project_root: None,
    };
    git_project(&mut s, "p-a", Some(vec![old]));
    let mut rt = runtime_with(s, (1280.0, 800.0));
    open(&mut rt);
    typed(&mut rt, "old");
    rt.key(KeyEvent { key: Key::Enter, mods: Mods::default() });
    frame(&mut rt);
    assert_eq!(
        rt.state.session.worktrees.dialog.as_ref().and_then(|d| d.error.as_deref()),
        Some("A worktree for branch \"old\" already exists")
    );
    assert!(rt.state.session.worktrees.ops.is_empty());
}

#[test]
fn the_advanced_branch_list_filters_and_picks() {
    let mut rt = desktop();
    open(&mut rt);
    let request = rt.state.session.worktrees.branch_reads;
    reply(
        &mut rt,
        WorktreeFetch::Branches { project: "p-a".into(), request, root: "/w/alpha".into() },
        Ok(json!([{"name": "dev", "isRemote": false, "isCurrent": true, "hasOtherWorktree": false}, {"name": "origin/feat/a", "isRemote": true, "isCurrent": false, "hasOtherWorktree": false}])),
    );
    tap(&mut rt, "advanced");
    tap(&mut rt, "branch-existing");
    assert!(present(&rt, "worktree-branch-0"));
    assert!(!present(&rt, "worktree-branch-1"), "remotes stay hidden");
    tap(&mut rt, "show-remote");
    assert!(rt.state.session.worktrees.dialog.as_ref().unwrap().show_remote, "remotes shown");
    // Let the list's layout animation settle before tapping its second row.
    rt.frame(1.0);
    rt.frame(1.5);
    tap(&mut rt, "worktree-branch-1");
    frame(&mut rt);
    assert_eq!(rt.state.session.worktrees.dialog.as_ref().map(|d| d.selected_branch.as_str()), Some("origin/feat/a"));
    assert_eq!(rt.state.session.worktrees.dialog.as_ref().map(|d| d.name.text.as_str()), Some("a"), "the name follows the pick");
}

#[test]
fn the_rail_shows_the_picked_worktree_after_the_project_name() {
    let mut s = loaded();
    let w = Worktree {
        id: "wt-1".into(),
        name: "w".into(),
        branch: "feat/rail".into(),
        path: "/w/alpha/.termul/worktrees/w".into(),
        created_at: "t".into(),
        outside_project_root: None,
    };
    git_project(&mut s, "p-a", Some(vec![w]));
    let mut rt = runtime_with(s, (1280.0, 800.0));
    assert!(!present(&rt, "worktree-branch"));
    rt.update_if(|s, _| {
        s.layout.record.worktree_pick_by_project.insert("p-a".into(), "/w/alpha/.termul/worktrees/w".into());
        true
    });
    frame(&mut rt);
    assert!(present(&rt, "worktree-branch"));
}

#[test]
fn a_failed_branch_read_offers_retry_and_a_stale_read_is_ignored() {
    let mut rt = desktop();
    open(&mut rt);
    let first = rt.state.session.worktrees.branch_reads;
    reply(&mut rt, WorktreeFetch::Branches { project: "p-a".into(), request: first, root: "/w/alpha".into() }, Err(HttpError::Network("down".into())));
    assert!(rt.state.session.worktrees.dialog.as_ref().is_some_and(|d| d.branches_failed));
    rt.update_if(|s, _| {
        s.fetch_dialog_branches();
        true
    });
    reply(&mut rt, WorktreeFetch::Branches { project: "p-a".into(), request: first, root: "/w/alpha".into() }, Ok(json!([{ "name": "old" }])));
    assert!(rt.state.session.worktrees.dialog.as_ref().is_some_and(|d| d.branches.is_empty() && d.branches_loading), "the stale reply is dropped");
}

#[test]
fn reopening_during_a_create_keeps_its_pending_result() {
    let mut rt = desktop();
    open(&mut rt);
    typed(&mut rt, "w");
    tap(&mut rt, "create");
    let id = progress(&rt);
    rt.update_if(|s, _| s.close_top());
    open(&mut rt);
    assert_eq!(rt.state.session.worktrees.dialog.as_ref().and_then(|d| d.creating.clone()), Some(id));
}

#[test]
fn a_branch_list_from_an_old_folder_is_dropped() {
    let mut rt = desktop();
    open(&mut rt);
    let request = rt.state.session.worktrees.branch_reads;
    reply(&mut rt, WorktreeFetch::Branches { project: "p-a".into(), request, root: "/old".into() }, Ok(json!([{ "name": "x" }])));
    assert!(rt.state.session.worktrees.dialog.as_ref().is_some_and(|d| d.branches.is_empty()));
}

#[test]
fn with_no_host_link_the_create_fails_instead_of_hanging() {
    let mut rt = desktop();
    rt.state.session.worktrees.offline = true;
    open(&mut rt);
    typed(&mut rt, "w");
    tap(&mut rt, "create");
    let d = rt.state.session.worktrees.dialog.as_ref().expect("the dialog stays");
    assert!(d.creating.is_none());
    assert_eq!(d.error.as_deref(), Some(crate::worktrees::NOT_CONNECTED));
    assert!(!rt.state.session.projects.store.is_worktree_operation_locked);
    assert!(rt.state.session.worktrees.dialog_create.is_none());
}

#[test]
fn another_projects_dialog_opens_reset_while_a_create_runs() {
    let mut s = loaded();
    git_project(&mut s, "p-a", None);
    git_project(&mut s, "p-b", None);
    let mut rt = runtime_with(s, (1280.0, 800.0));
    open(&mut rt);
    typed(&mut rt, "w");
    tap(&mut rt, "create");
    let id = progress(&rt);
    rt.update_if(|s, _| {
        s.open_new_worktree("p-b");
        true
    });
    frame(&mut rt);
    let d = rt.state.session.worktrees.dialog.as_ref().expect("beta's dialog");
    assert_eq!((d.project.as_str(), d.creating.as_deref(), d.name.text.as_str()), ("p-b", None, ""));
    assert!(rt.state.session.projects.store.is_worktree_operation_locked, "alpha's create still holds the lock");

    // Alpha's create settles behind beta's dialog: the lock goes, beta's dialog stays.
    let path = "/w/alpha/.termul/worktrees/w";
    reply(&mut rt, WorktreeFetch::Create { progress: id }, Ok(json!({"name": "w", "branch": "w", "path": path, "headCommit": "a"})));
    assert!(!rt.state.session.projects.store.is_worktree_operation_locked);
    assert!(rt.state.overlays.is_open(NEW_WORKTREE));
    assert_eq!(rt.state.session.worktrees.dialog.as_ref().map(|d| d.project.as_str()), Some("p-b"));
    assert!(rt.state.session.worktrees.list_reads.contains_key("p-a"), "alpha is listed again");
}

#[test]
fn a_create_settles_after_its_dialog_closed() {
    let mut rt = desktop();
    open(&mut rt);
    typed(&mut rt, "w");
    tap(&mut rt, "create");
    let id = progress(&rt);
    rt.update_if(|s, _| s.close_top());
    frame(&mut rt);
    reply(&mut rt, WorktreeFetch::Create { progress: id }, Err(HttpError::Network("down".into())));
    assert!(!rt.state.session.projects.store.is_worktree_operation_locked);
    assert!(rt.state.session.worktrees.dialog.as_ref().is_none_or(|d| d.creating.is_none()));
}

/// The routes the worktree code sent since the last call.
fn lists(s: &State) -> Vec<Value> {
    s.session.worktrees.sent.iter().filter(|r| r.path == "/worktree/list").filter_map(|r| r.body.clone()).collect()
}

/// `useWorktreeReconciler`: the active project's worktrees are re-listed when it comes on screen
/// and every minute after, so one made outside the app (`git worktree add`) shows in the
/// switcher without a Troupe worktree action.
#[test]
fn the_active_projects_worktrees_are_relisted_on_switch_and_every_minute() {
    let mut s = loaded();
    git_project(&mut s, "p-a", None);
    git_project(&mut s, "p-b", None);
    s.session.worktrees.sent.clear();

    assert_eq!(s.worktree_reconcile_tick(10.0), Some(70.0), "on screen: listed now");
    assert_eq!(lists(&s), [json!({ "projectPath": "/w/alpha" })]);
    assert_eq!(s.worktree_reconcile_tick(40.0), Some(70.0), "the minute is not up");
    assert_eq!(lists(&s).len(), 1);
    assert_eq!(s.worktree_reconcile_tick(70.0), Some(130.0), "a minute later: listed again");
    assert_eq!(lists(&s).len(), 2);

    s.select_project("p-b");
    assert_eq!(s.worktree_reconcile_tick(71.0), Some(131.0), "another project on screen: listed at once");
    assert_eq!(lists(&s).len(), 3);
    assert_eq!(lists(&s)[2], json!({ "projectPath": "/w/beta" }));

    // The listing lands in `project.worktrees`, where the switcher and Ctrl+Shift+↑↓ read them.
    let request = s.session.worktrees.list_reads["p-b"];
    let tag = WorktreeFetch::List { project: "p-b".into(), root: "/w/beta".into(), request };
    s.worktree_replied(
        tag,
        Ok(json!([
            {"name": "beta", "branch": "main", "path": "/w/beta"},
            {"name": "made elsewhere", "branch": "feat/made-elsewhere", "path": "/w/beta/.termul/worktrees/made-elsewhere"}
        ])),
    );
    let branches: Vec<String> = s
        .project_by_id("p-b")
        .and_then(|p| p.client.worktrees.clone())
        .unwrap_or_default()
        .into_iter()
        .map(|w| w.branch)
        .collect();
    assert_eq!(branches, ["feat/made-elsewhere"]);
}

/// `useWorktreeReconciler`'s `ensureSymlinks`: a reconcile list also puts the project's
/// `symlinkDirs` into each worktree, so one made with `git worktree add` gets them within the
/// minute. Best-effort: a failed ensure only logs.
#[test]
fn a_reconcile_list_links_the_projects_symlink_dirs_into_its_worktrees() {
    let mut s = loaded();
    git_project_with_symlinks(&mut s, "p-a", &["node_modules", ".venv"]);
    s.session.worktrees.sent.clear();
    assert_eq!(s.worktree_reconcile_tick(10.0), Some(70.0));
    let request = s.session.worktrees.list_reads["p-a"];
    let tag = WorktreeFetch::List { project: "p-a".into(), root: "/w/alpha".into(), request };
    s.worktree_replied(
        tag,
        Ok(json!([
            {"name": "alpha", "branch": "main", "path": "/w/alpha"},
            {"name": "made elsewhere", "branch": "feat/made-elsewhere", "path": "/w/alpha/.termul/worktrees/made-elsewhere"}
        ])),
    );
    let links: Vec<Value> = s.session.worktrees.sent.iter().filter(|r| r.path == "/worktree/create-symlinks").filter_map(|r| r.body.clone()).collect();
    assert_eq!(
        links,
        [json!({
            "projectPath": "/w/alpha",
            "worktreePath": "/w/alpha/.termul/worktrees/made-elsewhere",
            "symlinkDirs": ["node_modules", ".venv"]
        })],
        "the project root is not a worktree and gets no links"
    );

    s.worktree_replied(WorktreeFetch::ReconcilerSymlinks, Err(HttpError::Network("down".into())));
    assert!(s.toasts.visible().is_empty(), "a best-effort symlink failure does not toast");
}


#[test]
fn a_name_filled_from_the_branch_keeps_the_keyboard() {
    let mut rt = desktop();
    open(&mut rt);
    rt.update_if(|s, _| {
        s.session.worktrees.dialog.as_mut().expect("the dialog is open").new_branch = rune::TextEdit::new("fix");
        true
    });
    frame(&mut rt);
    typed(&mut rt, "ed");
    assert_eq!(rt.state.session.worktrees.dialog.as_ref().map(|d| d.name.text.as_str()), Some("fixed"));
}

/// `git init` in a folder Troupe took for no repository: there is no commit yet, so no branch.
#[test]
fn a_listing_that_works_marks_the_project_as_a_repository() {
    let mut s = loaded();
    let flag = |s: &State| s.project_by_id("p-b").and_then(|p| p.client.is_git_repo);
    let mut list = |s: &mut State, at: f64, result: Result<Value, HttpError>| {
        s.select_project("p-b");
        s.worktree_reconcile_tick(at);
        let request = s.session.worktrees.list_reads["p-b"];
        s.worktree_replied(WorktreeFetch::List { project: "p-b".into(), root: "/w/beta".into(), request }, result);
    };
    list(&mut s, 10.0, Err(HttpError::Refused { status: 400, code: "NOT_A_GIT_REPO".into(), message: "no".into() }));
    assert_eq!(flag(&s), Some(false));
    list(&mut s, 80.0, Ok(json!([{ "name": "beta", "branch": "main", "path": "/w/beta" }])));
    assert_eq!(flag(&s), Some(true));
}
