//! Property for the Changes panel's file rows (#3012, P1.3at), from 419bce3f8 (#1499): git
//! collapses an untracked directory into one `?? <dir>/` row, and the panel treated it as a
//! file. Its rows are now expanded with `ls-files`, and git's quoted names are decoded.
//!
//! Each case builds a real repository whose files have odd names (spaces, quotes, backslashes,
//! control characters, digits that could extend an octal escape, non-ASCII letters, pathspec
//! magic, ` -> `) in nested directories. Files are untracked (some beside an ignored one),
//! added, changed, deleted or renamed, staged or not. `git_get_status_detail` must list exactly
//! what git reports with `status --porcelain -z --untracked-files=all`, which quotes nothing and
//! collapses nothing.

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;
use std::process::Command;

use proptest::prelude::*;
use proptest::sample::select;

use super::checkout_props_tests::{git, repository_location_inherited};
use super::git_get_status_detail;

/// What happens to one file.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Fate {
    Untracked,
    /// Untracked, beside a file `.gitignore` ignores.
    BesideIgnored,
    Added,
    AddedThenChanged,
    Untouched,
    Changed,
    ChangedStaged,
    Deleted,
    DeletedStaged,
    Renamed,
    RenamedThenChanged,
}

impl Fate {
    /// Whether the file is in the first commit.
    fn committed(self) -> bool {
        !matches!(
            self,
            Fate::Untracked | Fate::BesideIgnored | Fate::Added | Fate::AddedThenChanged
        )
    }
}

/// Pieces of a file name. Bell, backspace, vertical tab and form feed are left out: #3428.
const PIECES: [&str; 20] = [
    "a", "b", "Z", "7", "0", " ", "\"", "\\", "\t", "\n", "\r", "\u{1}", "\u{1b}", "\u{7f}", "é",
    "日", "*", ":(top)", " -> ", "\\303",
];

fn component() -> impl Strategy<Value = String> {
    proptest::collection::vec(select(&PIECES[..]), 1..5).prop_map(|p| p.concat())
}

/// A path of up to three components. The last one carries the file's number, so no two clash.
fn path() -> impl Strategy<Value = (Vec<String>, String)> {
    (proptest::collection::vec(component(), 0..3), component())
}

fn fate() -> impl Strategy<Value = Fate> {
    select(
        &[
            Fate::Untracked,
            Fate::Untracked,
            Fate::Untracked,
            Fate::BesideIgnored,
            Fate::Added,
            Fate::AddedThenChanged,
            Fate::Untouched,
            Fate::Changed,
            Fate::ChangedStaged,
            Fate::Deleted,
            Fate::DeletedStaged,
            Fate::Renamed,
            Fate::RenamedThenChanged,
        ][..],
    )
}

fn write(root: &Path, path: &str, text: &str) {
    let full = root.join(path);
    fs::create_dir_all(full.parent().expect("a parent")).expect("directories");
    fs::write(full, text).expect("a file");
}

/// Contents no other file shares a line with, so git pairs a rename with its own file only.
fn contents(i: usize) -> String {
    (0..20)
        .map(|line| format!("file {i} line {line}\n"))
        .collect()
}

fn stage(root: &Path, paths: &[&str]) {
    let mut args = vec!["--literal-pathspecs", "add", "-A", "--"];
    args.extend(paths);
    git(root, &args);
}

/// The rows as (path, staged) to status.
type Rows = BTreeMap<(String, bool), String>;

/// What git reports, unquoted and per file.
fn truth(root: &Path) -> Rows {
    let out = Command::new("git")
        .args(["status", "--porcelain", "-z", "--untracked-files=all"])
        .current_dir(root)
        .output()
        .expect("run git");
    assert!(out.status.success());
    let text = String::from_utf8(out.stdout).expect("UTF-8 names");
    let mut rows = Rows::new();
    let mut entries = text.split('\0').filter(|e| !e.is_empty());
    while let Some(entry) = entries.next() {
        let (code, path) = (&entry[..2], entry[3..].to_owned());
        let (index, tree) = (&code[..1], &code[1..]);
        if index == "R" {
            entries.next().expect("the old name");
        }
        let staged = match index {
            "A" => Some("added"),
            "M" => Some("modified"),
            "D" => Some("deleted"),
            "R" => Some("renamed"),
            " " | "?" => None,
            other => panic!("unexpected index status {other}"),
        };
        let unstaged = match tree {
            "M" => Some("modified"),
            "D" => Some("deleted"),
            "?" => Some("untracked"),
            " " => None,
            other => panic!("unexpected tree status {other}"),
        };
        rows.extend(staged.map(|s| ((path.clone(), true), s.to_owned())));
        rows.extend(unstaged.map(|s| ((path, false), s.to_owned())));
    }
    rows
}

