//! `isGitWriteBlocked` (`active-working-copy.test.ts`) and the store's `assertWritable`.

use serde_json::json;

use super::*;
use crate::prefs::{ClientFields, Worktree};
use crate::projects::Project;

fn project(path: &str, worktrees: Vec<Worktree>) -> Project {
    Project {
        id: "p1".into(),
        name: "P".into(),
        color: "blue".into(),
        path: Some(path.into()),
        is_active: None,
        is_default: None,
        is_archived: None,
        client: ClientFields { is_git_repo: Some(true), worktrees: Some(worktrees), ..ClientFields::default() },
    }
}

fn wt(id: &str, path: &str) -> Worktree {
    Worktree { id: id.into(), name: id.into(), branch: format!("b-{id}"), path: path.into(), created_at: "2026-01-01T00:00:00.000Z".into(), outside_project_root: None }
}

fn listed() -> Vec<Project> {
    vec![project("E:/p", vec![wt("a", "E:/p/.termul/worktrees/a"), wt("b", "E:/p/.termul/worktrees/b")])]
}

#[test]
fn an_unlisted_managed_worktree_path_is_blocked() {
    let projects = listed();
    assert!(is_write_blocked(Some("E:/p/.termul/worktrees/gone"), &projects));
    assert!(is_write_blocked(Some("E:\\p\\.termul\\worktrees\\gone\\src"), &projects));
}

#[test]
fn listed_worktrees_the_project_folder_and_unknown_paths_stay_writable() {
    let projects = listed();
    assert!(!is_write_blocked(Some("E:/p/.termul/worktrees/a"), &projects));
    assert!(!is_write_blocked(Some("E:/p"), &projects));
    assert!(!is_write_blocked(Some("D:/elsewhere"), &projects));
    assert!(!is_write_blocked(Some(""), &projects));
    assert!(!is_write_blocked(None, &projects));
}

#[test]
fn a_path_another_project_resolves_is_writable() {
    let mut projects = listed();
    projects.push(project("E:/p/.termul/worktrees/gone", Vec::new()));
    assert!(!is_write_blocked(Some("E:/p/.termul/worktrees/gone"), &projects));
}

#[test]
fn a_blocked_write_settles_with_the_message_and_makes_no_call() {
    let mut state = State::default();
    let projects = listed();
    let gone = "E:/p/.termul/worktrees/gone";
    let writes = [
        Event::StageFiles(gone.into(), vec!["a".into()]),
        Event::UnstageFile(gone.into(), "a".into()),
        Event::DiscardFiles(gone.into(), Vec::new()),
        Event::StageHunk(gone.into(), "a".into(), "p".into()),
        Event::Commit(gone.into(), "s".into(), String::new(), false),
        Event::Push(gone.into()),
        Event::StashSave(gone.into(), None, None),
        Event::StashDrop(gone.into(), 0),
        Event::BranchSwitch(gone.into(), "x".into()),
        Event::BranchCreate(gone.into(), "x".into()),
    ];
    for event in writes {
        let step = step_in(&mut state, event, 0.0, &projects);
        let task = step.task.expect("a task");
        assert!(!step.effects.iter().any(|e| matches!(e, Effect::Call { .. })), "{:?}", step.effects);
        let log = step.effects.iter().find_map(|e| match e {
            Effect::Log { message, .. } => Some(message.as_str()),
            _ => None,
        });
        assert_eq!(log, Some("[git-status] write blocked for unresolved working copy e:/p/.termul/worktrees/gone"));
        let settled = step.effects.iter().find_map(|e| match e {
            Effect::Settled { task: t, outcome } if *t == task => Some(outcome.clone()),
            _ => None,
        });
        assert_eq!(settled, Some(Err(Failure::new(WRITE_BLOCKED_MESSAGE))));
    }
}

#[test]
fn reads_and_writes_in_a_resolved_working_copy_step_as_usual() {
    let mut state = State::default();
    let projects = listed();
    let gone = "E:/p/.termul/worktrees/gone";
    let read = step_in(&mut state, Event::RefreshStatus(gone.into()), 0.0, &projects);
    assert!(read.effects.iter().any(|e| matches!(e, Effect::Call { .. })), "a read is never blocked");
    let write = step_in(&mut state, Event::Push("E:/p/.termul/worktrees/a".into()), 0.0, &projects);
    assert!(write.effects.iter().any(|e| matches!(e, Effect::Call { call: Call::Push { .. }, .. })));
    let elsewhere = step_in(&mut state, Event::Push("D:/other".into()), 0.0, &projects);
    assert!(elsewhere.effects.iter().any(|e| matches!(e, Effect::Call { call: Call::Push { .. }, .. })));
}

#[test]
fn a_switched_or_created_branch_is_synced_into_the_project_after_the_refresh() {
    let mut state = State::default();
    for event in [Event::BranchSwitch("/p".into(), "dev".into()), Event::BranchCreate("/p".into(), "topic".into())] {
        let name = match &event {
            Event::BranchSwitch(_, name) | Event::BranchCreate(_, name) => name.clone(),
            _ => unreachable!(),
        };
        let mut effects = step(&mut state, event, 0.0).effects;
        let mut synced = None;
        for _ in 0..20 {
            let Some(task) = effects.iter().find_map(|e| match e {
                Effect::Call { task, .. } => Some(*task),
                _ => None,
            }) else {
                break;
            };
            let call = effects.iter().find_map(|e| match e {
                Effect::Call { call, .. } => Some(call.clone()),
                _ => None,
            });
            let reply = match call {
                Some(Call::Status { .. }) => json!([]),
                Some(Call::CommitContext { .. }) => json!({ "branch": name, "hasUpstream": false, "ahead": 0, "behind": 0, "stagedCount": 0, "hasHead": false, "lastSubject": "", "lastBody": "" }),
                Some(Call::DiffStat { .. }) => json!({ "added": 0, "removed": 0 }),
                Some(Call::StashList { .. } | Call::BranchList { .. }) => json!([]),
                _ => json!(null),
            };
            effects = step(&mut state, Event::Reply(task, Ok(reply)), 0.0).effects;
            if let Some(e) = effects.iter().find(|e| matches!(e, Effect::BranchSynced { .. })) {
                synced = Some(e.clone());
            }
        }
        assert!(matches!(synced, Some(Effect::BranchSynced { cwd, name: n }) if cwd == "/p" && n == name), "{name}");
    }
}
