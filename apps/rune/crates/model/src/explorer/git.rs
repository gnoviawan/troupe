//! The explorer's git decorations (`explorer-git-decorations.tsx`): a changed file's status
//! letter and tint, and a dot on every folder that holds a change.

use std::collections::{BTreeMap, BTreeSet};

use crate::git::StatusDetail;

use super::{join, parent_of};

/// A row's git status (`GitDisplayStatus`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Mark {
    Modified,
    Renamed,
    Untracked,
    Added,
    Deleted,
}

impl Mark {
    /// `GIT_STATUS_LETTER`.
    #[must_use]
    pub fn letter(self) -> &'static str {
        match self {
            Self::Modified => "M",
            Self::Added => "A",
            Self::Untracked => "U",
            Self::Deleted => "D",
            Self::Renamed => "R",
        }
    }

    /// `GIT_STATUS_LABEL`.
    #[must_use]
    pub fn label(self) -> &'static str {
        match self {
            Self::Modified => "Modified",
            Self::Added => "Added",
            Self::Untracked => "Untracked",
            Self::Deleted => "Deleted",
            Self::Renamed => "Renamed",
        }
    }

    /// The host's status word; a staged or conflicted file reads as modified.
    fn from_status(status: &str) -> Self {
        match status {
            "added" => Self::Added,
            "untracked" => Self::Untracked,
            "deleted" => Self::Deleted,
            "renamed" => Self::Renamed,
            _ => Self::Modified,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Decorations {
    files: BTreeMap<String, Mark>,
    dirty_dirs: BTreeSet<String>,
    untracked_dirs: BTreeSet<String>,
    root: String,
}

fn unquote(path: &str) -> &str {
    if path.len() >= 2 && path.starts_with('"') && path.ends_with('"') { &path[1..path.len() - 1] } else { path }
}

fn normalize(path: &str) -> String {
    let forward = path.replace('\\', "/");
    if forward.len() > 1 && forward.ends_with('/') { forward[..forward.len() - 1].to_owned() } else { forward }
}

impl Decorations {
    /// `buildGitDecorations`: each changed path under `root` (relative to it), the stronger
    /// status winning when a file shows twice (deleted, added, untracked, renamed, modified).
    #[must_use]
    pub fn build(root: &str, statuses: &[StatusDetail]) -> Decorations {
        let root = normalize(root);
        let mut out = Decorations { root: root.clone(), ..Decorations::default() };
        for detail in statuses {
            let raw = unquote(&detail.path);
            let untracked_dir = detail.status == "untracked" && raw.ends_with('/');
            let relative = normalize(raw);
            if relative.is_empty() {
                continue;
            }
            let absolute = join(&root, &relative);
            let mark = Mark::from_status(&detail.status);
            if untracked_dir {
                out.untracked_dirs.insert(absolute.clone());
                out.dirty_dirs.insert(absolute.clone());
            } else {
                let slot = out.files.entry(absolute.clone()).or_insert(mark);
                *slot = (*slot).max(mark);
            }
            let mut parent = parent_of(&absolute).to_owned();
            while !parent.is_empty() && parent != root && parent.starts_with(&root) && out.dirty_dirs.insert(parent.clone()) {
                parent = parent_of(&parent).to_owned();
            }
        }
        out
    }

    fn untracked_above(&self, path: &str) -> bool {
        if self.untracked_dirs.is_empty() {
            return false;
        }
        let mut parent = parent_of(path).to_owned();
        while parent.starts_with(&self.root) && parent != self.root && !parent.is_empty() {
            if self.untracked_dirs.contains(&parent) {
                return true;
            }
            let next = parent_of(&parent).to_owned();
            if next == parent {
                break;
            }
            parent = next;
        }
        false
    }

    /// A file row's status.
    #[must_use]
    pub fn file(&self, path: &str) -> Option<Mark> {
        let path = normalize(path);
        self.files.get(&path).copied().or_else(|| self.untracked_above(&path).then_some(Mark::Untracked))
    }

    /// A folder row holds a change.
    #[must_use]
    pub fn dirty(&self, path: &str) -> bool {
        let path = normalize(path);
        self.dirty_dirs.contains(&path) || self.untracked_above(&path)
    }
}
