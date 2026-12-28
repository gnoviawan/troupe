//! Property tests for the Changed files line counts, from 790aa0ced (#990) and 284c9ba73
//! (#1248) (#3012, P1.4o).
//!
//! The durable record keeps each file-changing call's added and removed line counts, so a
//! reloaded chat's Changed files panel shows the same numbers as the live diff. The counts
//! are the lines outside a longest common subsequence of the old and new text: exact for
//! small edits, and by unique-line anchors for large rewrites.

use proptest::prelude::*;
use proptest::sample::select;
use serde_json::{json, Value};

use super::{content_diff_stat, diff_line_counts, LineCounts};

/// Lines as the counts see them: split on `\n`, a trailing empty line dropped, each line's
/// trailing `\r` removed.
fn lines(text: &str) -> Vec<&str> {
    let mut parts: Vec<&str> = if text.is_empty() {
        Vec::new()
    } else {
        text.split('\n').collect()
    };
    if parts.last() == Some(&"") {
        parts.pop();
    }
    parts
        .into_iter()
        .map(|l| l.strip_suffix('\r').unwrap_or(l))
        .collect()
}

/// A textbook longest-common-subsequence length (full table).
fn lcs(a: &[&str], b: &[&str]) -> usize {
    let mut t = vec![vec![0usize; b.len() + 1]; a.len() + 1];
    for i in 1..=a.len() {
        for j in 1..=b.len() {
            t[i][j] = if a[i - 1] == b[j - 1] {
                t[i - 1][j - 1] + 1
            } else {
                t[i - 1][j].max(t[i][j - 1])
            };
        }
    }
    t[a.len()][b.len()]
}

/// The counts the panel should show: every line outside a longest common subsequence.
fn expected(old: Option<&str>, new: &str) -> LineCounts {
    let new_lines = lines(new);
    let old_lines = old.map(lines).unwrap_or_default();
    let kept = lcs(&old_lines, &new_lines);
    LineCounts {
        added: (new_lines.len() - kept) as u64,
        removed: (old_lines.len() - kept) as u64,
    }
}

/// A small text: lines from a small alphabet, so common subsequences are interesting, with
/// `\n` or `\r\n` endings and an optional final newline.
fn text() -> impl Strategy<Value = String> {
    (
        proptest::collection::vec(select(&["a", "b", "c", "", "fn x() {}", "}"][..]), 0..12),
        any::<bool>(),
        any::<bool>(),
    )
        .prop_map(|(ls, crlf, final_newline)| {
            let sep = if crlf { "\r\n" } else { "\n" };
            let mut s = ls.join(sep);
            if final_newline && !ls.is_empty() {
                s.push_str(sep);
            }
            s
        })
}

proptest! {
    /// From 790aa0ced (#990): a call's added and removed counts are the new and old lines
    /// outside a longest common subsequence, whatever the line endings; an absent or empty
    /// old text counts every new line as added, and an empty new text every old line as
    /// removed.
    #[test]
    fn small_edits_count_the_lines_outside_a_longest_common_subsequence(
        old in proptest::option::of(text()),
        new in text(),
    ) {
        prop_assert_eq!(diff_line_counts(old.as_deref(), &new), expected(old.as_deref(), &new));
    }

    /// Reversing an edit swaps its counts.
    #[test]
    fn reversing_an_edit_swaps_its_counts(old in text(), new in text()) {
        prop_assume!(!old.is_empty() && !new.is_empty());
        let there = diff_line_counts(Some(&old), &new);
        let back = diff_line_counts(Some(&new), &old);
        prop_assert_eq!((there.added, there.removed), (back.removed, back.added));
    }

    /// A call's diff stat is the sum over its `type: "diff"` items (an absent `newText` read
    /// as empty), ignoring other content; a call with no diff item has none.
    #[test]
    fn a_calls_diff_stat_sums_its_diff_items(
        items in proptest::collection::vec(
            (any::<bool>(), proptest::option::of(text()), proptest::option::of(text())),
            0..5,
        ),
    ) {
        let content: Vec<Value> = items
            .iter()
            .map(|(diff, old, new)| {
                let mut item = json!({ "type": if *diff { "diff" } else { "content" }, "path": "a.rs" });
                if let Some(old) = old {
                    item["oldText"] = json!(old);
                }
                if let Some(new) = new {
                    item["newText"] = json!(new);
                }
                item
            })
            .collect();
        let got = content_diff_stat(Some(&Value::Array(content)));
        let diffs: Vec<_> = items.iter().filter(|(diff, _, _)| *diff).collect();
        if diffs.is_empty() {
            prop_assert_eq!(got, None);
        } else {
            let want = diffs.iter().fold(LineCounts::default(), |sum, (_, old, new)| {
                let c = expected(old.as_deref(), new.as_deref().unwrap_or(""));
                LineCounts { added: sum.added + c.added, removed: sum.removed + c.removed }
            });
            prop_assert_eq!(got, Some(want));
        }
    }
}

proptest! {
    // Each case runs the exact LCS on about 2.5M cells as an oracle, so keep the count low.
    #![proptest_config(ProptestConfig::with_cases(24))]

    /// From 284c9ba73 (#1248): a large rewrite, too big for the exact LCS (more than
    /// `MAX_LCS_CELLS` cells after the common head and tail), is counted by unique-line
    /// anchors. For a file of distinct lines with sparse edits and no moved blocks, every
    /// shared line is an anchor in order, so the counts are still exact, and match the live
    /// diff instead of counting the whole file as rewritten.
    #[test]
    fn a_large_rewrite_of_distinct_lines_counts_exactly(
        n in 1_500usize..1_700,
        edits in proptest::collection::vec((any::<prop::sample::Index>(), 0u8..3), 1..8),
    ) {
        let old: Vec<String> = (0..n).map(|i| format!("line {i}")).collect();
        let mut new = old.clone();
        // Edit both ends, so the common head and tail are short and the middle is large.
        new[0] = "changed first".to_owned();
        let last = new.len() - 1;
        new[last] = "changed last".to_owned();
        for (k, (at, kind)) in edits.iter().enumerate() {
            let at = at.index(new.len());
            match kind {
                0 => new[at] = format!("replaced {k}"),
                1 => new.insert(at, format!("inserted {k}")),
                _ if new.len() > 2 => {
                    new.remove(at);
                }
                _ => {}
            }
        }
        let (old, new) = (old.join("\n"), new.join("\n"));
        prop_assert_eq!(diff_line_counts(Some(&old), &new), expected(Some(&old), &new));
    }
}
