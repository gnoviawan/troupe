//! The files a chat changed (`use-chat-changed-files.ts`, `use-git-changed-files.ts` and
//! `use-changes-seen.ts`'s fingerprint): the files its ACP tool calls touched (edit, delete,
//! move). In a git repository only those still uncommitted in the checkout list, with git's
//! status and line counts; outside one every touched file lists with its summed `+N −N`.

use std::collections::{BTreeMap, HashMap, HashSet};

use serde_json::Value;

use super::types::Object;
use super::window::{call_path, changed_paths, diff_stat};
use crate::git::{DiffStat, StatusDetail};

/// `GitDisplayStatus`: a changed file's state as the rows show it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FileStatus {
    Modified,
    Added,
    Untracked,
    Deleted,
    Renamed,
}

impl FileStatus {
    /// `GIT_STATUS_LABEL`.
    #[must_use]
    pub fn label(self) -> &'static str {
        match self {
            FileStatus::Modified => "Modified",
            FileStatus::Added => "Added",
            FileStatus::Untracked => "Untracked",
            FileStatus::Deleted => "Deleted",
            FileStatus::Renamed => "Renamed",
        }
    }

    /// The status word git reports, `staged` and unknown words reading as modified.
    #[must_use]
    pub fn from_git(word: &str) -> FileStatus {
        match word {
            "added" => FileStatus::Added,
            "untracked" => FileStatus::Untracked,
            "deleted" => FileStatus::Deleted,
            "renamed" => FileStatus::Renamed,
            _ => FileStatus::Modified,
        }
    }

    fn word(self) -> &'static str {
        match self {
            FileStatus::Modified => "modified",
            FileStatus::Added => "added",
            FileStatus::Untracked => "untracked",
            FileStatus::Deleted => "deleted",
            FileStatus::Renamed => "renamed",
        }
    }
}

/// `ChangedFile`: one row. `path` is the resolved full path (forward slashes, joined onto
/// the base) and the dedupe key.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChangedFile {
    pub path: String,
    pub status: Option<FileStatus>,
    pub added: u64,
    pub removed: u64,
}

/// Where the rows came from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Source {
    /// Files the session touched that are still uncommitted.
    Git,
    /// Every file the session touched (no git repository).
    Session,
}

/// `GitChangedFiles`: what git reports for the chat's folder.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum GitFiles {
    /// The status or the diff stat (which carries the repository root) is not in yet.
    Loading,
    /// No folder, or status failed before any success (not a repository).
    Unavailable,
    /// `root` is the base of `files`' paths: the repository root, else the folder.
    Ready { root: String, files: Vec<ChangedFile> },
}

/// `ChatChangedFiles`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChatChangedFiles {
    pub files: Vec<ChangedFile>,
    /// The base the paths were resolved against; row subtitles are relative to it.
    pub row_base: String,
    pub source: Source,
    pub total_added: u64,
    pub total_removed: u64,
}

/// `canonicalizePath`: collapse `.` and duplicate slashes, resolve `..` (never past a root),
/// strip trailing separators, uppercase a drive letter, keep a leading `//`.
#[must_use]
pub fn canonicalize_path(path: &str) -> String {
    let mut p = path.to_owned();
    let bytes = p.as_bytes();
    if bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':' {
        p.replace_range(0..1, &p[0..1].to_ascii_uppercase());
    }
    let b = p.as_bytes();
    let drive_rooted = b.len() >= 3 && b[0].is_ascii_alphabetic() && b[1] == b':' && b[2] == b'/';
    let unc = !drive_rooted && p.starts_with("//");
    let rooted = drive_rooted || unc || p.starts_with('/');
    let min_len = usize::from(drive_rooted);
    let mut out: Vec<&str> = Vec::new();
    for seg in p.split('/') {
        match seg {
            "" | "." => {}
            ".." => {
                if out.len() > min_len && out.last() != Some(&"..") {
                    out.pop();
                } else if !rooted {
                    out.push("..");
                }
            }
            _ => out.push(seg),
        }
    }
    let body = out.join("/");
    if !rooted || drive_rooted {
        body
    } else if unc {
        format!("//{body}")
    } else {
        format!("/{body}")
    }
}

