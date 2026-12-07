//! Switching between a project's working copies: the Rail worktree switcher's rows
//! (`workspace-rows.ts`, `workingCopyOf`), the `worktreeSwitch*` keys' cycle
//! (`use-worktree-shortcuts.ts`), the switcher's create refusals (`use-create-worktree.ts`)
//! and the copy of `ProjectBusyDialog`, which asks before the host stops what still runs in a
//! project it was told to delete, archive or move.

use crate::projects::Project;
use crate::workspace::normalize_path;
use crate::worktrees::{MAX_TARGET_PATH, worktree_label};

/// `WORKSPACE_ROW_FALLBACK_LABEL`: the project-folder row of a folder with no branch.
pub const WORKSPACE_ROW_FALLBACK_LABEL: &str = "Workspace";

/// The managed worktree folder under a project (`MANAGED_SEGMENTS`).
const MANAGED_SEGMENTS: &str = ".termul/worktrees";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RowKind {
    Project,
    Worktree,
}

/// One working copy in the switcher (`WorkspaceRow`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WorkspaceRow {
    /// `normalizePath(path)`: identity for comparisons and keys.
    pub key: String,
    pub kind: RowKind,
    pub worktree_id: Option<String>,
    /// Stored, display-case path; usable as a cwd and as the pick value.
    pub path: String,
    pub label: String,
    /// Listed but not usable here.
    pub outside_project_root: bool,
    /// Tabs whose path resolves to this row.
    pub open_tab_count: usize,
    /// A busy chat or an active terminal runs in this row.
    pub running: bool,
}

fn contains_key(parent: &str, key: &str) -> bool {
    key == parent || key.starts_with(&if parent.ends_with('/') { parent.to_owned() } else { format!("{parent}/") })
}

/// `WorkingCopy`: the folder an action runs in.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ActiveCopy {
    /// The stored, display-case path of the project folder or a listed worktree.
    Resolved(String),
    /// A path inside a managed worktree folder no listed worktree holds: actions refuse it.
    Unresolved,
}

/// `workingCopyOf`: the deepest working copy (the project folder or a listed worktree)
/// holding `path`. A path inside an unlisted managed worktree folder is unresolved, never the
/// project folder.
#[must_use]
pub fn working_copy_of(path: &str, project: &Project) -> Option<ActiveCopy> {
    let key = normalize_path(path);
    if key.is_empty() {
        return None;
    }
    let root = project.path.as_deref().map(|p| (normalize_path(p), p.to_owned())).filter(|(k, _)| !k.is_empty());
    let mut best: Option<(String, String, RowKind)> = None;
    let candidates = root.iter().map(|(k, p)| (k.clone(), p.clone(), RowKind::Project)).chain(
        project
            .client
            .worktrees
            .iter()
            .flatten()
            .map(|w| (normalize_path(&w.path), w.path.clone(), RowKind::Worktree))
            .filter(|(k, _, _)| !k.is_empty()),
    );
    for (candidate, path, kind) in candidates {
        if contains_key(&candidate, &key) && best.as_ref().is_none_or(|(b, _, _)| candidate.len() > b.len()) {
            best = Some((candidate, path, kind));
        }
    }
    if let Some((_, path, RowKind::Worktree)) = best {
        return Some(ActiveCopy::Resolved(path));
    }
    if let Some((root, _)) = &root {
        let prefix = format!("{}/{MANAGED_SEGMENTS}/", root.trim_end_matches('/'));
        if key.starts_with(&prefix) && key.len() > prefix.len() {
            return Some(ActiveCopy::Unresolved);
        }
    }
    best.map(|(_, path, _)| ActiveCopy::Resolved(path))
}

/// `workingCopyOf`, resolved only: the key of the deepest working copy holding `path`.
#[must_use]
pub fn working_copy_key(path: &str, project: &Project) -> Option<String> {
    match working_copy_of(path, project)? {
        ActiveCopy::Resolved(path) => Some(normalize_path(&path)),
        ActiveCopy::Unresolved => None,
    }
}

