use rune_kit::diff::{DiffMode, DiffState, LineRange, parse};

use super::*;

const DIFF: &str = "diff --git a/foo.txt b/foo.txt\nindex 1111111..2222222 100644\n--- a/foo.txt\n+++ b/foo.txt\n@@ -1,3 +1,3 @@\n context line\n-old line\n+new line\n trailing context\n";

#[test]
fn one_action_carries_a_self_contained_patch_of_its_hunk() {
    let files = parse(DIFF);
    let actions = actions(DIFF, &files, "foo.txt");
    assert_eq!(actions.len(), 1);
    assert_eq!(actions[0].at, LineRef::new(Side::New, 1));
    assert_eq!(
        actions[0].patch,
        "--- a/foo.txt\n+++ b/foo.txt\n@@ -1,3 +1,3 @@\n context line\n-old line\n+new line\n trailing context\n"
    );
}

#[test]
fn every_hunk_gets_its_own_patch_in_order() {
    let diff = "--- a/foo.txt\n+++ b/foo.txt\n@@ -1,2 +1,2 @@\n ctx1\n-del1\n+add1\n@@ -10,2 +11,2 @@\n ctx2\n-del2\n+add2\n";
    let files = parse(diff);
    let actions = actions(diff, &files, "foo.txt");
    assert_eq!(actions.len(), 2);
    assert!(actions[0].patch.contains("@@ -1,2 +1,2 @@"));
    assert!(actions[1].patch.contains("@@ -10,2 +11,2 @@"));
    assert!(
        actions[1]
            .patch
            .starts_with("--- a/foo.txt\n+++ b/foo.txt\n")
    );
}

#[test]
fn a_deleted_line_that_looks_like_a_file_header_stays_in_the_body() {
    let diff = "--- a/foo.sql\n+++ b/foo.sql\n@@ -1,2 +1,2 @@\n context\n--- comment\n+-- new\n";
    let files = parse(diff);
    let actions = actions(diff, &files, "foo.sql");
    assert_eq!(actions.len(), 1);
    assert!(
        actions[0]
            .patch
            .contains(" context\n--- comment\n+-- new\n")
    );
}

#[test]
fn the_no_newline_marker_follows_the_line_it_marks() {
    let diff = "--- a/foo.txt\n+++ b/foo.txt\n@@ -1 +1 @@\n-old\n\\ No newline at end of file\n+new\n\\ No newline at end of file\n";
    let files = parse(diff);
    let actions = actions(diff, &files, "foo.txt");
    assert_eq!(actions.len(), 1);
    assert_eq!(
        actions[0]
            .patch
            .matches("\\ No newline at end of file")
            .count(),
        2
    );
}

#[test]
fn the_patch_preserves_the_raw_header_count_spelling_and_carriage_returns() {
    let diff = "--- a/foo.txt\n+++ b/foo.txt\n@@ -1 +1 @@ fn main\n-old\r\n+new\r\n";
    let files = parse(diff);
    let actions = actions(diff, &files, "foo.txt");
    assert_eq!(actions.len(), 1);
    assert!(actions[0].patch.contains("@@ -1 +1 @@ fn main\n"), "{}", actions[0].patch);
    assert!(actions[0].patch.contains("-old\r\n+new\r\n"), "{}", actions[0].patch);
}

#[test]
fn a_path_with_a_space_matches_its_tab_terminated_header() {
    let diff = "diff --git a/foo bar.txt b/foo bar.txt\nindex 1111111..2222222 100644\n--- a/foo bar.txt\t\n+++ b/foo bar.txt\t\n@@ -1 +1 @@\n-old\n+new\n";
    let files = parse(diff);
    let actions = actions(diff, &files, "foo bar.txt");
    assert_eq!(actions.len(), 1);
    assert!(actions[0].patch.contains("+++ b/foo bar.txt\n"));
}

#[test]
fn a_quoted_unicode_path_matches_its_decoded_file() {
    let diff = "diff --git \"a/\\303\\251 unicorn.txt\" \"b/\\303\\251 unicorn.txt\"\nindex 1111111..2222222 100644\n--- \"a/\\303\\251 unicorn.txt\"\t\n+++ \"b/\\303\\251 unicorn.txt\"\t\n@@ -1 +1 @@\n-old\n+new\n";
    let files = parse(diff);
    let actions = actions(diff, &files, "é unicorn.txt");
    assert_eq!(actions.len(), 1);
    assert!(actions[0].patch.contains("+++ b/é unicorn.txt\n"));
}

#[test]
fn binary_files_have_no_hunk_action() {
    let diff = "diff --git a/logo.png b/logo.png\nindex 1111111..2222222 100644\nBinary files a/logo.png and b/logo.png differ\n";
    let files = parse(diff);
    assert!(files[0].binary);
    assert!(actions(diff, &files, "logo.png").is_empty());
}