fn normalize_cwd(cwd: &str) -> String {
    canonicalize_path(&cwd.replace('\\', "/"))
}

fn is_absolute(path: &str) -> bool {
    let b = path.as_bytes();
    path.starts_with('/') || (b.len() >= 3 && b[0].is_ascii_alphabetic() && b[1] == b':' && b[2] == b'/')
}

/// `resolveFilePath`: forward slashes, a relative path joined onto `cwd`, then canonical.
#[must_use]
pub fn resolve_file_path(path: &str, cwd: &str) -> String {
    let normalized = path.replace('\\', "/");
    let base = normalize_cwd(cwd);
    let joined = if is_absolute(&normalized) || base.is_empty() { normalized } else { format!("{base}/{normalized}") };
    canonicalize_path(&joined)
}

/// `dirName`: the row subtitle, relative to `cwd` when the file sits under it, else the full
/// directory part; empty for a bare name.
#[must_use]
pub fn dir_name(full_path: &str, cwd: &str) -> String {
    let base = normalize_cwd(cwd);
    let prefix = if base == "/" { "/".to_owned() } else { format!("{base}/") };
    let display = if !base.is_empty() && full_path.starts_with(&prefix) { &full_path[prefix.len()..] } else { full_path };
    display.rfind('/').map_or_else(String::new, |i| display[..i].to_owned())
}

/// `baseName`: the last segment, empty for a separators-only path.
#[must_use]
pub fn base_name(path: &str) -> &str {
    path.trim_end_matches(['/', '\\']).rsplit(['/', '\\']).next().unwrap_or("")
}

/// `repoRelative`: `full_path` relative to the repository root the discard runs in.
#[must_use]
pub fn repo_relative(full_path: &str, root: &str) -> String {
    let prefix = format!("{}/", root.replace('\\', "/").trim_end_matches('/'));
    full_path.strip_prefix(&prefix).unwrap_or(full_path).to_owned()
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Edit,
    Delete,
    Move,
}

fn kind_of(call: &Object) -> Option<Kind> {
    match call.get("kind").and_then(Value::as_str)? {
        "edit" => Some(Kind::Edit),
        "delete" => Some(Kind::Delete),
        "move" => Some(Kind::Move),
        _ => None,
    }
}

fn status_word(call: &Object) -> &str {
    call.get("status").and_then(Value::as_str).unwrap_or("")
}

/// `settledKind`: a failed call changed nothing; a delete not yet completed removed nothing.
fn settled(kind: Kind, status: &str) -> Option<FileStatus> {
    if status == "failed" || (kind == Kind::Delete && status != "completed") {
        return None;
    }
    Some(match kind {
        Kind::Edit => FileStatus::Modified,
        Kind::Delete => FileStatus::Deleted,
        Kind::Move => FileStatus::Renamed,
    })
}

/// `extractChangedFiles`: one row per resolved path in first-appearance order, counts summed
/// over every contributing call, the status from the last call that took effect.
#[must_use]
pub fn extract_changed_files(tool_calls: &[Object], cwd: &str) -> Vec<ChangedFile> {
    let mut files: Vec<ChangedFile> = Vec::new();
    let mut by_path: BTreeMap<String, usize> = BTreeMap::new();
    for call in tool_calls {
        let Some(kind) = kind_of(call) else { continue };
        let Some(raw) = call_path(call).map(str::trim).filter(|p| !p.is_empty()) else { continue };
        let path = resolve_file_path(raw, cwd).trim().to_owned();
        if path.is_empty() {
            continue;
        }
        let kind_word = call.get("kind").and_then(Value::as_str).unwrap_or("");
        let stat = diff_stat(call, kind_word);
        let count = |key: &str| stat.as_ref().and_then(|s| s.get(key)).and_then(Value::as_u64).unwrap_or(0);
        let (added, removed) = (count("added"), count("removed"));
        let status = settled(kind, status_word(call));
        match by_path.get(&path) {
            Some(&i) => {
                let file = &mut files[i];
                file.added += added;
                file.removed += removed;
                file.status = status.or(file.status);
            }
            None => {
                by_path.insert(path.clone(), files.len());
                files.push(ChangedFile { path, status, added, removed });
            }
        }
    }
    files
}

