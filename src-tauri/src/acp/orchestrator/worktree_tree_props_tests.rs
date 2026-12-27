//! The tree a subagent starts from is the folder as it is (#3661), whenever its files were
//! written. The times are set, not waited for: git compares whole seconds on most systems.

use std::path::Path;
use std::time::{Duration, SystemTime};

use proptest::prelude::*;
use proptest::sample::select;

use super::worktree_tests::git;
use super::working_tree;

/// A file's text in the commit and on disk now: none where it is not there.
type File = (Option<String>, Option<String>);

fn a_file() -> impl Strategy<Value = File> {
    // Few texts, most of one size.
    let text = || select(&["one\n", "two\n", "six\n", "three\n", ""][..]).prop_map(str::to_owned);
    let version = || prop_oneof![1 => Just(None), 5 => text().prop_map(Some)];
    (version(), version())
}

fn set_time(path: &Path, time: SystemTime) {
    std::fs::File::options().write(true).open(path).unwrap().set_modified(time).unwrap();
}

/// A commit of `files`, then the edits. The files were written `index_after` seconds before git
/// wrote its index, and edited `edit_after` seconds after that.
fn folder(files: &[File], index_after: u64, edit_after: u64) -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let written = SystemTime::now() - Duration::from_secs(3_600);
    let indexed = written + Duration::from_secs(index_after);
    let edited = indexed + Duration::from_secs(edit_after);
    git(root, &["init", "--quiet"]);
    git(root, &["config", "core.autocrlf", "false"]);
    // The change time can't be set. An edit in the same second leaves it as it was, too.
    git(root, &["config", "core.trustctime", "false"]);
    let path = |at: usize| root.join(format!("f{at}.txt"));
    for (at, (text, _)) in files.iter().enumerate() {
        if let Some(text) = text {
            std::fs::write(path(at), text).unwrap();
            set_time(&path(at), written);
        }
    }
    git(root, &["add", "-A"]);
    git(root, &["commit", "--quiet", "--allow-empty", "-m", "first"]);
    set_time(&root.join(".git/index"), indexed);
    for (at, (was, now)) in files.iter().enumerate() {
        match now {
            _ if now == was => {}
            Some(now) => {
                std::fs::write(path(at), now).unwrap();
                set_time(&path(at), edited);
            }
            None => std::fs::remove_file(path(at)).unwrap(),
        }
    }
    dir
}

/// The tree of `root` by an index that knows nothing yet.
fn read_anew(root: &Path) -> String {
    git(root, &["rm", "-r", "--cached", "--quiet", "--ignore-unmatch", "."]);
    git(root, &["add", "-A"]);
    git(root, &["write-tree"])
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 32, ..ProptestConfig::default() })]

    #[test]
    fn the_tree_is_the_folder_as_it_is(
        files in prop::collection::vec(a_file(), 1..5),
        index_after in 0..2u64,
        edit_after in 0..2u64,
    ) {
        let dir = folder(&files, index_after, edit_after);
        let tree = working_tree(dir.path().to_str().unwrap(), "HEAD").unwrap();
        prop_assert_eq!(tree, read_anew(dir.path()));
    }
}

#[test]
fn an_edit_in_the_second_of_the_commit_is_in_the_tree() {
    let dir = folder(&[(Some("one\n".into()), Some("two\n".into()))], 0, 0);
    let tree = working_tree(dir.path().to_str().unwrap(), "HEAD").unwrap();
    assert_eq!(git(dir.path(), &["show", &format!("{tree}:f0.txt")]), "two");
}
