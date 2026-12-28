//! Troupe's code editor model for the Rune client.
//!
//! [`Editor`] holds what the React editor's CodeMirror state holds for one file: the text in a
//! [`ropey::Rope`], the selection, and the undo history. Every user action is a [`Command`] run
//! through [`Editor::apply`], so a test replays recorded input the way the view sends it. The
//! moves and edits follow CodeMirror's default keymap as `use-codemirror.ts` configures it:
//! one caret (no `allowMultipleSelections`), Tab and Shift+Tab (Mod-] and Mod-[) indent lines
//! by two spaces (`indentWithTab`), Enter keeps the line's indent, and Home goes to the indent
//! first. [`comment`] and the line commands (move, copy, delete and select line, matching
//! bracket) are the rest of `defaultKeymap`'s editing bindings.
//!
//! [`find`] holds find and replace and go to line, [`wrap`] the soft wrap of a line, and
//! [`highlight`] the syntax tags. The crate has no UI and no I/O and compiles for wasm.
//! `docs/rune/decisions.md` ("Code editor buffer") records why a rope with snapshot undo.

#![forbid(unsafe_code)]

mod clusters;
mod extending_table;
pub mod comment;
pub mod find;
pub mod fold;
pub mod highlight;
pub mod matching;
mod history;
mod indent;
mod lines;
mod motion;
mod pointer;
mod recut;
pub mod wrap;

#[cfg(test)]
mod buffer_tests;
#[cfg(test)]
mod clusters_props_tests;
#[cfg(test)]
mod comment_tests;
#[cfg(test)]
mod find_tests;
#[cfg(test)]
mod fold_tests;
#[cfg(test)]
mod highlight_tests;
#[cfg(test)]
mod indent_tests;
#[cfg(test)]
mod keys_tests;
#[cfg(test)]
mod lines_tests;
#[cfg(test)]
mod matching_tests;
#[cfg(test)]
mod wrap_tests;

use std::ops::Range;

pub use ropey::Rope;

use history::History;
use lines::map_pos;
pub use motion::Motion;
pub use pointer::Spot;

/// CodeMirror's default `indentUnit`.
pub const INDENT: &str = "  ";

/// The anchor and the caret (`head`), as char offsets into the text. Equal when nothing is
/// selected.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Selection {
    pub anchor: usize,
    pub head: usize,
}

impl Selection {
    #[must_use]
    pub const fn caret(at: usize) -> Self {
        Self { anchor: at, head: at }
    }

    #[must_use]
    pub fn range(self) -> Range<usize> {
        self.anchor.min(self.head)..self.anchor.max(self.head)
    }

    #[must_use]
    pub fn is_empty(self) -> bool {
        self.anchor == self.head
    }
}