/// `sessionTouchedPaths`: every path a call that did not fail named, both ends of a move
/// and each file of a multi-file edit included.
#[must_use]
pub fn session_touched_paths(tool_calls: &[Object], cwd: &str) -> HashSet<String> {
    let mut paths = HashSet::new();
    for call in tool_calls {
        if kind_of(call).is_none() || status_word(call) == "failed" {
            continue;
        }
        for raw in changed_paths(call) {
            let path = resolve_file_path(&raw, cwd);
            if !path.is_empty() {
                paths.insert(path);
            }
        }
    }
    paths
}

/// `displayStatus`: the working-tree state wins; a staged add, rename or delete shows over a
/// later unstaged edit.
fn display_status(entries: &[&StatusDetail]) -> FileStatus {
    let staged = entries.iter().find(|e| e.staged).map(|e| e.status.as_str());
    let unstaged = entries.iter().find(|e| !e.staged).map(|e| e.status.as_str());
    let plain = |s: &str| s == "modified" || s == "staged";
    match (unstaged, staged) {
        (Some(u), _) if !plain(u) => FileStatus::from_git(u),
        (_, Some(s)) if !plain(s) => FileStatus::from_git(s),
        _ => FileStatus::Modified,
    }
}

/// `gitChangedFiles`: one row per path of the status list (porcelain order) with the diff
/// stat's counts; a path the stat does not list yet counts 0.
#[must_use]
pub fn git_changed_files(statuses: &[StatusDetail], stat: Option<&DiffStat>) -> Vec<ChangedFile> {
    git_rows(statuses, stat, |_| true)
}

/// [`git_changed_files`] for the paths `keep` admits: the rest are skipped before any row is
/// built, and each count is a map lookup.
fn git_rows(statuses: &[StatusDetail], stat: Option<&DiffStat>, keep: impl Fn(&str) -> bool) -> Vec<ChangedFile> {
    let mut order: Vec<&str> = Vec::new();
    let mut by_path: HashMap<&str, Vec<&StatusDetail>> = HashMap::new();
    for entry in statuses {
        let path = entry.path.as_str();
        if let Some(entries) = by_path.get_mut(path) {
            entries.push(entry);
        } else if keep(path) {
            order.push(path);
            by_path.insert(path, vec![entry]);
        }
    }
    let counts: HashMap<&str, (u64, u64)> = stat
        .and_then(|s| s.files.as_ref())
        .into_iter()
        .flatten()
        .filter(|f| by_path.contains_key(f.path.as_str()))
        .map(|f| (f.path.as_str(), (u64::from(f.added), u64::from(f.removed))))
        .collect();
    order
        .into_iter()
        .map(|path| {
            let (added, removed) = counts.get(path).copied().unwrap_or((0, 0));
            ChangedFile { path: path.to_owned(), status: Some(display_status(&by_path[path])), added, removed }
        })
        .collect()
}

/// `useGitChangedFiles`' state for the folder: loading, unavailable, or ready with its root.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GitState<'a> {
    Loading,
    Unavailable,
    Ready { root: &'a str, statuses: &'a [StatusDetail], stat: Option<&'a DiffStat> },
}

/// `useGitChangedFiles`' state from the git store's entries for the folder.
#[must_use]
pub fn git_state<'a>(cwd: &'a str, statuses: Option<&'a [StatusDetail]>, status_error: bool, stat: Option<&'a DiffStat>, stat_error: bool) -> GitState<'a> {
    if cwd.is_empty() {
        return GitState::Unavailable;
    }
    let Some(statuses) = statuses else {
        return if status_error { GitState::Unavailable } else { GitState::Loading };
    };
    if stat.is_none() && !stat_error {
        return GitState::Loading;
    }
    let root = stat.and_then(|s| s.root.as_deref()).filter(|r| !r.is_empty()).unwrap_or(cwd);
    GitState::Ready { root, statuses, stat }
}

