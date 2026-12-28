//! Toggle line comment (Mod-/) and toggle block comment (Shift-Alt-a), as `@codemirror/commands`
//! 6.10's `comment.ts` does them, with the comment tokens the React editor's grammars declare
//! (`use-codemirror.ts` `loadLanguage`). JSON, TOML and every language without a grammar there
//! have no tokens, so both keys do nothing in them, as in React.
//!
//! The editor has one selection, so the per-range loops of `comment.ts` run once. Each edit is
//! one undo step.

use std::ops::Range;

use crate::lines::{Change, map_pos};
use crate::{Editor, Selection};

/// The comment syntax of one language: CodeMirror's `commentTokens` language data.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Tokens {
    pub line: Option<&'static str>,
    pub block: Option<(&'static str, &'static str)>,
}

const C_STYLE: Tokens = Tokens { line: Some("//"), block: Some(("/*", "*/")) };
const CSS: Tokens = Tokens { line: None, block: Some(("/*", "*/")) };
const HASH: Tokens = Tokens { line: Some("#"), block: None };
const HTML: Tokens = Tokens { line: None, block: Some(("<!--", "-->")) };
const ASTRO: Tokens = Tokens { line: Some("//"), block: Some(("<!--", "-->")) };

/// The tokens of `lang` (a [`crate::highlight::language_for_path`] name) at char offset `pos`
/// of `text`. HTML has the tokens of the `<script>` or `<style>` the offset is inside, as the
/// nested JavaScript and CSS grammars give them.
#[must_use]
pub fn tokens_at(lang: Option<&str>, text: &ropey::Rope, pos: usize) -> Tokens {
    match lang {
        Some("javascript" | "typescript" | "rust") => C_STYLE,
        Some("css") => CSS,
        Some("python" | "yaml") => HASH,
        Some("markdown") => HTML,
        Some("astro") => ASTRO,
        Some("html") => match embedded(&text.slice(..pos.min(text.len_chars())).to_string()) {
            Some("script") => C_STYLE,
            Some("style") => CSS,
            _ => HTML,
        },
        _ => Tokens::default(),
    }
}

/// `script` or `style` when the end of `prefix` is inside such an element's content.
fn embedded(prefix: &str) -> Option<&'static str> {
    let lower = prefix.to_ascii_lowercase();
    ["script", "style"].into_iter().find(|name| {
        let open = format!("<{name}");
        let opened = lower.match_indices(&open).filter(|(i, _)| {
            lower[i + open.len()..].chars().next().is_some_and(|c| c.is_whitespace() || c == '>' || c == '/')
        });
        let Some((at, _)) = opened.last() else { return false };
        let closed = lower.rfind(&format!("</{name}")).is_some_and(|c| c > at);
        !closed && lower[at..].contains('>')
    })
}

/// A block comment found around a range: where its open and close tokens end and start, and
/// whether a space separates each from the text (`findBlockComment`).
struct Found {
    open: (usize, usize),
    close: (usize, usize),
}

const MARGIN: usize = 50;

impl Editor {
    fn slice(&self, from: usize, to: usize) -> Vec<char> {
        let len = self.text.len_chars();
        self.text.slice(from.min(len)..to.min(len)).chars().collect()
    }

    /// Mod-/ (`toggleComment`): line comments when the language has them, else block comments
    /// around each selected line.
    pub(crate) fn toggle_comment(&mut self, lang: Option<&str>, now: f64) {
        let range = self.sel.range();
        let first = self.text.line_to_char(self.text.char_to_line(range.start));
        let tokens = tokens_at(lang, &self.text, first);
        if let Some(token) = tokens.line {
            self.line_comment(token, now);
        } else if tokens.block.is_some() {
            let r = self.line_range();
            self.block_comment(lang, r, now);
        }
    }

    /// Shift-Alt-a (`toggleBlockComment`): block comment tokens around the selection.
    pub(crate) fn toggle_block_comment(&mut self, lang: Option<&str>, now: f64) {
        let r = self.sel.range();
        self.block_comment(lang, r, now);
    }

    /// The selected lines as one range, from the first line's indent (`selectedLineRanges`).
    fn line_range(&self) -> Range<usize> {
        let r = self.sel.range();
        let from_line = self.text.char_to_line(r.start);
        let from_end = self.line_end_of(from_line);
        let mut to_line = if r.end <= from_end { from_line } else { self.text.char_to_line(r.end) };
        let to_start = self.text.line_to_char(to_line);
        if to_line > from_line && to_start == r.end {
            to_line = if r.end == from_end + 1 { from_line } else { self.text.char_to_line(r.end - 1) };
        }
        let start = self.text.line_to_char(from_line);
        let indent = self.slice(start, from_end).iter().take_while(|c| c.is_whitespace()).count();
        start + indent..self.line_end_of(to_line)
    }

    fn line_end_of(&self, line: usize) -> usize {
        self.text.line_to_char(line) + crate::line_len(&self.text, line)
    }

