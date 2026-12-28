//! Soft wrap of one line at a column width, as the React editor's `EditorView.lineWrapping`
//! (`white-space: pre-wrap`, `overflow-wrap: anywhere`) breaks it in a monospace face: after
//! the last space that fits, else inside the word; spaces at a row's end hang past the edge.
//! Every character is one column, also one of several code points, which holds for Paper Mono's
//! Latin text; wide characters wrap late (a known gap).

use crate::clusters;

/// The char offsets where each visual row of `line` starts; the first is always 0. `columns`
/// is at least 1.
pub fn rows(line: impl IntoIterator<Item = char>, columns: usize) -> Vec<usize> {
    let columns = columns.max(1);
    let mut starts = vec![0];
    // The character that the row starts with, and the one of `c`.
    let (mut row_start, mut character) = (0, 0);
    // The offset after the last space run in this row, and its character: a break there keeps
    // the word whole.
    let mut opportunity: Option<(usize, usize)> = None;
    let (mut prev, mut flags) = (None, 0);
    for (i, c) in line.into_iter().enumerate() {
        let joined = prev.is_some_and(|prev| clusters::joins(prev, c, || flags, true));
        flags = if clusters::regional(c) { flags + 1 } else { 0 };
        let after_space = prev.is_some_and(is_space);
        prev = Some(c);
        if joined {
            continue;
        }
        character += usize::from(i > 0);
        if is_space(c) {
            continue;
        }
        if after_space {
            opportunity = Some((i, character));
        }
        if character - row_start < columns {
            continue;
        }
        let (at, start) = opportunity.filter(|&(_, start)| start > row_start).unwrap_or((i, character));
        starts.push(at);
        row_start = start;
        opportunity = None;
    }
    starts
}

fn is_space(c: char) -> bool {
    c == ' ' || c == '\t'
}
