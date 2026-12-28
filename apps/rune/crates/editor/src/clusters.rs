//! Characters as a reader sees them: an emoji of several code points or a letter with its accents
//! is one. A port of `findClusterBreak` in CodeMirror (`@marijn/find-cluster-break`).

use ropey::Rope;
use unicode_segmentation::UnicodeSegmentation;

use crate::line_len;

const ZWJ: char = '\u{200d}';

/// Whether `c` belongs to the character before it, as an accent or a skin tone does.
fn extends(c: char) -> bool {
    c as u32 >= 0x300 && ['a', c].iter().collect::<String>().graphemes(true).count() == 1
}

fn regional(c: char) -> bool {
    ('\u{1f1e6}'..='\u{1f1ff}').contains(&c)
}

/// The first and the last offset on the line of `at`.
pub(crate) fn line_of(text: &Rope, at: usize) -> (usize, usize) {
    let line = text.char_to_line(at);
    let start = text.line_to_char(line);
    (start, start + line_len(text, line))
}

/// Where the character that starts at `at` ends, on the line `start..end`. Without `marks` an
/// accent or a skin tone is a character of its own.
fn end_of(text: &Rope, at: usize, (start, end): (usize, usize), marks: bool) -> usize {
    if at >= end {
        return at;
    }
    let mut prev = text.char(at);
    let mut to = at + 1;
    while to < end {
        let next = text.char(to);
        let flag = |at: usize| regional(text.char(at));
        let joins = prev == ZWJ || next == ZWJ || (marks && extends(next))
            // Two regional indicators are one flag.
            || (flag(to) && (start..to).rev().take_while(|&at| flag(at)).count() % 2 == 1);
        if !joins {
            break;
        }
        prev = next;
        to += 1;
    }
    to
}

/// The end of the character after `at` on its line; `at` at the line's end.
pub(crate) fn next(text: &Rope, at: usize) -> usize {
    end_of(text, at, line_of(text, at), true)
}

/// The start of the character before `at` on its line; `at` at the line's start.
pub(crate) fn previous(text: &Rope, at: usize) -> usize {
    previous_with(text, at, true)
}

fn previous_with(text: &Rope, at: usize, marks: bool) -> usize {
    let line = line_of(text, at);
    let mut to = at;
    while to > line.0 + 1 {
        let found = end_of(text, to - 2, line, marks);
        if found < to {
            return found;
        }
        to -= 1;
    }
    line.0
}

/// How far a Backspace at `at` reaches on its line: an accent or a skin tone goes alone, the
/// sign that makes a symbol an emoji goes with the symbol.
pub(crate) fn backspace(text: &Rope, at: usize) -> usize {
    let to = previous_with(text, at, false);
    let variant = text.slice(to..at).chars().any(|c| ('\u{fe00}'..='\u{fe0f}').contains(&c));
    if variant { previous_with(text, to, false) } else { to }
}