/// The selected lines of `diff`'s hunk `hunk` for a selection from `start` to `end`.
fn pick(diff: &str, hunk: usize, start: LineRef, end: LineRef, staged: bool, mode: DiffMode) -> Option<Selected> {
    let files = parse(diff);
    let action = actions(diff, &files, "foo.txt").remove(hunk);
    let mut view = DiffState::new(files);
    view.set_mode(mode);
    view.set_selection(Some(LineRange { file: 0, start, end }));
    selected(&view, &action, "foo.txt", staged)
}

fn old(line: u32) -> LineRef {
    LineRef::new(Side::Old, line)
}

fn new(line: u32) -> LineRef {
    LineRef::new(Side::New, line)
}

const NO_EOL_STAGED: &str = "--- a/foo.txt\n+++ b/foo.txt\n@@ -1 +1,2 @@\n-x\n\\ No newline at end of file\n+x\n+y\n\\ No newline at end of file\n";

#[test]
fn partial_stage_keeps_unselected_removals_as_context() {
    let patch = "--- a/foo.txt\n+++ b/foo.txt\n@@ -1,3 +1,4 @@\n context line\n old line\n+new line\n trailing context\n";
    assert_eq!(pick(DIFF, 0, new(2), new(2), false, DiffMode::Unified), Some(Selected { count: 1, patch: Some(patch.into()) }));
}

#[test]
fn partial_unstage_keeps_unselected_additions_as_context() {
    let patch = "--- a/foo.txt\n+++ b/foo.txt\n@@ -1,4 +1,3 @@\n context line\n-old line\n new line\n trailing context\n";
    assert_eq!(pick(DIFF, 0, old(2), old(2), true, DiffMode::Unified), Some(Selected { count: 1, patch: Some(patch.into()) }));
}

#[test]
fn a_selection_counts_only_the_changes_of_each_hunk() {
    let diff = "--- a/foo.txt\n+++ b/foo.txt\n@@ -1,2 +1,2 @@\n ctx1\n-del1\n+add1\n@@ -10,2 +11,2 @@\n ctx2\n-del2\n+add2\n";
    let first = "--- a/foo.txt\n+++ b/foo.txt\n@@ -1,2 +1,2 @@\n ctx1\n-del1\n+add1\n";
    let second = "--- a/foo.txt\n+++ b/foo.txt\n@@ -10,2 +11,1 @@\n ctx2\n-del2\n";
    assert_eq!(pick(diff, 0, old(2), old(11), false, DiffMode::Unified), Some(Selected { count: 2, patch: Some(first.into()) }));
    assert_eq!(pick(diff, 1, old(2), old(11), false, DiffMode::Unified), Some(Selected { count: 1, patch: Some(second.into()) }));
}

#[test]
fn carriage_returns_survive_a_partial_patch() {
    let diff = "--- a/foo.txt\n+++ b/foo.txt\n@@ -1 +1 @@\n-old\r\n+new\r\n";
    let patch = "--- a/foo.txt\n+++ b/foo.txt\n@@ -1,1 +1,2 @@\n old\r\n+new\r\n";
    assert_eq!(pick(diff, 0, new(1), new(1), false, DiffMode::Unified), Some(Selected { count: 1, patch: Some(patch.into()) }));
}

#[test]
fn context_selection_selects_nothing() {
    assert_eq!(pick(DIFF, 0, new(1), new(1), false, DiffMode::Unified), None);
}

#[test]
fn side_by_side_selects_no_lines() {
    assert_eq!(pick(DIFF, 0, old(2), new(2), false, DiffMode::Split), None);
}

#[test]
fn context_without_newline_before_an_addition_has_no_patch() {
    let diff = "--- a/foo.txt\n+++ b/foo.txt\n@@ -1 +1 @@\n-old\n\\ No newline at end of file\n+new\n";
    assert_eq!(pick(diff, 0, new(1), new(1), false, DiffMode::Unified), Some(Selected { count: 1, patch: None }));
}

#[test]
fn removal_without_newline_before_context_has_no_patch() {
    assert_eq!(pick(NO_EOL_STAGED, 0, old(1), old(1), true, DiffMode::Unified), Some(Selected { count: 1, patch: None }));
}

#[test]
fn removal_and_addition_without_newline_before_context_have_no_patch() {
    assert_eq!(pick(NO_EOL_STAGED, 0, old(1), new(1), true, DiffMode::Unified), Some(Selected { count: 2, patch: None }));
}

#[test]
fn a_final_addition_keeps_its_no_newline_marker() {
    let patch = "--- a/foo.txt\n+++ b/foo.txt\n@@ -1,1 +1,2 @@\n x\n+y\n\\ No newline at end of file\n";
    assert_eq!(pick(NO_EOL_STAGED, 0, new(2), new(2), true, DiffMode::Unified), Some(Selected { count: 1, patch: Some(patch.into()) }));
}

/// Every escape git writes in a quoted path (#3428): a header read wrong names another file, and
/// its hunks are dropped.
#[test]
fn a_header_path_decodes_every_escape_git_writes() {
    let header = r#""b/x\a\b\t\n\v\f\r\"\\\001\303\251""#;
    assert_eq!(header_path(header), "x\u{7}\u{8}\t\n\u{b}\u{c}\r\"\\\u{1}é");
}
