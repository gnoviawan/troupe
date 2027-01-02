use serde_json::json;

use super::*;
use crate::prefs::ClientFields;

fn project(path: &str, git: bool, worktrees: Vec<Worktree>) -> Project {
    Project {
        id: "p1".into(),
        name: "Proj".into(),
        color: "blue".into(),
        path: Some(path.into()),
        is_active: None,
        is_default: None,
        is_archived: None,
        client: ClientFields { is_git_repo: Some(git), worktrees: Some(worktrees), ..ClientFields::default() },
    }
}

fn wt(id: &str, name: &str, branch: &str, path: &str) -> Worktree {
    Worktree {
        id: id.into(),
        name: name.into(),
        branch: branch.into(),
        path: path.into(),
        created_at: "2026-01-01T00:00:00.000Z".into(),
        outside_project_root: None,
    }
}

#[test]
fn sanitize_matches_the_dialog() {
    assert_eq!(sanitize_branch_name("try new hero"), "try-new-hero");
    assert_eq!(sanitize_branch_name("feature/x_y.z"), "feature/x_y.z");
    assert_eq!(sanitize_branch_name("--a!!b--"), "a-b");
    assert_eq!(sanitize_branch_name("---"), "");
    assert_eq!(sanitize_branch_name("é😀x"), "x");
    assert_eq!(sanitize_branch_name("-"), "");
}

#[test]
fn the_name_follows_the_branch_until_typed() {
    let mut f = Form { new_branch_name: "Feat One".into(), ..Form::default() };
    assert_eq!(f.auto_name().as_deref(), Some("Feat-One"));
    f.worktree_name = "mine".into();
    assert_eq!(f.auto_name(), None);
    let e = Form { branch_type: BranchType::Existing, selected_branch: "origin/fix/a".into(), ..Form::default() };
    assert_eq!(e.auto_name().as_deref(), Some("a"));
}

#[test]
fn validate_in_reacts_order() {
    let p = project("/repo", true, vec![wt("w1", "old", "old", "/repo/.termul/worktrees/old")]);
    let mut f = Form::default();
    assert_eq!(f.validate(&project("/repo", false, vec![]), false).as_deref(), Some("Project is not a git repository"));
    assert_eq!(f.validate(&p, true).as_deref(), Some("Another worktree operation is in progress"));
    assert_eq!(f.validate(&p, false).as_deref(), Some("Name is required"));
    f.worktree_name = "---".into();
    assert_eq!(f.validate(&p, false).as_deref(), Some("Name contains no usable characters"));
    f.worktree_name = "old".into();
    assert_eq!(f.validate(&p, false).as_deref(), Some("A worktree for branch \"old\" already exists"));
    f.worktree_name = "new one".into();
    assert_eq!(f.validate(&p, false), None);
    assert_eq!(f.branch(), "new-one");
    f.branch_type = BranchType::Existing;
    assert_eq!(f.validate(&p, false).as_deref(), Some("Select a branch"));
    f.worktree_name = "x".repeat(240);
    f.selected_branch = "main".into();
    assert_eq!(f.validate(&p, false).as_deref(), Some("Path too long"));
}

#[test]
fn hints_and_preview() {
    let mut f = Form { worktree_name: "My Thing".into(), ..Form::default() };
    assert_eq!(f.branch_placeholder(), "My-Thing");
    assert_eq!(f.branch_hint(), "Defaults to the name above.");
    f.new_branch_name = "a b".into();
    assert_eq!(f.branch_hint(), "Will be sanitized to: a-b");
    assert_eq!(path_preview("/repo", ""), "/repo/.termul/worktrees/<name>/");
    assert_eq!(path_preview("", "x"), "<select a project>");
}

#[test]
fn the_request_body_streams_progress() {
    let f = Form { worktree_name: "w".into(), start_ref: "main".into(), ..Form::default() };
    let body = f.request("/repo").body("pid");
    assert_eq!(
        body,
        json!({"projectPath": "/repo", "name": "w", "branch": "w", "isNewBranch": true, "startRef": "main", "progressId": "pid", "streamProgress": true})
    );
    let f = Form { branch_type: BranchType::Existing, selected_branch: "dev".into(), worktree_name: "dev".into(), ..Form::default() };
    let body = f.request("/repo").body("pid");
    assert_eq!(body["isNewBranch"], json!(false));
    assert!(body.get("startRef").is_none());
}

#[test]
fn branches_sort_local_current_then_name() {
    let b = |name: &str, remote: bool, current: bool| Branch { name: name.into(), is_remote: remote, is_current: current };
    let all = vec![b("origin/main", true, false), b("zeta", false, false), b("Alpha", false, false), b("dev", false, true)];
    let names = |v: Vec<&Branch>| v.into_iter().map(|b| b.name.clone()).collect::<Vec<_>>();
    assert_eq!(names(visible_branches(&all, false, "")), ["dev", "Alpha", "zeta"]);
    assert_eq!(names(visible_branches(&all, true, "")), ["dev", "Alpha", "zeta", "origin/main"]);
    assert_eq!(names(visible_branches(&all, true, "MA")), ["origin/main"]);
}

