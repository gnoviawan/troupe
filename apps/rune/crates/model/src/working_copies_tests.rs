use super::*;
use crate::prefs::{ClientFields, Worktree};

fn project(path: &str, git: bool, worktrees: Vec<Worktree>) -> Project {
    Project {
        id: "p1".into(),
        name: "Proj".into(),
        color: "blue".into(),
        path: Some(path.into()),
        is_active: None,
        is_default: None,
        is_archived: None,
        client: ClientFields {
            is_git_repo: Some(git),
            git_branch: Some("main".into()),
            worktrees: Some(worktrees),
            ..ClientFields::default()
        },
    }
}

fn wt(id: &str, branch: &str, path: &str) -> Worktree {
    Worktree {
        id: id.into(),
        name: format!("{id}-name"),
        branch: branch.into(),
        path: path.into(),
        created_at: "2026-01-01T00:00:00.000Z".into(),
        outside_project_root: None,
    }
}

fn three() -> Project {
    let mut outside = wt("w3", "ext", "/elsewhere/ext");
    outside.outside_project_root = Some(true);
    project(
        "/repo",
        true,
        vec![wt("w2", "b-two", "/repo/.termul/worktrees/two"), wt("w1", "", "/repo/.termul/worktrees/one"), outside],
    )
}

#[test]
fn the_deepest_working_copy_holds_a_path() {
    let p = three();
    assert_eq!(working_copy_key("/repo/src/a.rs", &p).as_deref(), Some("/repo"));
    assert_eq!(working_copy_key("/repo/.termul/worktrees/two/x", &p).as_deref(), Some("/repo/.termul/worktrees/two"));
    // An unlisted managed worktree folder is no working copy, not the project folder.
    assert_eq!(working_copy_key("/repo/.termul/worktrees/gone/x", &p), None);
    assert_eq!(working_copy_key("/repository/x", &p), None);
    assert_eq!(working_copy_key("", &p), None);
}

#[test]
fn rows_list_the_folder_then_each_worktree() {
    let p = three();
    let tabs = vec!["/repo/a".to_owned(), "/repo/.termul/worktrees/one/b".to_owned(), "/repo/.termul/worktrees/one/c".to_owned()];
    let running = vec!["/repo/.termul/worktrees/two".to_owned()];
    let rows = workspace_rows(&p, &tabs, &running);
    let labels: Vec<_> = rows.iter().map(|r| r.label.as_str()).collect();
    assert_eq!(labels, ["main", "b-two", "w1-name", "ext"]);
    assert_eq!(rows[0].kind, RowKind::Project);
    assert_eq!(rows[0].open_tab_count, 1);
    assert_eq!(rows[2].open_tab_count, 2);
    assert!(rows[1].running && !rows[0].running);
    assert!(rows[3].outside_project_root);
    // Not a git repo: the folder row only, labelled Workspace with no branch.
    let mut plain = project("/plain", false, vec![wt("w", "b", "/plain/w")]);
    plain.client.git_branch = None;
    let rows = workspace_rows(&plain, &[], &[]);
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].label, WORKSPACE_ROW_FALLBACK_LABEL);
}

#[test]
fn the_filter_and_the_create_name_follow_the_query() {
    let p = three();
    let rows = workspace_rows(&p, &[], &[]);
    assert_eq!(filter_rows(&rows, "  ").len(), 4);
    assert_eq!(filter_rows(&rows, "TWO").len(), 1);
    assert_eq!(worktree_name_from_query("  my new  idea! "), "my-new-idea");
    assert_eq!(worktree_name_from_query("feat/x_y.z"), "feat/x_y.z");
    assert_eq!(worktree_name_from_query("!!"), "");
}

