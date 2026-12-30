//! Line commands of CodeMirror's `defaultKeymap` (`@codemirror/commands` 6.10): move the
//! selected lines up or down (Alt-Up, Alt-Down), copy them (Shift-Alt-Up, Shift-Alt-Down),
//! delete them (Shift-Mod-k), select them (Alt-l), and jump to the matching bracket
//! (Shift-Mod-\\). The editor has one selection, so the "selected line blocks" CodeMirror
//! merges across selections are one block here. Each edit is one undo step.

use std::ops::Range;

use crate::matching::{self, Lex};
use crate::{Editor, Selection, line_len};

/// One edit in char offsets of the text before it: `range` becomes the string.
pub(crate) type Change = (Range<usize>, String);

/// Where `pos` lands once `changes` (sorted, not overlapping, in original offsets) apply:
/// CodeMirror's `ChangeDesc.mapPos`. `after` is its `assoc > 0`: a position at an insertion
/// point goes after the inserted text, a position inside a replaced range goes to its end.
pub(crate) fn map_pos(changes: &[Change], pos: usize, after: bool) -> usize {
    let mut delta = 0isize;
    for (range, text) in changes {
        let n = text.chars().count() as isize;
        if pos < range.start {
            break;
        }
        if range.is_empty() {
            if pos == range.start && !after {
                break;
            }
            delta += n;
            continue;
        }
        if pos > range.end {
            delta += n - range.len() as isize;
            continue;
        }
        let side_after = if pos == range.start {
            false
        } else if pos == range.end {
            true
        } else {
            after
        };
        let start = range.start.saturating_add_signed(delta);
        return if side_after { start + n as usize } else { start };
    }
    pos.saturating_add_signed(delta)
}

/// The selection once `changes` apply (`SelectionRange.map`): it doesn't grow over what is put in
/// at its ends. `after` is for a caret alone.
pub(crate) fn map_selection(changes: &[Change], sel: Selection, after: bool) -> Selection {
    let Range { start, end } = sel.range();
    if start == end {
        return Selection::caret(map_pos(changes, start, after));
    }
    let (start, end) = (map_pos(changes, start, true), map_pos(changes, end, false));
    if sel.anchor < sel.head { Selection { anchor: start, head: end } } else { Selection { anchor: end, head: start } }
}

impl Editor {
    /// The first and last line of the selected block (`selectedLineBlocks`): a selection that
    /// ends at the start of a line does not take that line.
    pub(crate) fn line_block(&self) -> (usize, usize) {
        let range = self.sel.range();
        let first = self.text.char_to_line(range.start);
        let mut last = self.text.char_to_line(range.end);
        if !range.is_empty() && range.end == self.text.line_to_char(last) && last > first {
            last -= 1;
        }
        (first, last)
    }

    pub(crate) fn line_end(&self, line: usize) -> usize {
        self.text.line_to_char(line) + line_len(&self.text, line)
    }

    /// Applies `changes` and leaves the selection at `sel`. They are one undo step, or part of
    /// the one before if they are close to it and `joins` is set.
    pub(crate) fn commit(&mut self, changes: &[Change], sel: Selection, joins: bool, now: f64) {
        if changes.iter().all(|(range, text)| range.is_empty() && text.is_empty()) {
            self.history.end_step();
            self.sel = self.clamp(sel);
            return;
        }
        let snapshot = (self.text.clone(), self.sel);
        for (range, text) in changes.iter().rev() {
            self.splice(range.clone(), text);
        }
        self.sel = self.clamp(sel);
        self.history.record(snapshot, changes, self.sel, joins, now);
    }

    /// Alt-Up and Alt-Down: the selected lines swap places with the line above or below, and
    /// the selection goes with them. Nothing moves past the first or last line.
    pub(crate) fn move_lines(&mut self, down: bool, now: f64) {
        let (first, last) = self.line_block();
        let (from, to) = (self.text.line_to_char(first), self.line_end(last));
        let at_the_edge = if down { last + 1 >= self.text.len_lines() } else { first == 0 };
        if at_the_edge {
            return;
        }
        let other = if down { last + 1 } else { first - 1 };
        let (start, end) = (self.text.line_to_char(other), self.line_end(other));
        let moved = self.text.slice(start..end).to_string();
        let size = (end - start + 1) as isize;
        let (changes, shift) = if down {
            ([(from..from, format!("{moved}\n")), (to..end, String::new())], size)
        } else {
            ([(start..from, String::new()), (to..to, format!("\n{moved}"))], -size)
        };
        let len = self.text.len_chars();
        let at = |p: usize| p.saturating_add_signed(shift).min(len);
        let sel = Selection { anchor: at(self.sel.anchor), head: at(self.sel.head) };
        self.commit(&changes, sel, false, now);
    }

    /// Shift-Alt-Up and Shift-Alt-Down: a copy of the selected lines above or below them. Up
    /// keeps the selection on the top copy, down on the bottom one.
    pub(crate) fn copy_lines(&mut self, down: bool, now: f64) {
        let (first, last) = self.line_block();
        let (from, to) = (self.text.line_to_char(first), self.line_end(last));
        let block = self.text.slice(from..to).to_string();
        let size = block.chars().count() + 1;
        let (change, sel) = if down {
            let sel = Selection { anchor: self.sel.anchor + size, head: self.sel.head + size };
            ((from..from, format!("{block}\n")), sel)
        } else {
            ((to..to, format!("\n{block}")), self.sel)
        };
        self.commit(&[change], sel, false, now);
    }

    /// Shift-Mod-k: the selected lines go, with the line break before them (after them on the
    /// first line). The caret lands on the line below, at its column, as the next line moves up.
    pub(crate) fn delete_lines(&mut self, now: f64) {
        let (first, last) = self.line_block();
        let (mut from, mut to) = (self.text.line_to_char(first), self.line_end(last));
        if from > 0 {
            from -= 1;
        } else if to < self.text.len_chars() {
            to += 1;
        }
        let head_line = self.text.char_to_line(self.sel.head);
        let col = self.columns_between(self.text.line_to_char(head_line), self.sel.head);
        let below = if head_line + 1 < self.text.len_lines() {
            self.at_column(self.text.line_to_char(head_line + 1), col, self.line_end(head_line + 1))
        } else {
            self.text.len_chars()
        };
        let change = [(from..to, String::new())];
        let head = map_pos(&change, below, false);
        self.commit(&change, Selection::caret(head), true, now);
    }

    /// Alt-l: select the whole selected lines, with the line break after the last.
    pub(crate) fn select_lines(&mut self) {
        let (first, last) = self.line_block();
        let end = (self.line_end(last) + 1).min(self.text.len_chars());
        self.sel = Selection { anchor: self.text.line_to_char(first), head: end };
    }

    /// Shift-Mod-\\ (`cursorMatchingBracket`): the caret goes to the bracket that matches the
    /// one before or after it, to the same side of it. Nothing moves without a mate.
    pub(crate) fn match_bracket(&mut self, lex: Lex) {
        let head = self.sel.head;
        // From the file's start, so a block comment above the caret still hides its brackets;
        // the scan stays within 10,000 characters of the caret.
        let window = self.text.slice(0..(head + 10_000).min(self.text.len_chars())).to_string();
        let Some(hit) = matching::bracket_with(&window, head, lex) else {
            return;
        };
        let Some(mate) = hit.mate else {
            return;
        };
        let to = if hit.at.start == head { mate.end } else { mate.start };
        self.sel = Selection::caret(to);
    }
}