/// `resolveActiveWorkingCopy`: the working copy the active tab's path (`tabPath`) is in, else
/// the switcher pick's listed, usable worktree, else the project folder.
#[must_use]
pub fn active_working_copy(project: &Project, tab_path: Option<&str>, pick: Option<&str>) -> Option<ActiveCopy> {
    if let Some(copy) = tab_path.filter(|p| !p.trim().is_empty()).and_then(|p| working_copy_of(p, project)) {
        return Some(copy);
    }
    if let Some(w) = crate::worktrees::active_worktree(project, pick) {
        return Some(ActiveCopy::Resolved(w.path.clone()));
    }
    project.path.clone().filter(|p| !normalize_path(p).is_empty()).map(ActiveCopy::Resolved)
}

/// `projectFolderLabel`: the folder's branch, else `Workspace`.
#[must_use]
pub fn project_folder_label(project: &Project) -> String {
    project
        .client
        .git_branch
        .clone()
        .filter(|b| !b.is_empty())
        .unwrap_or_else(|| WORKSPACE_ROW_FALLBACK_LABEL.to_owned())
}

/// `buildWorkspaceRows`: the project folder first, then every listed worktree in listed
/// order. `tab_paths` are the paths of every open tab (see `tabPath`); `running_cwds` the
/// folders of the project's busy chats and active terminals. A project with no usable path
/// has no folder row; one that is not a git repo shows the folder row only.
#[must_use]
pub fn workspace_rows(project: &Project, tab_paths: &[String], running_cwds: &[String]) -> Vec<WorkspaceRow> {
    let count = |key: &str| tab_paths.iter().filter(|p| working_copy_key(p, project).as_deref() == Some(key)).count();
    let running = |key: &str| running_cwds.iter().any(|p| working_copy_key(p, project).as_deref() == Some(key));
    let mut rows = Vec::new();
    if let Some(path) = project.path.as_deref() {
        let key = normalize_path(path);
        if !key.is_empty() {
            rows.push(WorkspaceRow {
                open_tab_count: count(&key),
                running: running(&key),
                key,
                kind: RowKind::Project,
                worktree_id: None,
                path: path.to_owned(),
                label: project_folder_label(project),
                outside_project_root: false,
            });
        }
    }
    if project.client.is_git_repo != Some(true) {
        return rows;
    }
    for w in project.client.worktrees.iter().flatten() {
        let key = normalize_path(&w.path);
        if key.is_empty() {
            continue;
        }
        rows.push(WorkspaceRow {
            open_tab_count: count(&key),
            running: running(&key),
            key,
            kind: RowKind::Worktree,
            worktree_id: Some(w.id.clone()),
            path: w.path.clone(),
            label: worktree_label(w).to_owned(),
            outside_project_root: w.outside_project_root == Some(true),
        });
    }
    rows
}

/// `filterWorkspaceRows`: a case-insensitive substring of the label; a blank query keeps all.
#[must_use]
pub fn filter_rows<'a>(rows: &'a [WorkspaceRow], query: &str) -> Vec<&'a WorkspaceRow> {
    let needle = query.trim().to_lowercase();
    rows.iter().filter(|r| needle.is_empty() || r.label.to_lowercase().contains(&needle)).collect()
}

/// `worktreeNameFromQuery`: anything outside `[a-zA-Z0-9/_.-]` becomes `-`, runs of dashes
/// collapse and one dash is trimmed from each edge; empty when nothing usable is left.
#[must_use]
pub fn worktree_name_from_query(query: &str) -> String {
    let mapped: String = query
        .trim()
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() || matches!(c, '/' | '_' | '.' | '-') { c } else { '-' })
        .collect();
    let mut out = String::with_capacity(mapped.len());
    for c in mapped.chars() {
        if c == '-' && out.ends_with('-') {
            continue;
        }
        out.push(c);
    }
    let out = out.strip_prefix('-').unwrap_or(&out);
    out.strip_suffix('-').unwrap_or(out).to_owned()
}

/// The key of the row the pick names (`pickedWorkingCopy`): a listed, usable worktree, else
/// the project folder.
#[must_use]
pub fn picked_key(project: &Project, pick: Option<&str>) -> Option<String> {
    if let Some(w) = crate::worktrees::active_worktree(project, pick) {
        return Some(normalize_path(&w.path));
    }
    project.path.as_deref().map(normalize_path).filter(|k| !k.is_empty())
}