#[test]
fn progress_collapses_the_counter_and_caps_the_log() {
    let mut op = Op::begin(Some("feat".into()));
    op.handle_line("preparing");
    assert_eq!(op.status, Status::Preparing);
    op.handle_line("Preparing worktree (new branch 'feat')");
    assert_eq!(op.status, Status::Running);
    op.handle_line("Updating files:  10% (1/10)");
    op.handle_line("Updating files:  40% (4/10)");
    assert_eq!(op.lines.len(), 2);
    assert_eq!(op.percent, Some(40));
    let card = op.card();
    assert_eq!(card.title, "Creating worktree..");
    assert_eq!(card.trailing, "feat · 40%");
    assert_eq!(card.steps[0].2, Step::Done);
    assert_eq!(card.steps[1], ("Checking out files".into(), Some("40%".into()), Step::Active));
    for n in 0..250 {
        op.append_line(&format!("line {n}"));
    }
    assert_eq!(op.lines.len(), MAX_PROGRESS_LINES);
    assert_eq!(op.dropped, 52);
    op.handle_line("done");
    let card = op.card();
    assert_eq!(card.title, "Worktree created..");
    assert_eq!(card.trailing, "feat");
    assert!(card.steps.iter().all(|s| s.2 == Step::Done));
}

#[test]
fn a_sentinel_fails_but_git_errors_do_not() {
    let mut op = Op::begin(None);
    op.handle_line("fatal: something");
    assert_eq!(op.status, Status::Running);
    op.handle_line("termul:error: branch exists");
    assert_eq!(op.status, Status::Error);
    let card = op.card();
    assert!(card.failed);
    assert_eq!(card.error.as_deref(), Some("branch exists"));
    assert_eq!(card.steps[0].2, Step::Error);
}

#[test]
fn frames_parse() {
    assert_eq!(Frame::of(&json!({"type": "preparing", "progressId": "x"})), Some(Frame::Preparing));
    assert_eq!(Frame::of(&json!({"type": "progress", "line": "a"})), Some(Frame::Progress("a".into())));
    assert_eq!(Frame::of(&json!({"type": "result", "result": {"success": true}})), Some(Frame::Result(json!({"success": true}))));
    assert_eq!(Frame::of(&json!({"type": "other"})), None);
}

#[test]
fn listed_decodes_with_and_without_the_create_warning() {
    let with: Listed = serde_json::from_value(json!({
        "name": "a", "branch": "a", "path": "/repo/.termul/worktrees/a", "headCommit": "",
        "warning": "Worktree created, but Troupe couldn't update .gitignore: Permission denied"
    })).unwrap();
    assert_eq!(
        with.warning.as_deref(),
        Some("Worktree created, but Troupe couldn't update .gitignore: Permission denied")
    );
    let without: Listed = serde_json::from_value(json!({
        "name": "a", "branch": "a", "path": "/repo/.termul/worktrees/a", "headCommit": ""
    })).unwrap();
    assert_eq!(without.warning, None);
}

#[test]
fn ids_match_the_web_reconciler() {
    assert_eq!(worktree_id_for_path("/repo/.termul/worktrees/feat", 0), "wt-0cad93d799d029");
    assert_eq!(worktree_id_for_path("/repo/.termul/worktrees/feat/", 1), "wt-14da25ab2a28f1");
    assert_eq!(worktree_id_for_path("C:\\work\\é😀", 0), "wt-0d25ce33923b84");
}

#[test]
fn merge_keeps_ids_adds_new_and_prunes() {
    let stored = vec![wt("keep", "a", "old", "/repo/.termul/worktrees/a"), wt("gone", "b", "b", "/repo/.termul/worktrees/b")];
    let listed = vec![
        Listed { name: "repo".into(), branch: "main".into(), path: "/repo".into(), outside_project_root: false, warning: None },
        Listed { name: "a".into(), branch: "renamed".into(), path: "/repo/.termul/worktrees/a/".into(), outside_project_root: false, warning: None },
        Listed { name: "c".into(), branch: "c".into(), path: "/elsewhere/c".into(), outside_project_root: true, warning: None },
    ];
    let merged = merge_worktrees(&stored, &listed, "/repo", "now");
    assert_eq!(merged.len(), 2);
    assert_eq!(merged[0].id, "keep");
    assert_eq!(merged[0].branch, "renamed");
    assert_eq!(merged[1].id, worktree_id_for_path("/elsewhere/c", 0));
    assert_eq!(merged[1].created_at, "now");
    assert_eq!(merged[1].outside_project_root, Some(true));
}

#[test]
fn the_pick_resolves_a_listed_worktree() {
    let mut outside = wt("o", "o", "o", "/x/o");
    outside.outside_project_root = Some(true);
    let p = project("/repo", true, vec![wt("w", "w", "feat", "/repo/.termul/worktrees/w"), outside]);
    assert_eq!(active_worktree(&p, Some("/repo/.termul/worktrees/w/")).map(|w| w.id.as_str()), Some("w"));
    assert_eq!(active_worktree(&p, Some("/x/o")), None);
    assert_eq!(active_worktree(&p, None), None);
    assert_eq!(worktree_label(&wt("a", "name", "", "/p")), "name");
}

#[test]
fn launcher_choices() {
    assert_eq!(existing_reason(&[]), Some("No worktrees yet"));
    let mut o = wt("o", "o", "o", "/x");
    o.outside_project_root = Some(true);
    assert_eq!(existing_reason(&[o.clone()]), Some(OUTSIDE_PROJECT_ROOT_REASON));
    assert_eq!(existing_reason(&[o, wt("a", "a", "a", "/repo/a")]), None);
    let info = BaseInfo { default_base: "main".into(), current_branch: Some("dev".into()), is_detached: false };
    let got = base_options(Some(&info), Some("dev"), &["dev".into(), "main".into(), "feat".into()]);
    assert_eq!(got, [("dev".into(), "dev (current)".into()), ("main".into(), "main".into()), ("feat".into(), "feat".into())]);
    assert_eq!(launch_names("ab12cd34", false), ("ab12cd34".into(), "chat/ab12cd34".into()));
    assert_eq!(launch_names("ab12cd34", true), ("ab12cd34-2".into(), "chat/ab12cd34-2".into()));
    assert!(is_collision("BRANCH_EXISTS") && !is_collision("NOT_A_GIT_REPO"));
}
