//! Characters as a reader sees them: an emoji of several code points or a letter with its accents
//! is one. The rules are those of `findClusterBreak` in CodeMirror (`@marijn/find-cluster-break`).

use std::ops::Range;

use ropey::Rope;

use crate::extending_table::EXTENDING;
use crate::line_len;

const ZWJ: char = '\u{200d}';

/// Whether `c` belongs to the character before it, as an accent or a skin tone does.
fn extends(c: char) -> bool {
    let c = c as u32;
    let after = EXTENDING.partition_point(|&(first, _)| first <= c);
    after > 0 && c <= EXTENDING[after - 1].1
}

pub(crate) fn regional(c: char) -> bool {
    ('\u{1f1e6}'..='\u{1f1ff}').contains(&c)
}

/// The first and the last offset on the line of `at`.
pub(crate) fn line_of(text: &Rope, at: usize) -> (usize, usize) {
    let line = text.char_to_line(at);
    let start = text.line_to_char(line);
    (start, start + line_len(text, line))
}

/// Whether `next` belongs to the character that `prev` is in. Two regional indicators are one
/// flag: `flags` is how many stand before `next`.
pub(crate) fn joins(prev: char, next: char, flags: impl FnOnce() -> usize, marks: bool) -> bool {
    prev == ZWJ || next == ZWJ || (marks && extends(next)) || (regional(next) && flags() % 2 == 1)
}

/// Whether the code points before and after `at` are one character, on a line that starts at
/// `start`. Without `marks` an accent or a skin tone is a character of its own.
fn joined(text: &Rope, at: usize, start: usize, marks: bool) -> bool {
    let flags = || (start..at).rev().take_while(|&at| regional(text.char(at))).count();
    joins(text.char(at - 1), text.char(at), flags, marks)
}

/// The end of the character after `at` on its line; `at` at the line's end.
pub(crate) fn next(text: &Rope, at: usize) -> usize {
    let (start, end) = line_of(text, at);
    if at == end {
        return at;
    }
    (at + 1..end).find(|&to| !joined(text, to, start, true)).unwrap_or(end)
}

/// The start of the character before `at` on its line; `at` at the line's start.
pub(crate) fn previous(text: &Rope, at: usize) -> usize {
    previous_with(text, at, true)
}

fn previous_with(text: &Rope, at: usize, marks: bool) -> usize {
    let (start, _) = line_of(text, at);
    (start + 1..at).rev().find(|&to| !joined(text, to, start, marks)).unwrap_or(start)
}

/// The character that `at` is inside of, or `at..at` between two.
pub(crate) fn around(text: &Rope, at: usize) -> Range<usize> {
    let (start, end) = line_of(text, at);
    if at > start && at < end && joined(text, at, start, true) { previous(text, at)..next(text, at) } else { at..at }
}

/// Where each character in `from..to` starts. `from` starts one, and both are on one line.
pub(crate) fn starts(text: &Rope, from: usize, to: usize) -> impl Iterator<Item = usize> + '_ {
    let (mut prev, mut flags) = (None, 0);
    text.slice(from..to).chars().enumerate().filter_map(move |(i, c)| {
        let joined = prev.is_some_and(|prev| joins(prev, c, || flags, true));
        flags = if regional(c) { flags + 1 } else { 0 };
        prev = Some(c);
        (!joined).then_some(from + i)
    })
}

/// How far a Backspace at `at` reaches on its line: an accent or a skin tone goes alone, the
/// sign that makes a symbol an emoji goes with the symbol.
pub(crate) fn backspace(text: &Rope, at: usize) -> usize {
    let to = previous_with(text, at, false);
    let variant = text.slice(to..at).chars().any(|c| ('\u{fe00}'..='\u{fe0f}').contains(&c));
    if variant { previous_with(text, to, false) } else { to }
}
