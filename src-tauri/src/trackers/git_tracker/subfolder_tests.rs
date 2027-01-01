//! A project can be a folder inside a repository. `git status` names files from the top of the
//! repository there, and every action has to act on the file that the list shows.

use std::path::Path;

use super::commands::git_path_base;
use super::tests::{git, git_missing, init_repo, porcelain};
use super::{
    git_discard_file, git_get_diff, git_get_status_detail, git_stage_file, git_stage_hunk,
    git_unstage_file, git_unstage_hunk,
};

/// A repository with a changed, a deleted and a new file in the project's folder and one above it.
fn repository(tag: &str) -> std::path::PathBuf {
    let repo = init_repo(tag);
    std::fs::create_dir_all(repo.join("app/src")).unwrap();
    for file in ["app/src/changed.txt", "app/gone.txt", "above.txt"] {
        std::fs::write(repo.join(file), "one\n").unwrap();
    }
    git(&repo, &["add", "-A"]);
    git(&repo, &["commit", "-qm", "init"]);
    std::fs::write(repo.join("app/src/changed.txt"), "one\ntwo\n").unwrap();
    std::fs::write(repo.join("above.txt"), "one\ntwo\n").unwrap();
    std::fs::remove_file(repo.join("app/gone.txt")).unwrap();
    std::fs::write(repo.join("app/new.txt"), "new\n").unwrap();
    repo
}

fn listed(cwd: &Path, staged: bool) -> Vec<String> {
    let rows = git_get_status_detail(cwd.to_str().unwrap()).unwrap();
    let mut paths: Vec<_> = rows
        .into_iter()
        .filter(|row| row.staged == staged)
        .map(|row| row.path)
        .collect();
    paths.sort();
    paths
}

/// Each path is taken from the list, as a client does.
#[test]
fn every_listed_file_can_be_shown_staged_unstaged_and_discarded() {
    if git_missing() {
        return;
    }
    let repo = repository("subfolder-actions");
    let project = repo.join("app");
    let cwd = project.to_str().unwrap();
    let all = ["above.txt", "app/gone.txt", "app/new.txt", "app/src/changed.txt"];
    assert_eq!(listed(&project, false), all);
    for path in all {
        let diff = git_get_diff(cwd, path, false).unwrap();
        assert!(diff.contains("@@"), "the diff of {path}: {diff:?}");
        git_stage_file(cwd, path).unwrap();
    }
    assert_eq!(listed(&project, true), all, "all are staged");
    for path in all {
        let diff = git_get_diff(cwd, path, true).unwrap();
        assert!(diff.contains("@@"), "the staged diff of {path}: {diff:?}");
        git_unstage_file(cwd, path).unwrap();
    }
    assert_eq!(listed(&project, true), Vec::<String>::new());
    for path in all {
        git_discard_file(cwd, path).unwrap();
        assert_eq!(porcelain(&repo, path), "", "{path} is as it was");
    }
    assert!(repo.join("app/gone.txt").exists() && !repo.join("app/new.txt").exists());
    std::fs::remove_dir_all(&repo).ok();
}

#[test]
fn a_hunk_of_a_listed_file_can_be_staged_and_unstaged() {
    if git_missing() {
        return;
    }
    let repo = repository("subfolder-hunks");
    let project = repo.join("app");
    let cwd = project.to_str().unwrap();
    for path in ["app/src/changed.txt", "above.txt"] {
        let patch = format!("--- a/{path}\n+++ b/{path}\n@@ -1 +1,2 @@\n one\n+two\n");
        git_stage_hunk(cwd, path, &patch).unwrap();
        assert_eq!(listed(&project, true), [path], "staged");
        git_unstage_hunk(cwd, path, &patch).unwrap();
        assert_eq!(listed(&project, true), Vec::<String>::new(), "{path} is unstaged");
    }
    std::fs::remove_dir_all(&repo).ok();
}

#[test]
fn a_path_starts_at_the_top_of_the_work_tree() {
    if git_missing() {
        return;
    }
    let repo = repository("subfolder-base");
    let base = |folder: &Path| std::path::PathBuf::from(git_path_base(folder.to_str().unwrap()));
    let same = |a: &Path, b: &Path| a.canonicalize().unwrap() == b.canonicalize().unwrap();
    assert!(same(&base(&repo.join("app/src")), &repo));
    assert_eq!(base(&repo), repo, "the top itself is left as it was given");
    let plain = tempfile::tempdir().unwrap();
    assert_eq!(base(plain.path()), plain.path(), "no repository");
    std::fs::remove_dir_all(&repo).ok();
}

/// When git can't tell the top of the repository, a path from there could name another file in the
/// project's folder. So nothing is changed, and nobody is told that it was.
#[test]
fn nothing_is_changed_when_the_repository_is_not_found() {
    if git_missing() {
        return;
    }
    let plain = tempfile::tempdir().unwrap();
    std::fs::write(plain.path().join("a.txt"), "one\n").unwrap();
    let cwd = plain.path().to_str().unwrap();
    let patch = "--- a/a.txt\n+++ b/a.txt\n@@ -1 +1,2 @@\n one\n+two\n";
    for (action, result) in [
        ("stage", git_stage_file(cwd, "a.txt")),
        ("unstage", git_unstage_file(cwd, "a.txt")),
        ("discard", git_discard_file(cwd, "a.txt")),
        ("stage a hunk", git_stage_hunk(cwd, "a.txt", patch)),
        ("unstage a hunk", git_unstage_hunk(cwd, "a.txt", patch)),
    ] {
        let error = result.expect_err(action);
        assert_eq!(error, "git found no repository in this folder", "{action}");
    }
}
