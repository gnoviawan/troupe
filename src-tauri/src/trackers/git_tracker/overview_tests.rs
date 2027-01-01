#![allow(clippy::unwrap_used, clippy::expect_used)]
//! One look at a real repository: what it finds, and that it leaves the index
//! alone.

use std::fs;
use std::path::Path;

use super::*;
use crate::trackers::git_tracker::GitTracker;

const PATIENCE: u64 = 20_000;

fn git(cwd: &Path, args: &[&str]) {
    let output = GitTracker::run_git_command(cwd.to_str().unwrap(), args).expect("git runs");
    assert!(output.status.success(), "git {args:?}");
}

/// A repository on the branch `shop` with the file `kept one.txt`.
fn repo() -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    git(dir.path(), &["init", "-q"]);
    for (key, value) in [
        ("user.email", "t@example.com"),
        ("user.name", "Test"),
        ("commit.gpgsign", "false"),
    ] {
        git(dir.path(), &["config", key, value]);
    }
    git(dir.path(), &["checkout", "-q", "-b", "shop"]);
    fs::write(dir.path().join("kept one.txt"), "one\ntwo\nthree\n").unwrap();
    git(dir.path(), &["add", "."]);
    git(dir.path(), &["commit", "-qm", "The first one"]);
    dir
}

fn look(at: &Path) -> Option<GitOverview> {
    git_overview(at.to_str().unwrap(), PATIENCE).unwrap()
}

#[test]
fn it_finds_the_branch_and_every_kind_of_changed_file() {
    let repo = repo();
    let at = repo.path();
    let clean = look(at).unwrap();
    assert_eq!(clean.branch.as_deref(), Some("shop"));
    assert!(clean.changed.is_empty());

    fs::create_dir(at.join("new")).unwrap();
    for name in ["new/a.txt", "new/b.txt", "gone.txt"] {
        fs::write(at.join(name), "x").unwrap();
    }
    git(at, &["add", "gone.txt"]);
    git(at, &["commit", "-qm", "The second one"]);
    fs::remove_file(at.join("gone.txt")).unwrap();
    git(at, &["mv", "kept one.txt", "moved one.txt"]);
    let mut changed = look(at).unwrap().changed;
    changed.sort();
    assert_eq!(changed, ["gone.txt", "moved one.txt", "new/"]);

    let commits = git_newest_commits(at.to_str().unwrap(), 5, PATIENCE).unwrap();
    let subjects: Vec<&str> = commits.iter().map(|it| it.subject.as_str()).collect();
    assert_eq!(subjects, ["The second one", "The first one"]);
    assert!(commits[0].at > 1_600_000_000);

    git(at, &["checkout", "-q", "--detach"]);
    assert_eq!(look(at).unwrap().branch, None);
}

/// The project may be one folder of a larger repository.
#[test]
fn commits_beside_the_folder_are_not_told() {
    let repo = repo();
    for (name, subject) in [("shop", "Open the shop"), ("bank", "Count the money")] {
        fs::create_dir(repo.path().join(name)).unwrap();
        fs::write(repo.path().join(name).join("a.txt"), name).unwrap();
        git(repo.path(), &["add", "."]);
        git(repo.path(), &["commit", "-qm", subject]);
    }
    let shop = repo.path().join("shop");
    let commits = git_newest_commits(shop.to_str().unwrap(), 5, PATIENCE).unwrap();
    let subjects: Vec<&str> = commits.iter().map(|it| it.subject.as_str()).collect();
    assert_eq!(subjects, ["Open the shop"]);
}

#[test]
fn a_folder_without_a_repository_has_no_overview() {
    let dir = tempfile::tempdir().unwrap();
    assert_eq!(look(dir.path()), None);
    let commits = git_newest_commits(dir.path().to_str().unwrap(), 5, PATIENCE);
    assert_eq!(commits, Ok(Vec::new()));
}

/// Somebody else may hold the lock, or wait for it.
#[test]
fn a_look_neither_waits_for_the_index_nor_writes_it() {
    let repo = repo();
    let index = repo.path().join(".git/index");
    // The same words again: git would note the new time in the index.
    fs::write(repo.path().join("kept one.txt"), "one\ntwo\nthree\n").unwrap();
    let before = fs::read(&index).unwrap();
    fs::write(repo.path().join(".git/index.lock"), "").unwrap();
    assert!(look(repo.path()).unwrap().changed.is_empty());
    assert_eq!(fs::read(&index).unwrap(), before);
}
