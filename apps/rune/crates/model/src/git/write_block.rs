//! `isGitWriteBlocked` (`lib/active-working-copy.ts`): the store refuses a git write in a
//! working copy that is unresolved for its project (`assertWritable`).

use super::Event;
use crate::projects::Project;
use crate::working_copies::{ActiveCopy, working_copy_of};

/// The error a blocked write rejects with.
pub const WRITE_BLOCKED_MESSAGE: &str = "This worktree is no longer available. Git changes are blocked until it resolves.";

/// True when `cwd` is a path git writes must refuse: unresolved for some project (a managed
/// worktree folder no listed worktree contains) and resolved for none. Paths no project knows
/// are explicit paths and stay writable.
#[must_use]
pub fn is_write_blocked(cwd: Option<&str>, projects: &[Project]) -> bool {
    let Some(cwd) = cwd.filter(|c| !c.is_empty()) else { return false };
    let mut unresolved = false;
    for project in projects {
        match working_copy_of(cwd, project) {
            Some(ActiveCopy::Resolved(_)) => return false,
            Some(ActiveCopy::Unresolved) => unresolved = true,
            None => {}
        }
    }
    unresolved
}

/// The working copy a store write acts in (the actions that call `assertWritable`).
pub(super) fn write_cwd(event: &Event) -> Option<&str> {
    use Event as E;
    match event {
        E::StageFile(cwd, _)
        | E::UnstageFile(cwd, _)
        | E::DiscardFile(cwd, _)
        | E::StageFiles(cwd, _)
        | E::UnstageFiles(cwd, _)
        | E::DiscardFiles(cwd, _)
        | E::StageHunk(cwd, _, _)
        | E::UnstageHunk(cwd, _, _)
        | E::Commit(cwd, _, _, _)
        | E::Push(cwd)
        | E::StashSave(cwd, _, _)
        | E::StashApply(cwd, _)
        | E::StashPop(cwd, _)
        | E::StashDrop(cwd, _)
        | E::BranchSwitch(cwd, _)
        | E::BranchCreate(cwd, _) => Some(cwd),
        _ => None,
    }
}

#[cfg(test)]
#[path = "write_block_props_tests.rs"]
mod props_tests;
