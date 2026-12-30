//! Where a move takes the caret, as CodeMirror's default keymap moves it: by character, by
//! group (`cursorGroupLeft`: a run of word characters or of other non-space characters, with the
//! spaces and line breaks before it), by row (wrapped rows when the editor wraps), to the
//! line's indent then its start (Home), and by page.

use ropey::Rope;

use crate::{Editor, INDENT, clusters, line_len, wrap};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Motion {
    Left,
    Right,
    WordLeft,
    WordRight,
    Up,
    Down,
    /// Home: the end of the indent, or the line start when the caret is there already.
    LineStart,
    LineEnd,
    DocStart,
    DocEnd,
    /// Up or down by this many rows.
    PageUp(usize),
    PageDown(usize),
}

/// `CharCategory`; a line break is a space.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Group {
    Space,
    Word,
    Other,
}

/// What the character in `from..to` is, of which one part decides. `words` has what else is part
/// of a word.
pub(crate) fn group(words: &str, text: &Rope, from: usize, to: usize) -> Group {
    let mut chars = text.slice(from..to).chars();
    if chars.clone().all(char::is_whitespace) {
        Group::Space
    } else if chars.any(|c| c.is_alphanumeric() || c == '_' || words.contains(c)) {
        Group::Word
    } else {
        Group::Other
    }
}

/// The caret one character on from `at`, over a line break too (`moveByChar`).
pub(crate) fn step(text: &Rope, at: usize, forward: bool) -> usize {
    let to = if forward { clusters::next(text, at) } else { clusters::previous(text, at) };
    match (to == at, forward) {
        (false, _) => to,
        (true, true) => (at + 1).min(text.len_chars()),
        (true, false) => at.saturating_sub(1),
    }
}

/// `moveByGroup`: over spaces and line breaks, then over the run of one group after them.
fn by_group(words: &str, text: &Rope, head: usize, forward: bool) -> usize {
    let (mut at, mut run) = (head, None);
    loop {
        let to = step(text, at, forward);
        if to == at {
            return at;
        }
        let next = group(words, text, at.min(to), at.max(to));
        match run {
            Some(run) if run != Group::Space && run != next => return at,
            _ => run = Some(next),
        }
        at = to;
    }
}

/// `deleteByGroup`: over a run of one group on the line, with one space before it; a line break
/// only on its own.
pub(crate) fn delete_group(words: &str, text: &Rope, head: usize, forward: bool) -> usize {
    let (start, end) = clusters::line_of(text, head);
    let edge = if forward { end } else { start };
    if head == edge {
        return step(text, head, forward);
    }
    let (mut at, mut run) = (head, None);
    while at != edge {
        let to = step(text, at, forward);
        let next = group(words, text, at.min(to), at.max(to));
        if run.is_some_and(|run| run != next) {
            break;
        }
        if at != head || at.abs_diff(to) != 1 || text.char(at.min(to)) != ' ' {
            run = Some(next);
        }
        at = to;
    }
    at
}

/// How far Delete reaches from `head` (`deleteCharForward`).
pub(crate) fn delete(text: &Rope, head: usize) -> usize {
    step(text, head, true)
}

/// How far Backspace reaches from `head` (`deleteCharBackward`): in a line's indent to the step
/// before, else over one character.
pub(crate) fn backspace(text: &Rope, head: usize) -> usize {
    const TAB: usize = 4;
    let (start, _) = clusters::line_of(text, head);
    if head == start {
        return head.saturating_sub(1);
    }
    let before = text.slice(start..head);
    if head - start >= 200 || !before.chars().all(|c| c == ' ' || c == '\t') {
        return clusters::backspace(text, head);
    }
    if text.char(head - 1) == '\t' {
        return head - 1;
    }
    let column = before.chars().fold(0, |column, c| if c == '\t' { column + TAB - column % TAB } else { column + 1 });
    let step = match column % INDENT.len() {
        0 => INDENT.len(),
        rest => rest,
    };
    let spaces = (start..head).rev().take(step).take_while(|&at| text.char(at) == ' ').count();
    head - spaces
}

/// The caret offset `motion` reaches from the editor's caret. Updates the vertical goal.
pub fn target(ed: &mut Editor, motion: Motion) -> usize {
    let text = &ed.text;
    let head = ed.sel.head;
    let len = text.len_chars();
    match motion {
        Motion::Left => step(text, head, false),
        Motion::Right => step(text, head, true),
        Motion::WordLeft => by_group(ed.words, text, head, false),
        Motion::WordRight => by_group(ed.words, text, head, true),
        Motion::Up => vertical(ed, -1),
        Motion::Down => vertical(ed, 1),
        Motion::PageUp(rows) => vertical(ed, -(rows.max(1) as isize)),
        Motion::PageDown(rows) => vertical(ed, rows.max(1) as isize),
        Motion::LineStart => {
            let line = text.char_to_line(head);
            let start = text.line_to_char(line);
            let indent = text.line(line).chars().take_while(|c| *c == ' ' || *c == '\t').count();
            let indent = start + indent.min(line_len(text, line));
            // An accent can stand on the last space.
            let indent = ed.whole_character(indent);
            if head == indent { start } else { indent }
        }
        Motion::LineEnd => {
            let line = text.char_to_line(head);
            text.line_to_char(line) + line_len(text, line)
        }
        Motion::DocStart => 0,
        Motion::DocEnd => len,
    }
}

/// `rows` visual rows up (negative) or down from the caret, aiming for the goal column. At the
/// first or last row the caret goes to the text's start or end, as CodeMirror's does.
fn vertical(ed: &mut Editor, rows: isize) -> usize {
    let text = &ed.text;
    let head = ed.sel.head;
    let line = text.char_to_line(head);
    let line_start = text.line_to_char(line);
    let starts = row_starts(ed, line);
    let row = starts.iter().rposition(|s| *s <= head - line_start).unwrap_or(0);
    let column = ed.columns_between(line_start + starts[row], head);
    let goal = *ed.goal.get_or_insert(column);
    let (mut line, mut row) = (line, row as isize + rows);
    loop {
        if row < 0 {
            if line == 0 {
                return 0;
            }
            line -= 1;
            row += row_starts(ed, line).len() as isize;
        } else {
            let n = row_starts(ed, line).len() as isize;
            if row < n {
                break;
            }
            if line + 1 >= ed.text.len_lines() {
                return ed.text.len_chars();
            }
            row -= n;
            line += 1;
        }
    }
    let starts = row_starts(ed, line);
    let row = row as usize;
    let row_end = starts.get(row + 1).map_or(line_len(&ed.text, line), |next| next.saturating_sub(1).max(starts[row]));
    let start = ed.text.line_to_char(line);
    ed.whole_character(ed.at_column(start + starts[row], goal, start + row_end))
}

fn row_starts(ed: &Editor, line: usize) -> Vec<usize> {
    if ed.wrap == 0 {
        return vec![0];
    }
    wrap::rows(ed.text.line(line).chars().filter(|c| *c != '\n'), ed.wrap)
}