    fn line_comment(&mut self, token: &str, now: f64) {
        struct Row {
            start: usize,
            len: usize,
            indent: usize,
            comment: Option<usize>,
        }
        let range = self.sel.range();
        let (from, to) = (range.start, range.end);
        let token_len = token.chars().count();
        let mut rows: Vec<Row> = Vec::new();
        let mut min_indent = usize::MAX;
        let mut line = self.text.char_to_line(from);
        while line < self.text.len_lines() {
            let start = self.text.line_to_char(line);
            if line > self.text.char_to_line(from) && start > to {
                break;
            }
            if from == to || to > start {
                let chars = self.slice(start, self.line_end_of(line));
                let indent = chars.iter().take_while(|c| c.is_whitespace()).count();
                let at: String = chars.iter().skip(indent).take(token_len).collect();
                if indent < chars.len() {
                    min_indent = min_indent.min(indent);
                }
                rows.push(Row { start, len: chars.len(), indent, comment: (at == token).then_some(indent) });
            }
            line += 1;
        }
        for row in &mut rows {
            if row.indent < row.len {
                row.indent = min_indent;
            }
        }
        let single = rows.len() == 1;
        let mut changes: Vec<Change> = Vec::new();
        let comment = rows.iter().any(|r| r.comment.is_none() && (r.indent < r.len || single));
        let after = comment;
        if comment {
            for row in rows.iter().filter(|r| single || r.indent < r.len) {
                let at = row.start + row.indent;
                changes.push((at..at, format!("{token} ")));
            }
        } else if rows.iter().any(|r| r.comment.is_some()) {
            for row in rows.iter().filter(|r| r.comment.is_some()) {
                let at = row.start + row.comment.unwrap_or(0);
                let mut end = at + token_len;
                if self.slice(end, end + 1) == [' '] {
                    end += 1;
                }
                changes.push((at..end, String::new()));
            }
        }
        if changes.is_empty() {
            return;
        }
        let sel = Selection {
            anchor: map_pos(&changes, self.sel.anchor, after),
            head: map_pos(&changes, self.sel.head, after),
        };
        self.commit(&changes, sel, true, now);
    }

    fn block_comment(&mut self, lang: Option<&str>, range: Range<usize>, now: f64) {
        let Some((open, close)) = tokens_at(lang, &self.text, range.start).block else {
            return;
        };
        let found = self.find_block(open, close, range.start, range.end);
        let changes: Vec<Change> = match found {
            None => vec![
                (range.start..range.start, format!("{open} ")),
                (range.end..range.end, format!(" {close}")),
            ],
            Some(Found { open: (open_at, open_margin), close: (close_at, close_margin) }) => vec![
                (open_at - open.chars().count()..open_at + open_margin, String::new()),
                (close_at - close_margin..close_at + close.chars().count(), String::new()),
            ],
        };
        let sel = Selection {
            anchor: map_pos(&changes, self.sel.anchor, false),
            head: map_pos(&changes, self.sel.head, false),
        };
        self.commit(&changes, sel, true, now);
    }

    /// `findBlockComment`: whether `from..to` is block-commented, with the comment's tokens
    /// either just outside the range or at its edges.
    fn find_block(&self, open: &str, close: &str, from: usize, to: usize) -> Option<Found> {
        let (open_len, close_len) = (open.chars().count(), close.chars().count());
        let before = self.slice(from.saturating_sub(MARGIN), from);
        let after = self.slice(to, to + MARGIN);
        let space_before = before.iter().rev().take_while(|c| c.is_whitespace()).count();
        let space_after = after.iter().take_while(|c| c.is_whitespace()).count();
        let before_off = before.len() - space_before;
        let text = |chars: &[char]| chars.iter().collect::<String>();
        if before_off >= open_len
            && text(&before[before_off - open_len..before_off]) == open
            && text(&after[space_after..(space_after + close_len).min(after.len())]) == close
        {
            return Some(Found {
                open: (from - space_before, usize::from(space_before > 0)),
                close: (to + space_after, usize::from(space_after > 0)),
            });
        }
        let (start_text, end_text) = if to - from <= 2 * MARGIN {
            let both = self.slice(from, to);
            (both.clone(), both)
        } else {
            (self.slice(from, from + MARGIN), self.slice(to - MARGIN, to))
        };
        let start_space = start_text.iter().take_while(|c| c.is_whitespace()).count();
        let end_space = end_text.iter().rev().take_while(|c| c.is_whitespace()).count();
        let end_off = end_text.len().checked_sub(end_space + close_len)?;
        let opens = text(&start_text[start_space.min(start_text.len())..(start_space + open_len).min(start_text.len())]) == open;
        let closes = text(&end_text[end_off..end_off + close_len]) == close;
        if !(opens && closes) {
            return None;
        }
        let spaced = |chars: &[char], i: Option<usize>| i.and_then(|i| chars.get(i)).is_some_and(|c| c.is_whitespace());
        Some(Found {
            open: (from + start_space + open_len, usize::from(spaced(&start_text, Some(start_space + open_len)))),
            close: (to - end_space - close_len, usize::from(spaced(&end_text, end_off.checked_sub(1)))),
        })
    }
}
