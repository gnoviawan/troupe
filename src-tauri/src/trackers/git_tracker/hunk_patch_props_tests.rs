//! Properties for staging and unstaging one hunk against git itself (#3454). The check on a
//! client's patch read each header's first word as the path, so every file with a space in its
//! path was refused; and it let `diff --git` sections through, which git applies to any file.
//!
//! - A hunk of a real diff, sent the way both clients send it, is staged for a file of any name
//!   and unstaged again: only that hunk changes, and only in that file.
//! - Whatever text a client sends, only the file it asked for can change in the index. Random
//!   patches check this, and so does every way of ending a hunk early that the check must catch.

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;
use std::process::Command;

use proptest::prelude::*;
use proptest::sample::select;

use super::checkout_props_tests::{git, repository_location_inherited};
use super::status_props_tests::{name, path};
use super::{git_stage_hunk, git_unstage_hunk};

fn output(root: &Path, args: &[&str]) -> String {
    let out = Command::new("git")
        .args(args)
        .current_dir(root)
        .output()
        .expect("run git");
    assert!(
        out.status.success(),
        "git {args:?}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8(out.stdout).expect("UTF-8 output")
}

/// A repository with `files` as (path, contents), all committed.
fn repo(files: &[(String, String)]) -> tempfile::TempDir {
    let dir = tempfile::tempdir().expect("temp dir");
    let root = dir.path();
    for args in [
        &["init", "--quiet"][..],
        &["config", "user.email", "t@t.test"],
        &["config", "user.name", "t"],
        &["config", "commit.gpgsign", "false"],
        &["config", "core.hooksPath", "/dev/null"],
        &["config", "core.autocrlf", "false"],
        &["config", "core.attributesFile", "/dev/null"],
        &["config", "core.whitespace", "-trailing-space"],
        &["config", "apply.whitespace", "nowarn"],
    ] {
        git(root, args);
    }
    for (path, text) in files {
        put(root, path, text);
    }
    git(root, &["add", "-A"]);
    git(root, &["commit", "--quiet", "-m", "first"]);
    dir
}

fn put(root: &Path, path: &str, text: &str) {
    let full = root.join(path);
    fs::create_dir_all(full.parent().expect("a parent")).expect("directories");
    fs::write(full, text).expect("a file");
}

/// Every path in the index with its mode and object.
fn index(root: &Path) -> BTreeMap<String, String> {
    output(root, &["ls-files", "--stage", "-z"])
        .split_terminator('\0')
        .map(|row| {
            let (entry, path) = row.split_once('\t').expect("a path");
            (path.to_owned(), entry.to_owned())
        })
        .collect()
}

fn staged_text(root: &Path, path: &str) -> String {
    output(root, &["cat-file", "blob", &format!(":0:{path}")])
}

/// Twenty lines, `edits` of them (by number) changed, with one kind of line end.
fn text(edits: &[usize], end: &str, last: bool) -> String {
    let lines: Vec<String> = (0..20)
        .map(|i| match i {
            _ if edits.contains(&i) => format!("changed {i}"),
            // Looks like a header once it is deleted.
            4 => "-- a/other".to_owned(),
            9 => String::new(),
            _ => format!("line {i}"),
        })
        .collect();
    lines.join(end) + if last { end } else { "" }
}

/// One line, or a few, of a patch a client could send. Files are numbers into the repository's.
#[derive(Clone, Copy, Debug)]
enum Piece {
    Headers(usize, usize),
    /// Named as git reads it, but not as it looks: with a timestamp after the name.
    Dated(usize),
    Hunk,
    /// A hunk header that allows far more lines than follow it.
    Open,
    Section(usize, usize, &'static str),
    Line(&'static str),
}

/// What follows `diff --git`.
const SECTIONS: [&str; 5] = [
    "old mode 100644\nnew mode 100755\n",
    "similarity index 100%\nrename from OLD\nrename to NEW\n",
    "similarity index 100%\ncopy from OLD\ncopy to NEW\n",
    "new file mode 100644\n",
    "",
];

const LINES: [&str; 12] = [
    "",
    "\r",
    " one",
    "-one",
    "+two",
    "\\ No newline at end of file",
    "junk",
    "@@",
    "@@ junk @@",
    "@@ +1 -1 @@",
    "@@ +1,9 -1,9 @@",
    "GIT binary patch",
];

fn piece() -> impl Strategy<Value = Piece> {
    let file = || 0usize..4;
    prop_oneof![
        3 => file().prop_map(|i| Piece::Headers(i, i)),
        1 => (file(), file()).prop_map(|(i, j)| Piece::Headers(i, j)),
        1 => file().prop_map(Piece::Dated),
        4 => Just(Piece::Hunk),
        1 => Just(Piece::Open),
        2 => (file(), file(), select(&SECTIONS[..])).prop_map(|(i, j, s)| Piece::Section(i, j, s)),
        3 => select(&LINES[..]).prop_map(Piece::Line),
    ]
}

/// The hostile patch's files: one to ask for, one it could reach by a timestamp, two others.
const NAMES: [&str; 4] = [
    "dir/target 2020-01-01 10:00:00 +0000",
    "dir/target",
    "other",
    "two words",
];

fn render(pieces: &[Piece]) -> String {
    pieces
        .iter()
        .map(|piece| match *piece {
            Piece::Headers(i, j) => format!("--- a/{}\n+++ b/{}\n", NAMES[i], NAMES[j]),
            Piece::Dated(i) => {
                let name = NAMES[i];
                format!("--- a/{name}\t2020-01-01\n+++ b/{name}\t2020-01-01\n")
            }
            Piece::Hunk => "@@ -1 +1 @@\n-one\n+two\n".to_owned(),
            Piece::Open => "@@ -1,99 +1,99 @@\n-one\n+two\n".to_owned(),
            Piece::Section(i, j, body) => {
                let (old, new) = (NAMES[i], NAMES[j]);
                let body = body.replace("OLD", old).replace("NEW", new);
                format!("diff --git a/{old} b/{new}\n{body}")
            }
            Piece::Line(line) => format!("{line}\n"),
        })
        .collect()
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    #[test]
    fn one_hunk_of_a_file_of_any_name_is_staged_and_unstaged(
        paths in proptest::collection::vec(path(), 1..4),
        // The changed line near the start and near the end, far enough apart for two hunks.
        (first, second) in (0usize..6, 14usize..20),
        crlf in any::<bool>(),
        last in any::<bool>(),
        pick_second in any::<bool>(),
        // Git's own headers end with a tab when the name has a space, and other tools put a
        // timestamp after it.
        tab in prop_oneof![3 => Just(""), 1 => Just("\t"), 1 => Just("\t2026-12-24 08:00:00 +0000")],
    ) {
        if repository_location_inherited() {
            return Ok(());
        }
        let end = if crlf { "\r\n" } else { "\n" };
        let before = text(&[], end, last);
        let files: Vec<(String, String)> =
            paths.iter().enumerate().map(|(i, p)| (name(i, p), before.clone())).collect();
        let dir = repo(&files);
        let root = dir.path();
        for (path, _) in &files {
            put(root, path, &text(&[first, second], end, last));
        }
        let cwd = root.to_str().expect("a UTF-8 path");
        let path = files[0].0.as_str();
        let old = index(root);

        let diff = output(root, &["--literal-pathspecs", "diff", "--", path]);
        let hunks: Vec<&str> = diff.split("\n@@ ").skip(1).collect();
        prop_assert_eq!(hunks.len(), 2, "{}", diff);
        let hunk = hunks[usize::from(pick_second)].trim_end_matches('\n');
        let patch = format!("--- a/{path}{tab}\n+++ b/{path}{tab}\n@@ {hunk}\n");
        let staged = git_stage_hunk(cwd, path, &patch);

        if path.contains('\n') {
            // The clients put the name in one line as it is, so its end is lost.
            prop_assert!(staged.is_err());
            prop_assert_eq!(index(root), old);
            return Ok(());
        }
        prop_assert_eq!(staged, Ok(()), "{:?}", path);
        let edit = if pick_second { second } else { first };
        prop_assert_eq!(staged_text(root, path), text(&[edit], end, last));
        let mut new = index(root);
        new.insert(path.to_owned(), old[path].clone());
        prop_assert_eq!(&new, &old, "another file changed");

        prop_assert_eq!(git_unstage_hunk(cwd, path, &patch), Ok(()));
        prop_assert_eq!(index(root), old);
    }
}

/// Every file one line long, so the same hunk fits each of them.
fn hostile_repo(unstage: bool) -> tempfile::TempDir {
    let text = if unstage { "two\n" } else { "one\n" };
    let files: Vec<(String, String)> = NAMES
        .iter()
        .map(|name| ((*name).to_owned(), text.to_owned()))
        .collect();
    repo(&files)
}

/// Sends `pieces` for the file `target`. Says what else changed in the index, if anything did.
fn only_the_target_changes(
    root: &Path,
    target: usize,
    pieces: &[Piece],
    unstage: bool,
) -> Result<(), String> {
    let (cwd, name, patch) = (root.to_str().expect("UTF-8"), NAMES[target], render(pieces));
    let mut old = index(root);
    let done = if unstage {
        git_unstage_hunk(cwd, name, &patch)
    } else {
        git_stage_hunk(cwd, name, &patch)
    };
    let mut new = index(root);
    if done.is_ok() {
        old.remove(name);
        new.remove(name);
    }
    if new == old {
        return Ok(());
    }
    Err(format!(
        "{done:?} for {name:?}, from {old:?} to {new:?}:\n{patch}"
    ))
}

/// Git would read the quoted name only up to the NUL, which names another file.
#[test]
fn a_path_with_a_nul_is_refused() {
    if repository_location_inherited() {
        return;
    }
    let (named, asked) = (NAMES[3], format!("{}\0suffix", NAMES[3]));
    let patch = format!("--- a/{asked}\n+++ b/{asked}\n@@ -1 +1 @@\n-one\n+two\n");
    let dir = hostile_repo(false);
    let old = index(dir.path());
    let cwd = dir.path().to_str().expect("a UTF-8 path");
    for done in [
        git_stage_hunk(cwd, &asked, &patch),
        git_unstage_hunk(cwd, &asked, &patch),
    ] {
        let error = done.expect_err("a refusal");
        assert!(error.contains("unsafe path"), "{error}");
        assert_eq!(index(dir.path()), old, "{named} changed");
    }
}

#[test]
fn a_header_that_only_starts_with_the_path_is_refused() {
    // Refused before git runs, so no repository is needed.
    let patch = "--- a/notes.txt.bak\n+++ b/notes.txt.bak\n@@ -1 +1 @@\n-one\n+two\n";
    let error = git_stage_hunk(".", "notes.txt", patch).expect_err("a refusal");
    assert!(error.contains("does not match"), "{error}");
}

/// Git looks for the next file after a line that can't be in a hunk, so the check must not take
/// such a line, or the ones after it, for part of the hunk.
#[test]
fn no_line_lets_a_patch_go_on_to_another_file() {
    if repository_location_inherited() {
        return;
    }
    let dir = hostile_repo(false);
    let mut cases = Vec::new();
    // For the first file, its own headers are enough: git cuts the date off an unquoted name.
    for (target, other) in [(1, 2), (0, 0)] {
        let headers = [Piece::Headers(other, other)];
        let sections = SECTIONS.map(|section| Piece::Section(other, other, section));
        for next in headers.into_iter().chain(sections) {
            for hunk in [Piece::Hunk, Piece::Open] {
                let start = Piece::Headers(target, target);
                cases.extend(
                    LINES.map(|line| (target, [start, hunk, Piece::Line(line), next, Piece::Hunk])),
                );
            }
        }
    }
    for (target, pieces) in cases {
        if let Err(what) = only_the_target_changes(dir.path(), target, &pieces, false) {
            panic!("{what}");
        }
        git(dir.path(), &["reset", "--quiet"]);
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(200))]

    #[test]
    fn a_patch_changes_only_the_file_it_was_sent_for(
        target in 0usize..4,
        // Most start as a patch for the target does, some of those with its hunk.
        start in prop_oneof![1 => Just(0), 5 => Just(1), 3 => Just(2)],
        rest in proptest::collection::vec(piece(), 0..6),
        unstage in any::<bool>(),
    ) {
        if repository_location_inherited() {
            return Ok(());
        }
        let mut pieces = vec![Piece::Headers(target, target), Piece::Hunk];
        pieces.truncate(start);
        pieces.extend(rest);
        let dir = hostile_repo(unstage);
        if let Err(what) = only_the_target_changes(dir.path(), target, &pieces, unstage) {
            return Err(TestCaseError::fail(what));
        }
    }
}
