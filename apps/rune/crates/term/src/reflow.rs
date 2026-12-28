//! `Buffer._reflow` of xterm.js: when the width changes, a line that the terminal wrapped is
//! wrapped again at the new width, so nothing of it is lost. The line with the cursor stays as
//! it is (`reflowCursorLine: false`): the program that drew it draws it again.
//!
//! The cells and the cursor are those of xterm.js as long as no text stands below the cursor.
//! With text there, xterm.js moves the cursor off its line and drops some of the text; here the
//! cursor stays on its line, and text goes only when the cursor would leave the screen.

use std::collections::VecDeque;

use crate::buffer::Buffer;
use crate::cell::{Cell, Line, Style};

impl Buffer {
    /// Wraps the lines again. Each holds at least `cols` cells; the caller cuts them to `cols`
    /// afterwards. `mark` is a line counted from the buffer's first one ever.
    pub fn reflow(&mut self, old_cols: usize, cols: usize, rows: usize, mark: &mut Option<usize>) {
        if cols == old_cols {
            return;
        }
        let base = self.base(rows);
        let cursor = base + self.y;
        // A prompt that left the scrollback has no line any more.
        *mark = mark.filter(|&mark| mark >= self.dropped);
        // The lines that move along: the cursor's, the saved cursor's and the prompt's.
        let old = [cursor, self.saved.y, mark.map_or(0, |mark| mark - self.dropped)];
        let mut new = old;
        let (len, mut start) = (self.lines.len(), 0);
        let mut lines = std::mem::take(&mut self.lines).into_iter().peekable();
        while let Some(first) = lines.next() {
            let mut group = vec![first];
            while let Some(line) = lines.next_if(|line| line.wrapped) {
                group.push(line);
            }
            let end = start + group.len();
            let fits = if cols > old_cols { group.len() == 1 } else { group.len() == 1 && group[0].text_width() <= cols };
            // The saved cursor stays at its character, also when that moves to another line.
            let mut saved = (start..end).contains(&old[1]).then(|| (old[1] - start, self.saved.x));
            if !fits && !(start..end).contains(&cursor) {
                group = rewrap(group, old_cols, cols, &mut saved);
            }
            for (old, new) in old.iter().zip(&mut new) {
                if (start..end).contains(old) {
                    *new = self.lines.len() + (old - start).min(group.len() - 1);
                }
            }
            if let Some((row, col)) = saved {
                new[1] = self.lines.len() + row.min(group.len() - 1);
                self.saved.x = col;
            }
            self.lines.extend(group);
            start = end;
        }
        let [mut cursor, saved, prompt] = new;
        // Without scrollback the blank lines below the cursor make room first.
        let spare = if base == 0 { self.lines.len().saturating_sub(len) } else { 0 };
        for _ in 0..spare {
            if self.lines.len() > cursor + 1 && self.lines.back().is_some_and(|line| line.text_width() == 0) {
                self.lines.pop_back();
            }
        }
        self.lines.truncate(cursor + rows);
        self.fill_rows(cols, rows, Style::default());
        let extra = self.lines.len().saturating_sub(self.cap);
        self.lines.drain(..extra);
        cursor -= extra;
        self.y = cursor - self.base(rows);
        self.saved.y = saved.saturating_sub(extra);
        *mark = mark.map(|_| self.dropped + prompt);
        self.dropped += extra;
    }
}

/// The lines of one wrapped line, wrapped at `cols` instead of `old_cols`. `place` is a row and
/// a column in them.
fn rewrap(old: Vec<Line>, old_cols: usize, cols: usize, place: &mut Option<(usize, usize)>) -> Vec<Line> {
    let mut cells = Vec::with_capacity(old.len() * old_cols);
    let mut placed = None;
    for (at, line) in old.iter().enumerate() {
        if let Some((row, col)) = *place
            && row == at
        {
            placed = Some(cells.len() + col);
        }
        cells.extend_from_slice(&line.cells[..wrapped_width(line, old.get(at + 1), old_cols)]);
    }
    // The cursor's line isn't wrapped again, so its edge may have cut a wide character in two.
    if cells.last().is_some_and(|cell| cell.width == 2) {
        cells.push(Cell::spacer(Style::default()));
    }
    let lengths = wrap(&cells, cols);
    if let Some(mut col) = placed {
        let mut row = 0;
        while row + 1 < lengths.len() && col >= lengths[row] {
            col -= lengths[row];
            row += 1;
        }
        *place = Some((row, col));
    }
    let (mut old, mut lines) = (VecDeque::from(old), Vec::with_capacity(lengths.len().max(1)));
    let mut from = 0;
    for length in lengths {
        // A line that is there keeps its marks, and its own blank cells when it gets narrower.
        let clear = cols > old_cols || old.is_empty();
        let mut line = old.pop_front().unwrap_or_else(|| Line { wrapped: true, ..Line::new(cols, Style::default()) });
        line.cells[..length].clone_from_slice(&cells[from..from + length]);
        let blank = if clear { length..cols } else { length..cols.min(length + 1) };
        line.cells[blank].fill(Cell::blank(Style::default()));
        lines.push(line);
        from += length;
    }
    if cols < old_cols || lines.is_empty() {
        // Blank lines at the end of it.
        lines.extend(old);
    }
    while cols > old_cols && lines.len() > 1 && lines.last().is_some_and(|line| line.text_width() == 0) {
        lines.pop();
    }
    lines
}

/// `getWrappedLineTrimmedLength`: the cells of `line` that are text when `next` goes on with it.
/// A blank last cell before a wide character is there because that didn't fit.
fn wrapped_width(line: &Line, next: Option<&Line>, cols: usize) -> usize {
    let Some(next) = next else { return line.text_width().min(line.cells.len()) };
    let last = &line.cells[cols - 1];
    let gap = !last.has_content() && last.width == 1 && next.cells[0].width == 2;
    cols - usize::from(gap)
}

/// `reflowSmallerGetNewLineLengths`: how many cells go on each line of `cols`. A wide character
/// isn't cut in two.
fn wrap(cells: &[Cell], cols: usize) -> Vec<usize> {
    let mut lengths = Vec::new();
    let mut from = 0;
    while from < cells.len() {
        let left = cells.len() - from;
        let length = if left < cols { left } else { cols - usize::from(cells[from + cols - 1].width == 2) };
        lengths.push(length);
        from += length;
    }
    lengths
}
