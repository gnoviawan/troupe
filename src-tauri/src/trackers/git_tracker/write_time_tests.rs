//! A git that is stopped while it changes the index leaves `.git/index.lock`, and then every
//! later command of the user fails. So a slow one gets its time: here a filter that takes 3 s, as
//! LFS does on a large file.

use super::tests::{git, git_missing, init_repo};
use super::{git_discard_file, git_stage_file, git_unstage_file};

#[test]
fn a_slow_file_is_staged_and_discarded_and_leaves_no_lock() {
    if git_missing() {
        return;
    }
    let repo = init_repo("slow-write");
    let cwd = repo.to_str().unwrap();
    std::fs::write(repo.join(".gitattributes"), "*.slow filter=slow\n").unwrap();
    std::fs::write(repo.join("a.slow"), "one\n").unwrap();
    git(&repo, &["add", "-A"]);
    git(&repo, &["commit", "-qm", "init"]);
    git(&repo, &["config", "filter.slow.clean", "sleep 3; cat"]);
    git(&repo, &["config", "filter.slow.smudge", "sleep 3; cat"]);
    std::fs::write(repo.join("a.slow"), "one\ntwo\n").unwrap();
    let locked = || repo.join(".git/index.lock").exists();

    git_stage_file(cwd, "a.slow").expect("staged");
    assert!(!locked(), "after staging");
    git_unstage_file(cwd, "a.slow").expect("unstaged");
    assert!(!locked(), "after unstaging");
    git_discard_file(cwd, "a.slow").expect("discarded");
    assert!(!locked(), "after discarding");
    assert_eq!(std::fs::read_to_string(repo.join("a.slow")).unwrap(), "one\n");
    std::fs::remove_dir_all(&repo).ok();
}