fn listed(root: &Path) -> Rows {
    let rows = git_get_status_detail(root.to_str().expect("a UTF-8 path")).expect("the status");
    let count = rows.len();
    let rows: Rows = rows
        .into_iter()
        .map(|r| ((r.path, r.staged), r.status))
        .collect();
    assert_eq!(rows.len(), count, "a row is listed twice");
    rows
}

/// A repository with `files` as (path, new name if renamed, fate).
fn repo(files: &[(String, String, Fate)]) -> tempfile::TempDir {
    let dir = tempfile::tempdir().expect("temp dir");
    let root = dir.path();
    for args in [
        &["init", "--quiet"][..],
        &["config", "user.email", "t@t.test"],
        &["config", "user.name", "t"],
        &["config", "commit.gpgsign", "false"],
        &["config", "core.hooksPath", "/dev/null"],
        &["config", "core.autocrlf", "false"],
        &["config", "core.quotePath", "true"],
        &["config", "status.renames", "true"],
        &["config", "status.showUntrackedFiles", "normal"],
    ] {
        git(root, args);
    }
    for (i, (path, _, fate)) in files.iter().enumerate() {
        if fate.committed() {
            write(root, path, &contents(i));
        }
    }
    write(root, ".gitignore", "*.skip\n");
    git(root, &["add", "-A"]);
    git(root, &["commit", "--quiet", "-m", "first"]);
    for (i, (path, new, fate)) in files.iter().enumerate() {
        let changed = format!("{}changed\n", contents(i));
        match fate {
            Fate::Untouched => {}
            Fate::Untracked => write(root, path, &contents(i)),
            Fate::BesideIgnored => {
                write(root, path, &contents(i));
                write(root, &format!("{path}.skip"), &contents(i));
            }
            Fate::Added | Fate::AddedThenChanged => {
                write(root, path, &contents(i));
                stage(root, &[path]);
            }
            Fate::Changed | Fate::ChangedStaged => write(root, path, &changed),
            Fate::Deleted | Fate::DeletedStaged => {
                fs::remove_file(root.join(path)).expect("a file")
            }
            Fate::Renamed | Fate::RenamedThenChanged => {
                write(root, new, &contents(i));
                fs::remove_file(root.join(path)).expect("a file");
                stage(root, &[path, new]);
            }
        }
        match fate {
            Fate::ChangedStaged | Fate::DeletedStaged => stage(root, &[path]),
            Fate::AddedThenChanged => write(root, path, &changed),
            Fate::RenamedThenChanged => write(root, new, &changed),
            _ => {}
        }
    }
    dir
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn the_changes_list_is_gits_own_file_by_file(
        files in proptest::collection::vec((path(), path(), fate()), 1..7),
    ) {
        if repository_location_inherited() {
            return Ok(());
        }
        // Directory names end with a letter and file names with a number, so a name is never both.
        let name = |i: usize, (dirs, file): &(Vec<String>, String)| {
            let mut parts: Vec<String> = dirs.iter().map(|d| format!("{d}d")).collect();
            parts.push(format!("{file}{i}"));
            parts.join("/")
        };
        let files: Vec<(String, String, Fate)> = files
            .iter()
            .enumerate()
            // A new name with ` -> ` is cut short: #3428.
            .map(|(i, (old, new, fate))| {
                let mut new = name(i + 100, new);
                // Repeated, since a replacement can leave spaces that make another.
                while new.contains(" -> ") {
                    new = new.replace(" -> ", "->");
                }
                (name(i, old), new, *fate)
            })
            .collect();
        let dir = repo(&files);
        prop_assert_eq!(listed(dir.path()), truth(dir.path()), "{:?}", files);
    }
}

/// Git writes `\a`, `\b`, `\v` and `\f` for four control characters, and ` -> ` between a
/// rename's names even when the new one contains it.
#[test]
#[ignore = "#3428: these names are decoded wrong"]
fn control_characters_and_arrows_in_names_are_decoded() {
    if repository_location_inherited() {
        return;
    }
    let untracked = |path: &str| (path.to_owned(), String::new(), Fate::Untracked);
    let dir = repo(&[
        untracked("bell\u{7}"),
        untracked("back\u{8}space"),
        untracked("vertical\u{b}tab"),
        untracked("form\u{c}feed"),
        ("old".to_owned(), "a -> b".to_owned(), Fate::Renamed),
    ]);
    assert_eq!(listed(dir.path()), truth(dir.path()));
}