#[test]
fn the_keys_cycle_among_usable_worktrees_by_path() {
    let p = three();
    let one = "/repo/.termul/worktrees/one";
    let two = "/repo/.termul/worktrees/two";
    assert_eq!(cycle_pick(&p, None, 1).as_deref(), Some(one));
    assert_eq!(cycle_pick(&p, None, -1).as_deref(), Some(two));
    assert_eq!(cycle_pick(&p, Some(one), 1).as_deref(), Some(two));
    assert_eq!(cycle_pick(&p, Some(two), 1).as_deref(), Some(one));
    assert_eq!(cycle_pick(&p, Some(one), -1).as_deref(), Some(two));
    // A pick outside the project root counts as the project folder.
    assert_eq!(cycle_pick(&p, Some("/elsewhere/ext"), 1).as_deref(), Some(one));
    assert_eq!(cycle_pick(&project("/r", true, vec![]), None, 1), None);
    assert_eq!(picked_key(&p, Some(two)).as_deref(), Some(two));
    assert_eq!(picked_key(&p, Some("/gone")).as_deref(), Some("/repo"));
}

#[test]
fn the_switcher_refuses_before_git_runs() {
    let p = three();
    assert_eq!(create_refusal(&p, "x", true).as_deref(), Some("Another worktree operation is in progress"));
    assert_eq!(create_refusal(&p, "b-two", false).as_deref(), Some("A worktree for branch \"b-two\" already exists"));
    assert_eq!(create_refusal(&p, "w1-name", false).as_deref(), Some("A worktree for branch \"w1-name\" already exists"));
    assert_eq!(create_refusal(&p, &"n".repeat(230), false).as_deref(), Some("Path too long"));
    assert_eq!(create_refusal(&p, "fresh", false), None);
    let mut none = p.clone();
    none.path = None;
    assert_eq!(create_refusal(&none, "fresh", false).as_deref(), Some("Project has no folder"));
}

#[test]
fn the_busy_dialog_names_what_still_runs() {
    assert_eq!(describe_bound_entities(2, 1), "2 chats and 1 terminal");
    assert_eq!(describe_bound_entities(1, 0), "1 chat");
    assert_eq!(describe_bound_entities(0, 0), "");
    let delete = busy_copy(BusyKind::Delete, "App", 1, 0);
    assert_eq!(delete.title, "Delete \"App\"?");
    assert_eq!(
        delete.message,
        "1 chat is still running in this project. Deleting it stops everything that is running there first. This cannot be undone."
    );
    assert_eq!(delete.confirm, "Stop and delete");
    let archive = busy_copy(BusyKind::Archive, "App", 0, 0);
    assert_eq!(archive.message, "Chats or terminals are still running in this project. Archiving it stops everything that is running there first.");
    assert_eq!(archive.confirm, "Stop and archive");
    let mv = busy_copy(BusyKind::Move, "App", 2, 2);
    assert_eq!(mv.title, "Change the folder of \"App\"?");
    assert!(mv.message.starts_with("2 chats and 2 terminals are still running"));
    assert_eq!(mv.confirm, "Stop and change folder");
}

#[test]
fn the_active_working_copy_is_the_tab_s_then_the_pick_then_the_project_folder() {
    let p = three();
    let resolved = |s: &str| Some(ActiveCopy::Resolved(s.to_owned()));
    assert_eq!(active_working_copy(&p, Some("/repo/.termul/worktrees/two/src/a.rs"), None), resolved("/repo/.termul/worktrees/two"));
    assert_eq!(active_working_copy(&p, Some("/repo/src/a.rs"), Some("/repo/.termul/worktrees/one")), resolved("/repo"), "the tab wins over the pick");
    assert_eq!(active_working_copy(&p, None, Some("/repo/.termul/worktrees/one")), resolved("/repo/.termul/worktrees/one"));
    assert_eq!(active_working_copy(&p, Some("/tmp/x"), Some("/elsewhere/ext")), resolved("/repo"), "an unusable pick is the folder");
    assert_eq!(active_working_copy(&p, Some("/repo/.termul/worktrees/gone/a"), None), Some(ActiveCopy::Unresolved));
    assert_eq!(working_copy_key("/repo/.termul/worktrees/gone/a", &p), None);
}
