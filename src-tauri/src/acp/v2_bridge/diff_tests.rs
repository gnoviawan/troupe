#![allow(clippy::unwrap_used, clippy::expect_used)]
use serde_json::json;

use super::diff::{hunks, to_v1, Hunk};

fn hunk(path: &str, old: Option<&str>, new: &str) -> Hunk {
    Hunk {
        path: path.to_owned(),
        old: old.map(str::to_owned),
        new: new.to_owned(),
    }
}

#[test]
fn each_hunk_becomes_the_lines_it_shows() {
    let patch =
        "diff --git /w/a /w/a\n--- /w/a\n+++ /w/a\n@@ -1,2 +1,2 @@ fn a\n keep\n-old\n+new\n\
                 @@ -9 +9,2 @@\n last\n+more\ndiff --git /w/b /w/b\ndeleted file mode 100644\n\
                 --- /w/b\n+++ /dev/null\n@@ -1 +0,0 @@\n-gone\n";
    assert_eq!(
        hunks(patch),
        [
            hunk("/w/a", Some("keep\nold\n"), "keep\nnew\n"),
            hunk("/w/a", Some("last\n"), "last\nmore\n"),
            hunk("/w/b", Some("gone\n"), ""),
        ]
    );
}

#[test]
fn a_line_that_looks_like_a_header_stays_text() {
    let patch = "--- /w/a.sql\n+++ /w/a.sql\n@@ -1,2 +1,2 @@\n--- old note\n+++ new note\n \n";
    assert_eq!(
        hunks(patch),
        [hunk("/w/a.sql", Some("-- old note\n\n"), "++ new note\n\n")]
    );
}

#[test]
fn a_file_without_a_last_newline_keeps_it_out() {
    let patch = "--- /w/a\n+++ /w/a\n@@ -1 +1 @@\n-one\n\\ No newline at end of file\n+two\n\
                 \\ No newline at end of file\n";
    assert_eq!(hunks(patch), [hunk("/w/a", Some("one"), "two")]);
    let only_old = "--- /w/a\n+++ /w/a\n@@ -1 +1 @@\n-one\n\\ No newline at end of file\n+one\n";
    assert_eq!(hunks(only_old), [hunk("/w/a", Some("one"), "one\n")]);
}

#[test]
fn a_cut_patch_gives_what_it_holds() {
    assert_eq!(
        hunks("--- /w/a\n+++ /w/a\n@@ -1,9 +1,9 @@\n-one\n+two"),
        [hunk("/w/a", Some("one\n"), "two")]
    );
    assert!(hunks("@@ nonsense").is_empty());
}

#[test]
fn a_quoted_path_reads_as_its_name() {
    let patch = "--- /dev/null\n+++ \"/w/caf\\303\\251 \\\"x\\\".txt\"\n@@ -0,0 +1 @@\n+a\n";
    assert_eq!(hunks(patch), [hunk("/w/café \"x\".txt", None, "a\n")]);
    let spaced = "--- /w/a b\t\n+++ /w/a b\t\n@@ -1 +1 @@\n-a\n+b\n";
    assert_eq!(hunks(spaced), [hunk("/w/a b", Some("a\n"), "b\n")]);
}

#[test]
fn changes_without_a_patch_are_named() {
    let item = json!({
        "type": "diff",
        "changes": [
            { "operation": "move", "oldPath": "/w/a", "path": "/w/b" },
            { "operation": "delete", "path": "/w/c" },
            { "operation": "modify", "path": "/w/d.png", "fileType": "binary" },
        ],
        "patch": null,
    });
    let text: Vec<_> = to_v1(&item)
        .iter()
        .map(|item| item["content"]["text"].as_str().unwrap().to_owned())
        .collect();
    assert_eq!(
        text,
        ["Moved /w/a to /w/b", "Deleted /w/c", "Changed /w/d.png"]
    );
}

#[test]
fn every_escape_of_a_quoted_path_is_read() {
    let patch = "--- /dev/null\n+++ \"/w/\\a\\b\\t\\n\\v\\f\\r\\\\\"\n@@ -0,0 +1 @@\n+a\n";
    let path = "/w/\u{7}\u{8}\t\n\u{b}\u{c}\r\\";
    assert_eq!(hunks(patch), [hunk(path, None, "a\n")]);
}
