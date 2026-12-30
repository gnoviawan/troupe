use serde_json::Value;

use crate::State;
use crate::git_tests::{answer_all, host};
use crate::tests::{connected, projects_frame, read_reply};

const GONE: &str = "/w/alpha/.termul/worktrees/gone";

fn on_alpha() -> State {
    let mut s = connected();
    s.apply(read_reply(2, Value::Null));
    s.apply(read_reply(3, Value::Null));
    s.apply(projects_frame());
    for call in 4..=10 {
        s.apply(read_reply(call, Value::Null));
    }
    s.now = 1.0;
    s.git_tick();
    answer_all(&mut s, host);
    s
}

/// The working copies whose status the driver asked for since the last call.
fn status_reads(s: &mut State) -> Vec<String> {
    s.session.git
        .unsent
        .drain(..)
        .filter(|(_, route)| route.path == "/git/status")
        .filter_map(|(_, route)| route.body.and_then(|b| b["cwd"].as_str().map(str::to_owned)))
        .collect()
}

#[test]
fn a_write_in_an_unlisted_managed_worktree_is_refused_before_any_call() {
    let mut s = on_alpha();
    assert!(s.git_write_blocked(GONE));
    assert!(s.git_busy_in(GONE), "the panel shows it as busy");
    assert!(!s.git_write_blocked("/w/alpha"), "the project folder stays writable");
    s.git_index(true, GONE.into(), vec!["a.rs".into()], None);
    assert!(s.session.git.unsent.is_empty(), "no stage call went out: {:?}", s.session.git.unsent);
    assert!(!s.session.git.mutating, "the refusal settles the write");
    assert!(
        s.toasts.visible().iter().any(|t| t.title == "Failed to stage: Error: This worktree is no longer available. Git changes are blocked until it resolves."),
        "{:?}",
        s.toasts.visible()
    );
}

#[test]
fn a_commit_and_a_push_there_fail_the_same_way() {
    let mut s = on_alpha();
    s.session.git.summary = rune::TextEdit::new("fix");
    s.git_push(GONE.into());
    assert!(s.session.git.unsent.is_empty());
    assert!(!s.session.git.pushing);
    s.git_commit_in(GONE, false);
    assert!(s.session.git.unsent.is_empty());
    assert!(!s.session.git.committing);
}

#[test]
fn the_poll_refreshes_every_tracked_working_copy() {
    let mut s = on_alpha();
    // Another working copy the store tracks (a chat folder, a Git tab).
    s.git_step(model::git::Event::RefreshStatus("/w/beta".into()));
    s.session.git.unsent.clear();
    s.now = 31.5;
    s.git_tick();
    let mut reads = status_reads(&mut s);
    reads.sort();
    assert_eq!(reads, ["/w/alpha", "/w/beta"]);
}

#[test]
fn the_poll_asks_once_a_frame_however_many_surfaces_are_due() {
    let mut s = on_alpha();
    s.now = 31.5;
    s.git_refresh_tracked();
    s.git_refresh_tracked();
    let reads = status_reads(&mut s);
    assert_eq!(reads, ["/w/alpha"], "one run, no trailing one");
}

#[test]
fn a_new_branch_is_copied_into_the_project_of_that_folder_only() {
    let mut s = on_alpha();
    s.branch_synced("/w/alpha", "topic");
    assert_eq!(s.active_project().and_then(|p| p.client.git_branch.clone()).as_deref(), Some("topic"));
    let others: Vec<_> = s.session.projects.store.projects.iter().filter(|p| p.path.as_deref() != Some("/w/alpha")).map(|p| p.client.git_branch.clone()).collect();
    assert!(others.iter().all(|b| b.as_deref() != Some("topic")), "{others:?}");
    s.branch_synced("/w/nowhere", "ghost");
    assert_eq!(s.active_project().and_then(|p| p.client.git_branch.clone()).as_deref(), Some("topic"));
}

#[test]
fn commit_is_not_offered_in_an_unlisted_managed_worktree() {
    // `canCommit` starts with `!writesBlocked` (`use-git-actions.ts:284-290`). Both working
    // copies get a staged file and a summary, so only the write block tells them apart.
    let mut s = on_alpha();
    for cwd in [GONE, "/w/alpha/other"] {
        let context = model::git::CommitContext { staged_count: 1, has_head: true, ..Default::default() };
        s.session.git.cache.commit_contexts.insert(model::workspace::normalize_path(cwd), context);
        let draft = crate::git::CommitDraft { summary: rune::TextEdit::new("fix"), ..Default::default() };
        s.session.git.others.insert(model::workspace::normalize_path(cwd), draft);
    }
    assert!(!s.git_write_blocked("/w/alpha/other"), "a plain folder is writable");
    assert!(s.git_can_commit_in("/w/alpha/other"), "an eligible commit is offered there");
    assert!(!s.git_can_commit_in(GONE), "the same commit is not offered in the unresolved worktree");
}
