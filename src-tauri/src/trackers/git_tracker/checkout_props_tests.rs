//! Property tests for branch checkout, one per past fix (#3012, P1.4c).

use std::path::Path;
use std::process::Command;

use proptest::prelude::*;
use proptest::sample::select;

use super::git_checkout_branch;

/// Variables that point git at a repository other than its working directory (the list in
/// `worktree/git.rs`, `REPOSITORY_LOCATION_ENV`). A test run from a git hook or a
/// `GIT_DIR=…` shell inherits them.
const REPOSITORY_LOCATION_ENV: [&str; 8] = [
    "GIT_DIR",
    "GIT_WORK_TREE",
    "GIT_INDEX_FILE",
    "GIT_COMMON_DIR",
    "GIT_OBJECT_DIRECTORY",
    "GIT_ALTERNATE_OBJECT_DIRECTORIES",
    "GIT_NAMESPACE",
    "GIT_PREFIX",
];

/// Whether git would act on another repository than the temp one. `git_checkout_branch`
/// runs git through the tracker's runner, which keeps these variables, so the tests skip
/// rather than risk switching the caller's own repository.
pub(super) fn repository_location_inherited() -> bool {
    let set: Vec<&str> = REPOSITORY_LOCATION_ENV
        .into_iter()
        .filter(|name| std::env::var_os(name).is_some())
        .collect();
    if !set.is_empty() {
        assert!(
            std::env::var_os("CI").is_none(),
            "{set:?} would point git at another repository, so CI would check nothing"
        );
        eprintln!("skipping: {set:?} would point git at another repository");
    }
    !set.is_empty()
}

pub(super) fn git(dir: &Path, args: &[&str]) {
    let mut command = Command::new("git");
    command.args(args).current_dir(dir);
    for name in REPOSITORY_LOCATION_ENV {
        command.env_remove(name);
    }
    let out = command.output().expect("run git");
    assert!(
        out.status.success(),
        "git {args:?}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
}

/// A repo on `main` with a second branch `feature` and an uncommitted edit to `a.txt`.
fn dirty_repo() -> tempfile::TempDir {
    let dir = tempfile::tempdir().expect("temp dir");
    let p = dir.path();
    for args in [
        &["init", "--quiet"][..],
        &["config", "user.email", "t@t.test"],
        &["config", "user.name", "t"],
        &["config", "commit.gpgsign", "false"],
        // An empty hooks folder: a developer's global hooks can't refuse the fixture commit.
        &["config", "core.hooksPath", ".git/no-hooks"],
        &["checkout", "-q", "-b", "main"],
    ] {
        git(p, args);
    }
    std::fs::write(p.join("a.txt"), "committed\n").unwrap();
    git(p, &["add", "a.txt"]);
    git(p, &["commit", "-q", "-m", "init"]);
    git(p, &["branch", "feature"]);
    std::fs::write(p.join("a.txt"), "uncommitted edit\n").unwrap();
    dir
}

/// Names git would read as something other than a branch: a pathspec, an option, a
/// revision, a file, or a branch that doesn't exist.
fn not_a_branch() -> impl Strategy<Value = String> {
    prop_oneof![
        select(
            &[
                ".", "a.txt", "-f", "--force", "-", "HEAD", "main~1", "main^", "main@{0}", ":/",
                "*", "../x", "nope"
            ][..]
        )
        .prop_map(str::to_string),
        "-[a-z]{1,6}",
        "(main|feature)[~^][0-9]?",
        "[a-z]{1,5}\\.txt",
    ]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    /// From c52b314dc (#1312): a branch switch must target a branch. `.` was read as a
    /// pathspec and discarded uncommitted edits, and `-f` as an option. Whatever name comes
    /// in, a checkout of something that isn't a branch is refused and the edit survives.
    #[test]
    fn a_checkout_of_anything_but_a_branch_is_refused_and_keeps_edits(name in not_a_branch()) {
        if repository_location_inherited() {
            return Ok(());
        }
        let repo = dirty_repo();
        let cwd = repo.path().to_str().unwrap();
        let result = git_checkout_branch(cwd, &name, false);
        prop_assert!(result.is_err(), "checked out {:?}", name);
        prop_assert_eq!(std::fs::read_to_string(repo.path().join("a.txt")).unwrap(), "uncommitted edit\n");
    }
}

/// The other side: a real branch is still checked out (refusing everything would pass the
/// property above).
#[test]
fn a_checkout_of_a_real_branch_still_switches() {
    if repository_location_inherited() {
        return;
    }
    let repo = dirty_repo();
    let cwd = repo.path().to_str().unwrap();
    git_checkout_branch(cwd, "feature", false).expect("checkout feature");
    let head = Command::new("git")
        .args(["branch", "--show-current"])
        .current_dir(repo.path())
        .output()
        .unwrap();
    assert_eq!(String::from_utf8_lossy(&head.stdout).trim(), "feature");
    assert_eq!(
        std::fs::read_to_string(repo.path().join("a.txt")).unwrap(),
        "uncommitted edit\n"
    );
}
