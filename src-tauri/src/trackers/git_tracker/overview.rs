//! Where the work tree of a folder stands, in one look that changes nothing:
//! no lock of the index is taken, no watcher of git's own is started. Neither
//! a path nor an answer of git gets into a log.

use super::git_exec::{run_git_capture, GitRunError, StdoutCap};

/// The branch and the changed files of a folder.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct GitOverview {
    /// `None` when no branch is checked out.
    pub branch: Option<String>,
    /// Changed, new and deleted files below the folder, a new folder as one.
    /// Their paths begin at the top of the work tree.
    pub changed: Vec<String>,
}

/// A commit in one line.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GitCommitLine {
    pub short_hash: String,
    /// Epoch seconds.
    pub at: i64,
    pub subject: String,
}

/// git did not start, or did not answer in time. What was known before may
/// still be so.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GitDidNotAnswer;

/// `Ok(None)` when `cwd` is in no work tree, or git says so of it.
pub fn git_overview(cwd: &str, timeout_ms: u64) -> Result<Option<GitOverview>, GitDidNotAnswer> {
    let args = [
        // The user's settings may name a program that git starts for a status,
        // or a daemon that stays.
        "-c",
        "core.fsmonitor=false",
        "status",
        "--porcelain=v2",
        "--branch",
        "-z",
        "--untracked-files=normal",
        "--ignore-submodules=dirty",
        "--",
        ".",
    ];
    Ok(read_only(cwd, &args, timeout_ms)?.map(|status| parse_status(&status)))
}

/// The newest commits of what is checked out that changed something in `cwd`,
/// newest first. Empty when there is none, or no repository.
pub fn git_newest_commits(
    cwd: &str,
    most: usize,
    timeout_ms: u64,
) -> Result<Vec<GitCommitLine>, GitDidNotAnswer> {
    let most = most.to_string();
    let args = [
        "log",
        "--no-color",
        "--no-show-signature",
        "-z",
        "-n",
        &most,
        "--pretty=format:%h%x1f%ct%x1f%s",
        "--",
        ".",
    ];
    let log = read_only(cwd, &args, timeout_ms)?.unwrap_or_default();
    let commits = log.split('\0').filter_map(|line| {
        let mut parts = line.splitn(3, '\u{1f}');
        Some(GitCommitLine {
            short_hash: parts.next()?.trim().to_string(),
            at: parts.next()?.parse().ok()?,
            subject: parts.next()?.to_string(),
        })
    });
    Ok(commits.collect())
}

/// What git prints; `None` when it ran and refused.
fn read_only(cwd: &str, args: &[&str], timeout_ms: u64) -> Result<Option<String>, GitDidNotAnswer> {
    match run_git_capture(cwd, StdoutCap::Unbounded, args, timeout_ms) {
        Ok(output) if output.status.success() => {
            Ok(Some(String::from_utf8_lossy(&output.stdout).into_owned()))
        }
        Ok(_) | Err(GitRunError::GitFailed { .. }) => Ok(None),
        Err(GitRunError::GitUnavailable(_)) => Err(GitDidNotAnswer),
    }
}

/// `git status --porcelain=v2 --branch -z`.
fn parse_status(status: &str) -> GitOverview {
    let mut overview = GitOverview::default();
    let mut entries = status.split('\0');
    while let Some(entry) = entries.next() {
        if let Some(head) = entry.strip_prefix("# branch.head ") {
            overview.branch = (head != "(detached)").then(|| head.to_string());
            continue;
        }
        // How many fields stand before the path of each kind of entry.
        let before = match entry.as_bytes().first() {
            Some(b'1') => 8,
            Some(b'2') => 9,
            Some(b'u') => 10,
            Some(b'?') => 1,
            _ => continue,
        };
        if let Some(path) = entry.splitn(before + 1, ' ').nth(before) {
            overview.changed.push(path.to_string());
        }
        if entry.starts_with('2') {
            // The name it had before.
            entries.next();
        }
    }
    overview
}

#[cfg(test)]
#[path = "overview_tests.rs"]
mod tests;
