//! Property for the Changed files panel's line counts (#3012, P1.3au), from 9148d590f (#1525):
//! the panel used to add up the session's tool calls, so committed, discarded and deleted files
//! never dropped out. It now reads git's own state.
//!
//! In each case, every file has a version in the last commit, one in the index and one on disk,
//! each random or missing: text with or without a final newline, CRLF, empty, or binary. Some
//! repositories have no commit yet, and the stat is asked for from the root or a subdirectory.
//! `git_get_diff_stat` must match git's own count of the commit against everything on disk. The
//! test gets that by staging it all in an index of its own.
//!
//! Left out: a file dropped from the index but kept on disk, which git itself reports twice (a
//! deletion and an untracked file), and renames, which the example tests cover.

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;
use std::process::Command;

use proptest::prelude::*;
use proptest::sample::select;

use super::checkout_props_tests::{git, repository_location_inherited};
use super::git_get_diff_stat;
use super::status_props_tests::{name, path};

/// A file's bytes, or `None` where it does not exist.
type Version = Option<Vec<u8>>;

fn text() -> impl Strategy<Value = Vec<u8>> {
    let line = select(&["a", "b", "c", "", " ", "é", "-- x", "++ y"][..]);
    let end = select(&["\n", "\n", "\n", "\r\n"][..]);
    (proptest::collection::vec((line, end), 0..12), any::<bool>()).prop_map(|(lines, cut)| {
        let mut text: String = lines.into_iter().flat_map(|(l, e)| [l, e]).collect();
        if cut {
            text.pop();
        }
        text.into_bytes()
    })
}

fn contents() -> impl Strategy<Value = Vec<u8>> {
    prop_oneof![
        5 => text(),
        3 => text().prop_map(|mut t| { t.extend(b"\0\n\n"); t }),
        1 => Just(vec![0xff, 0xfe, b'\n', b'x']),
    ]
}

/// The versions in the commit, the index and on disk.
fn versions() -> impl Strategy<Value = [Version; 3]> {
    let version = || proptest::option::weighted(0.6, contents());
    (
        version(),
        version(),
        version(),
        select(&[0u8, 0, 1, 2, 3][..]),
    )
        .prop_map(|(head, index, disk, same)| {
            // Often the index follows the commit or the disk, as it does in practice.
            let index = match same {
                1 => head.clone(),
                2 => disk.clone(),
                _ => index,
            };
            let index = if head.is_some() && index.is_none() && disk.is_some() {
                head.clone()
            } else {
                index
            };
            [head, index, disk]
        })
}

fn put(root: &Path, path: &str, version: &Version) {
    let full = root.join(path);
    match version {
        Some(bytes) => {
            fs::create_dir_all(full.parent().expect("a parent")).expect("directories");
            fs::write(full, bytes).expect("a file");
        }
        None if full.exists() => fs::remove_file(full).expect("the file"),
        None => {}
    }
}

/// Path to added and removed lines.
type Counts = BTreeMap<String, (u64, u64)>;

/// Git's own counts of `base` against everything on disk, from an index made for it. A binary
/// file counts nothing, and has a row only when git tracks it. Not from a copy of the index: git
/// takes a file edited in the second it was staged as unchanged in one that is newer (#3661).
fn truth(root: &Path, base: &str, untracked: &dyn Fn(&str) -> bool) -> Counts {
    let index = root.join(".git/props-index");
    let run = |args: &[&str]| {
        let out = Command::new("git")
            .args(args)
            .env("GIT_INDEX_FILE", &index)
            .current_dir(root)
            .output()
            .expect("run git");
        assert!(
            out.status.success(),
            "git {args:?}: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        String::from_utf8(out.stdout).expect("UTF-8 names")
    };
    run(&["add", "-A"]);
    let rows = run(&["diff", "--cached", "--numstat", "-z", base]);
    let _ = fs::remove_file(&index);
    rows.split('\0')
        .filter(|row| !row.is_empty())
        .filter_map(|row| {
            let mut columns = row.splitn(3, '\t');
            let (added, removed) = (columns.next()?, columns.next()?);
            let path = columns.next()?.to_owned();
            if added == "-" {
                return (!untracked(&path)).then_some((path, (0, 0)));
            }
            Some((path, (added.parse().ok()?, removed.parse().ok()?)))
        })
        .collect()
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn the_line_counts_are_gits_own(
        files in proptest::collection::vec((path(), versions()), 1..6),
        born in prop_oneof![4 => Just(true), 1 => Just(false)],
        nested in any::<bool>(),
    ) {
        if repository_location_inherited() {
            return Ok(());
        }
        let files: Vec<(String, [Version; 3])> = files
            .iter()
            .enumerate()
            .map(|(i, (path, versions))| {
                let mut versions = versions.clone();
                if !born {
                    versions[0] = None;
                }
                (name(i, path), versions)
            })
            .collect();
        let dir = tempfile::tempdir().expect("temp dir");
        let root = dir.path();
        for args in [
            &["init", "--quiet", "--object-format=sha1"][..],
            &["config", "user.email", "t@t.test"],
            &["config", "user.name", "t"],
            &["config", "commit.gpgsign", "false"],
            &["config", "core.hooksPath", "/dev/null"],
            &["config", "core.autocrlf", "false"],
            &["config", "core.attributesFile", "/dev/null"],
            &["config", "diff.renames", "false"],
        ] {
            git(root, args);
        }
        for (stage, commit) in [(0, born), (1, false), (2, false)] {
            for (path, versions) in &files {
                put(root, path, &versions[stage]);
            }
            if stage < 2 {
                git(root, &["add", "-A"]);
            }
            if commit {
                git(root, &["commit", "--quiet", "--allow-empty", "-m", "first"]);
            }
        }
        let sub = root.join("empty/below");
        fs::create_dir_all(&sub).expect("a subdirectory");
        let cwd = if nested { &sub } else { root };

        let stat = git_get_diff_stat(cwd.to_str().expect("a UTF-8 path"));
        let stat = stat.expect("the diff stat");
        let count = stat.files.len();
        let counts: Counts =
            stat.files.into_iter().map(|f| (f.path, (f.added, f.removed))).collect();
        prop_assert_eq!(counts.len(), count, "a file is listed twice");
        let untracked = |path: &str| {
            files.iter().any(|(p, v)| p == path && v[0].is_none() && v[1].is_none())
        };
        let base = if born { "HEAD" } else { "4b825dc642cb6eb9a060e54bf8d69288fbee4904" };
        let want = truth(root, base, &untracked);
        prop_assert_eq!(&counts, &want, "born: {}, files: {:?}", born, files);
        let total = want.values().fold((0, 0), |(a, r), (added, removed)| (a + added, r + removed));
        prop_assert_eq!((stat.added, stat.removed), total);
        let top = fs::canonicalize(&stat.root).expect("the root");
        prop_assert_eq!(top, fs::canonicalize(root).expect("the root"));
    }
}

/// A repository that names objects with SHA-256 has its own empty tree.
#[test]
#[ignore = "#3434: the stat fails in a SHA-256 repository without a commit"]
fn a_new_sha256_repository_has_a_line_count() {
    if repository_location_inherited() {
        return;
    }
    let dir = tempfile::tempdir().expect("temp dir");
    git(dir.path(), &["init", "--quiet", "--object-format=sha256"]);
    fs::write(dir.path().join("a.txt"), "one\ntwo\n").expect("a file");
    git(dir.path(), &["add", "-A"]);
    let stat = git_get_diff_stat(dir.path().to_str().expect("a UTF-8 path"));
    assert_eq!(stat.map(|s| (s.added, s.removed)), Ok((2, 0)));
}