/// `useGitChangedFiles`' result, every row built (the Git panel's view of the folder).
#[must_use]
pub fn git_files(cwd: &str, statuses: Option<&[StatusDetail]>, status_error: bool, stat: Option<&DiffStat>, stat_error: bool) -> GitFiles {
    match git_state(cwd, statuses, status_error, stat, stat_error) {
        GitState::Loading => GitFiles::Loading,
        GitState::Unavailable => GitFiles::Unavailable,
        GitState::Ready { root, statuses, stat } => GitFiles::Ready { root: root.to_owned(), files: git_changed_files(statuses, stat) },
    }
}

/// `useChatChangedFiles`.
#[must_use]
pub fn chat_changed_files(cwd: &str, tool_calls: &[Object], git: GitFiles) -> ChatChangedFiles {
    let (files, row_base, source) = match git {
        GitFiles::Unavailable => (extract_changed_files(tool_calls, cwd), cwd.to_owned(), Source::Session),
        GitFiles::Loading => (Vec::new(), cwd.to_owned(), Source::Git),
        GitFiles::Ready { root, files } => {
            let touched = session_touched_paths(tool_calls, cwd);
            let files = files
                .into_iter()
                .map(|f| ChangedFile { path: resolve_file_path(&f.path, &root), ..f })
                .filter(|f| touched.contains(&f.path))
                .collect();
            (files, root, Source::Git)
        }
    };
    with_totals(files, row_base, source)
}

/// [`chat_changed_files`] straight from the git store's entries: only the status rows the
/// session touched are built.
#[must_use]
pub fn chat_changed_files_in(cwd: &str, tool_calls: &[Object], git: GitState<'_>) -> ChatChangedFiles {
    match git {
        GitState::Unavailable => with_totals(extract_changed_files(tool_calls, cwd), cwd.to_owned(), Source::Session),
        GitState::Loading => with_totals(Vec::new(), cwd.to_owned(), Source::Git),
        GitState::Ready { root, statuses, stat } => {
            let touched = session_touched_paths(tool_calls, cwd);
            let files = if touched.is_empty() {
                Vec::new()
            } else {
                git_rows(statuses, stat, |path| touched.contains(&resolve_file_path(path, root)))
                    .into_iter()
                    .map(|f| ChangedFile { path: resolve_file_path(&f.path, root), ..f })
                    .collect()
            };
            with_totals(files, root.to_owned(), Source::Git)
        }
    }
}

fn with_totals(files: Vec<ChangedFile>, row_base: String, source: Source) -> ChatChangedFiles {
    let total_added = files.iter().map(|f| f.added).sum();
    let total_removed = files.iter().map(|f| f.removed).sum();
    ChatChangedFiles { files, row_base, source, total_added, total_removed }
}

/// `changesFingerprint`: sorted `path:added:removed:status` lines, equal while the files
/// look the same. The Changes segment's blue dot shows while it differs from the seen one.
#[must_use]
pub fn fingerprint(files: &[ChangedFile]) -> String {
    let mut lines: Vec<String> = files
        .iter()
        .map(|f| format!("{}:{}:{}:{}", f.path, f.added, f.removed, f.status.map_or("", FileStatus::word)))
        .collect();
    lines.sort();
    lines.join("\n")
}

/// `plural`: `1 file`, `2 files`.
#[must_use]
pub fn plural(count: usize, word: &str) -> String {
    format!("{count} {word}{}", if count == 1 { "" } else { "s" })
}

/// The Changes panel's title-row summary.
#[must_use]
pub fn summary(changes: &ChatChangedFiles) -> String {
    let files = plural(changes.files.len(), "file");
    match changes.source {
        Source::Git => format!("This chat · {files}, not committed"),
        Source::Session => format!("This chat · {files} edited"),
    }
}