/// One user action.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Command {
    /// Typed, pasted or composed text, replacing the selection.
    Insert(String),
    /// Enter: a line break that keeps the line's indent, one unit more after an opening bracket.
    Newline,
    Backspace,
    Delete,
    DeleteWordBackward,
    DeleteWordForward,
    /// Tab: every selected line one indent unit deeper.
    Indent,
    /// Shift+Tab: every selected line one indent unit shallower.
    Outdent,
    Move { motion: Motion, extend: bool },
    SelectAll,
    /// A find match, or a caret put somewhere.
    Select(Selection),
    /// A pointer press: two clicks select a word, three a line. Shift goes on from the selection.
    Press { spot: Spot, clicks: u32, shift: bool },
    /// The pointer moved since the last [`Command::Press`].
    Drag(Spot),
    Undo,
    Redo,
    /// Mod-/: line comments in the language (a [`highlight::language_for_path`] name), else
    /// block comments around the selected lines. Nothing in a language without comments.
    ToggleComment(Option<&'static str>),
    /// Shift-Alt-a: block comment tokens around the selection.
    ToggleBlockComment(Option<&'static str>),
    /// Alt-Up, Alt-Down: the selected lines swap with the line above or below.
    MoveLines { down: bool },
    /// Shift-Alt-Up, Shift-Alt-Down: a copy of the selected lines above or below.
    CopyLines { down: bool },
    /// Shift-Mod-k: delete the selected lines.
    DeleteLines,
    /// Alt-l: select the whole selected lines.
    SelectLine,
    /// Mod-Alt-\\: auto-indent the selected lines by their brackets, in a language with brace
    /// blocks (JS, TS, JSON, CSS, Rust); nothing in the others.
    IndentSelection(Option<&'static str>),
    /// Mod-Enter: a new indented line below the caret's line.
    InsertBlankLine,
    /// Shift-Mod-\\: the caret to the bracket matching the one beside it.
    MatchBracket(matching::Lex),
}

/// One open file's text, selection and history.
#[derive(Clone)]
pub struct Editor {
    text: Rope,
    sel: Selection,
    history: History,
    /// Bumped by every change to the text.
    revision: u64,
    /// The column Up and Down aim for, kept across a run of vertical moves.
    goal: Option<usize>,
    /// The soft wrap width in columns (0 is no wrap); Up and Down move by wrapped rows.
    wrap: usize,
    pressed: Option<pointer::Pressed>,
    /// The word or line that clicks selected: Shift with a key goes on from either end of it.
    undirected: Option<Selection>,
    /// What the language counts to a word besides letters, digits and `_` (`wordChars`).
    words: &'static str,
}

impl Editor {
    /// An editor over `text`, line breaks read as CodeMirror reads them: `\r\n` and `\r`
    /// become `\n`, so a save writes `\n` as the React editor does.
    #[must_use]
    pub fn new(text: &str) -> Self {
        Self {
            text: Rope::from_str(&normalize(text)),
            sel: Selection::default(),
            history: History::default(),
            revision: 0,
            goal: None,
            wrap: 0,
            pressed: None,
            undirected: None,
            words: "",
        }
    }

    #[must_use]
    pub fn rope(&self) -> &Rope {
        &self.text
    }

    #[must_use]
    pub fn text(&self) -> String {
        self.text.to_string()
    }

    #[must_use]
    pub fn selection(&self) -> Selection {
        self.sel
    }

    #[must_use]
    pub fn revision(&self) -> u64 {
        self.revision
    }

    #[must_use]
    pub fn len_lines(&self) -> usize {
        self.text.len_lines()
    }

    /// The caret's line and column, both from 1 (CodeMirror's `line.number` and
    /// `head - line.from + 1`).
    #[must_use]
    pub fn line_col(&self) -> (usize, usize) {
        let line = self.text.char_to_line(self.sel.head);
        (line + 1, self.sel.head - self.text.line_to_char(line) + 1)
    }

    /// Sets which language's words the keys and the pointer go by (a
    /// [`highlight::language_for_path`] name).
    pub fn set_language(&mut self, lang: Option<&str>) {
        self.words = match lang {
            Some("css") => "-",
            Some("html") => "-_",
            Some("javascript" | "typescript") => "$",
            _ => "",
        };
    }

    pub fn set_wrap(&mut self, columns: usize) {
        self.wrap = columns;
    }

    #[must_use]
    pub fn can_undo(&self) -> bool {
        self.history.can_undo()
    }

    #[must_use]
    pub fn can_redo(&self) -> bool {
        self.history.can_redo()
    }

    /// Runs one action at `now` (seconds; edits within half a second join one undo step).
    /// Returns whether the text or the selection changed.
    pub fn apply(&mut self, command: Command, now: f64) -> bool {
        let before = (self.revision, self.sel);
        if !matches!(command, Command::Move { motion: Motion::Up | Motion::Down | Motion::PageUp(_) | Motion::PageDown(_), .. }) {
            self.goal = None;
        }
        let words = self.words;
        let undirected = self.undirected.filter(|sel| *sel == self.sel);
        let keeps = matches!(command, Command::ToggleComment(_) | Command::ToggleBlockComment(_) | Command::CopyLines { down: true });
        if matches!(command, Command::Select(_) | Command::SelectAll | Command::SelectLine) {
            self.undirected = None;
        }
        match command {
            Command::Insert(text) => {
                let text = normalize(&text);
                if !text.is_empty() || !self.sel.is_empty() {
                    let typed = text.chars().count() == 1;
                    self.put(self.sel.range(), text, typed, now);
                }
            }
            Command::Newline => self.newline(now),
            Command::Backspace => self.delete_to(motion::backspace, now),
            Command::Delete => self.delete_to(motion::delete, now),
            Command::DeleteWordBackward => self.delete_to(|text, head| motion::delete_group(words, text, head, false), now),
            Command::DeleteWordForward => self.delete_to(|text, head| motion::delete_group(words, text, head, true), now),
            Command::Indent => self.indent(true, now),
            Command::Outdent => self.indent(false, now),
            Command::Move { motion, extend } => self.move_caret(motion, extend),
            Command::SelectAll => self.sel = Selection { anchor: 0, head: self.text.len_chars() },
            Command::Select(sel) => self.sel = self.clamp(sel),
            Command::Press { spot, clicks, shift } => self.press(spot, clicks, shift),
            Command::Drag(spot) => self.drag(spot),
            Command::ToggleComment(lang) => self.toggle_comment(lang, now),
            Command::ToggleBlockComment(lang) => self.toggle_block_comment(lang, now),
            Command::MoveLines { down } => self.move_lines(down, now),
            Command::CopyLines { down } => self.copy_lines(down, now),
            Command::DeleteLines => self.delete_lines(now),
            Command::SelectLine => self.select_lines(),
            Command::IndentSelection(lang) => self.indent_selection(lang, now),
            Command::InsertBlankLine => self.insert_blank_line(now),
            Command::MatchBracket(lex) => self.match_bracket(lex),
            Command::Undo => {
                if let Some((text, sel)) = self.history.undo(&self.text) {
                    self.restore(text, sel);
                }
            }
            Command::Redo => {
                if let Some((text, sel)) = self.history.redo(&self.text) {
                    self.restore(text, sel);
                }
            }
        }
        if keeps && undirected.is_some() {
            self.undirected = Some(self.sel);
        }
        if before.0 == self.revision && before.1 != self.sel {
            self.history.end_step();
        }
        before != (self.revision, self.sel)
    }

    /// Replaces `range` (char offsets) with `text` as one undo step and puts the caret after
    /// it: a find match's replace.
    pub fn replace(&mut self, range: Range<usize>, text: &str, now: f64) {
        self.put(range, normalize(text), false, now);
    }

    /// Replaces each of `ranges` (sorted, not overlapping) with its text, as one undo step.
    pub fn replace_many(&mut self, edits: Vec<(Range<usize>, String)>, now: f64) {
        if edits.is_empty() {
            return;
        }
        let edits: Vec<(Range<usize>, String)> = edits.into_iter().map(|(r, t)| (r, normalize(&t))).collect();
        let (mut shift, mut end) = (0isize, 0usize);
        for (range, text) in &edits {
            let n = text.chars().count();
            end = range.start.saturating_add_signed(shift) + n;
            shift += n as isize - range.len() as isize;
        }
        self.commit(&edits, Selection::caret(end), false, now);
    }

    /// Swaps the whole text for `text` (a reload from disk) as an undo step of its own, keeping the
    /// caret's offset where it still fits.
    pub fn reset(&mut self, text: &str, now: f64) {
        let head = self.sel.head;
        self.commit(&[(0..self.text.len_chars(), normalize(text))], Selection::caret(head), false, now);
        // One undo must not take a restored draft with what was typed after it.
        self.history.end_step();
    }

    /// The char offset of `line` and `column` (both from 1), each clamped into the text.
    #[must_use]
    pub fn offset_of(&self, line: usize, column: usize) -> usize {
        let line = line.clamp(1, self.text.len_lines()) - 1;
        let start = self.text.line_to_char(line);
        start + (column.max(1) - 1).min(line_len(&self.text, line))
    }

    /// `at`, or the start of the character that it is inside of.
    #[must_use]
    pub fn whole_character(&self, at: usize) -> usize {
        clusters::around(&self.text, at.min(self.text.len_chars())).start
    }

    /// How many columns `from..to` takes on its row, where a character is one column. `from`
    /// starts a character.
    #[must_use]
    pub fn columns_between(&self, from: usize, to: usize) -> usize {
        clusters::starts(&self.text, from, to.max(from)).count()
    }

    /// The offset `columns` after `from` on its row, which ends at `to`.
    #[must_use]
    pub fn at_column(&self, from: usize, columns: usize, to: usize) -> usize {
        clusters::starts(&self.text, from, to.max(from)).nth(columns).unwrap_or(to.max(from))
    }

    /// The [`Spot`] at `x` columns after `from` on its row, which ends at `to`.
    #[must_use]
    pub fn spot_at(&self, from: usize, x: f32, to: usize) -> Spot {
        let column = x.round().max(0.0);
        Spot { at: self.at_column(from, column as usize, to), after: x >= column }
    }

    fn clamp(&self, sel: Selection) -> Selection {
        let len = self.text.len_chars();
        Selection { anchor: sel.anchor.min(len), head: sel.head.min(len) }
    }

    fn restore(&mut self, text: Rope, sel: Selection) {
        self.text = text;
        self.revision += 1;
        self.sel = self.clamp(sel);
    }

    fn splice(&mut self, range: Range<usize>, text: &str) {
        if !range.is_empty() {
            self.text.remove(range.clone());
        }
        if !text.is_empty() {
            self.text.insert(range.start, text);
        }
        self.revision += 1;
    }

    /// Replaces `range` with `text` and puts the caret after it.
    fn put(&mut self, range: Range<usize>, text: String, joins: bool, now: f64) {
        let caret = range.start + text.chars().count();
        self.commit(&[(range, text)], Selection::caret(caret), joins, now);
    }

    /// Deletes the selection, or from the caret to where `reach` says.
    fn delete_to(&mut self, reach: impl Fn(&Rope, usize) -> usize, now: f64) {
        let mut range = self.sel.range();
        if range.is_empty() {
            let to = reach(&self.text, self.sel.head);
            range = to.min(self.sel.head)..to.max(self.sel.head);
        }
        if !range.is_empty() {
            self.put(range, String::new(), true, now);
        }
    }

    /// Enter (`insertNewlineAndIndent`): the new line gets the line's indent, and the spaces
    /// after the caret go. So do those before it when there is nothing else. Between two
    /// brackets the second one gets a line of its own.
    fn newline(&mut self, now: f64) {
        let Range { mut start, mut end } = self.sel.range();
        let line = self.text.char_to_line(start);
        let (line_start, line_end) = (self.text.line_to_char(line), self.line_end(line));
        let indent = self.text.slice(line_start..line_start + self.leading_ws(line)).to_string();
        while end < line_end && self.text.char(end).is_whitespace() {
            end += 1;
        }
        let mut before = start;
        while before > line_start && self.text.char(before - 1).is_whitespace() {
            before -= 1;
        }
        if before == line_start {
            start = line_start;
        }
        let opener = (before > line_start).then(|| self.text.char(before - 1));
        let mut text = format!("\n{indent}");
        if matches!(opener, Some('{' | '(' | '[')) {
            text.push_str(INDENT);
        }
        let caret = start + text.chars().count();
        if matches!((opener, self.text.get_char(end)), (Some('{'), Some('}')) | (Some('('), Some(')')) | (Some('['), Some(']'))) {
            let caret = caret - (start - before);
            text.push_str(&format!("\n{indent}"));
            self.commit(&[(before..end, text)], Selection::caret(caret), false, now);
        } else {
            self.commit(&[(start..end, text)], Selection::caret(caret), false, now);
        }
    }

    /// Shift+Tab takes the indent from its end, so a caret in the indent before that stays.
    fn indent(&mut self, deeper: bool, now: f64) {
        let (first, last) = self.line_block();
        let mut changes = Vec::new();
        for line in first..=last {
            let start = self.text.line_to_char(line);
            if deeper {
                changes.push((start..start, INDENT.to_owned()));
                continue;
            }
            let end = start + self.leading_ws(line);
            let spaces = (start..end).rev().take(INDENT.len()).take_while(|at| self.text.char(*at) == ' ').count();
            let tab = spaces == 0 && end > start && self.text.char(end - 1) == '\t';
            if spaces > 0 || tab {
                changes.push((end - spaces.max(1)..end, String::new()));
            }
        }
        let at = |pos| map_pos(&changes, pos, true);
        let sel = Selection { anchor: at(self.sel.anchor), head: at(self.sel.head) };
        self.commit(&changes, sel, !deeper, now);
    }

    fn move_caret(&mut self, motion: Motion, extend: bool) {
        if !extend && !self.sel.is_empty() {
            // The selection gives way to a caret at its side (`rangeEnd`).
            let range = self.sel.range();
            let side = match motion {
                Motion::Left | Motion::WordLeft | Motion::Up | Motion::PageUp(_) => Some(range.start),
                Motion::Right | Motion::WordRight | Motion::Down | Motion::PageDown(_) => Some(range.end),
                Motion::LineStart | Motion::LineEnd | Motion::DocStart | Motion::DocEnd => None,
            };
            if let Some(at) = side {
                self.sel = Selection::caret(at);
                self.goal = None;
                return;
            }
        }
        let back = matches!(motion, Motion::Left | Motion::WordLeft | Motion::Up | Motion::PageUp(_) | Motion::LineStart);
        let whole = matches!(motion, Motion::DocStart | Motion::DocEnd);
        if extend && !whole && self.undirected.take() == Some(self.sel) && (self.sel.head < self.sel.anchor) != back {
            self.sel = Selection { anchor: self.sel.head, head: self.sel.anchor };
        }
        let head = motion::target(self, motion);
        self.sel = if extend { Selection { anchor: self.sel.anchor, head } } else { Selection::caret(head) };
    }
}

/// `line`'s length in chars without its line break.
#[must_use]
pub fn line_len(text: &Rope, line: usize) -> usize {
    let slice = text.line(line);
    let n = slice.len_chars();
    if n > 0 && slice.char(n - 1) == '\n' { n - 1 } else { n }
}

fn normalize(text: &str) -> String {
    if text.contains('\r') {
        text.replace("\r\n", "\n").replace('\r', "\n")
    } else {
        text.to_owned()
    }
}