/// `cyclePick`: the pick after `step` (+1 next, -1 previous) over the usable worktrees ordered
/// by canonical path, wrapping among worktrees only. From the project folder, next goes to
/// the first and previous to the last. None when the project has no usable worktree.
#[must_use]
pub fn cycle_pick(project: &Project, pick: Option<&str>, step: i32) -> Option<String> {
    let mut order: Vec<_> = project
        .client
        .worktrees
        .iter()
        .flatten()
        .filter(|w| w.outside_project_root != Some(true))
        .map(|w| (normalize_path(&w.path), w))
        .collect();
    if order.is_empty() {
        return None;
    }
    order.sort_by(|a, b| a.0.cmp(&b.0));
    let current = crate::worktrees::active_worktree(project, pick);
    let n = order.len() as i32;
    let at = current.and_then(|c| order.iter().position(|(_, w)| w.id == c.id));
    let next = match at {
        None if step > 0 => 0,
        None => n - 1,
        Some(i) => (i as i32 + step).rem_euclid(n),
    };
    Some(order[next as usize].1.path.clone())
}

/// `refusalFor`: why the switcher will not create worktree `name`, checked before git runs.
#[must_use]
pub fn create_refusal(project: &Project, name: &str, locked: bool) -> Option<String> {
    if locked {
        return Some("Another worktree operation is in progress".into());
    }
    if project.client.worktrees.iter().flatten().any(|w| w.branch == name || w.name == name) {
        return Some(format!("A worktree for branch \"{name}\" already exists"));
    }
    let target = format!("{}/{MANAGED_SEGMENTS}/{name}/", project.path.as_deref().unwrap_or_default());
    if target.chars().count() > MAX_TARGET_PATH {
        return Some("Path too long".into());
    }
    if project.path.as_deref().is_none_or(str::is_empty) {
        return Some("Project has no folder".into());
    }
    None
}

/// What the host refused as busy (`ProjectBusyRequest.kind`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BusyKind {
    Delete,
    Archive,
    Move,
}

fn plural(count: usize, noun: &str) -> String {
    format!("{count} {noun}{}", if count == 1 { "" } else { "s" })
}

/// `describeBoundEntities`: "2 chats and 1 terminal", only the kinds that are bound.
#[must_use]
pub fn describe_bound_entities(sessions: usize, terminals: usize) -> String {
    let mut parts = Vec::new();
    if sessions > 0 {
        parts.push(plural(sessions, "chat"));
    }
    if terminals > 0 {
        parts.push(plural(terminals, "terminal"));
    }
    parts.join(" and ")
}

/// `ProjectBusyDialog`'s title, message and confirm label.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BusyCopy {
    pub title: String,
    pub message: String,
    pub confirm: &'static str,
}

/// `copyFor`.
#[must_use]
pub fn busy_copy(kind: BusyKind, project_name: &str, sessions: usize, terminals: usize) -> BusyCopy {
    let bound = describe_bound_entities(sessions, terminals);
    let still = if bound.is_empty() {
        "Chats or terminals are".to_owned()
    } else {
        format!("{bound} {}", if sessions + terminals == 1 { "is" } else { "are" })
    };
    match kind {
        BusyKind::Delete => BusyCopy {
            title: format!("Delete \"{project_name}\"?"),
            message: format!(
                "{still} still running in this project. Deleting it stops everything that is running there first. This cannot be undone."
            ),
            confirm: "Stop and delete",
        },
        BusyKind::Archive => BusyCopy {
            title: format!("Archive \"{project_name}\"?"),
            message: format!("{still} still running in this project. Archiving it stops everything that is running there first."),
            confirm: "Stop and archive",
        },
        BusyKind::Move => BusyCopy {
            title: format!("Change the folder of \"{project_name}\"?"),
            message: format!("{still} still running in this project. Changing its folder stops everything that is running there first."),
            confirm: "Stop and change folder",
        },
    }
}

#[cfg(test)]
#[path = "working_copies_tests.rs"]
mod tests;
