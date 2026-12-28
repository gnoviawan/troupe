//! Find and replace and go to line, as the React editor's find widget runs them
//! (`editor/find/codemirror-find.tsx` over CodeMirror's `SearchQuery`): plain text or a
//! regular expression (`search.rs`), case-insensitive unless asked, optionally whole words only; empty
//! matches skipped; at most [`MATCH_LIMIT`] counted. Ranges are char offsets.

use std::ops::Range;

use ropey::Rope;

use crate::lines::map_selection;
use crate::search::{Cursor, Hit, Pattern, unquote};
use crate::{Command, Editor, Selection, normalize};

/// CodeMirror's select-all-matches cap; past it the count reads "1000+".
pub const MATCH_LIMIT: usize = 1000;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Query {
    pub text: String,
    pub case_sensitive: bool,
    pub whole_word: bool,
    pub regex: bool,
    /// What else is part of a word: [`crate::word_characters`] of the file's language.
    pub words: &'static str,
}

/// The matches of a query, in document order.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Matches {
    pub ranges: Vec<Range<usize>>,
    /// More than [`MATCH_LIMIT`] matched.
    pub capped: bool,
}

impl Query {
    /// Whether there is something to find: a text or a regular expression without mistakes.
    #[must_use]
    pub fn is_valid(&self) -> bool {
        Pattern::new(self).is_some()
    }
}

/// The matches of `query` in `text`, at most [`MATCH_LIMIT`].
#[must_use]
pub fn matches(text: &Rope, query: &Query) -> Matches {
    let Some(find) = Find::new(text, query) else { return Matches::default() };
    let mut ranges: Vec<_> = find.cursor(0, None).filter(|hit| !hit.range.is_empty()).take(MATCH_LIMIT + 1).map(|hit| find.chars(&hit)).collect();
    let capped = ranges.len() > MATCH_LIMIT;
    ranges.truncate(MATCH_LIMIT);
    Matches { ranges, capped }
}

/// A query on a text (`StringQuery` and `RegExpQuery`).
struct Find<'a> {
    query: &'a Query,
    pattern: Pattern,
    rope: &'a Rope,
    source: String,
}

impl<'a> Find<'a> {
    fn new(rope: &'a Rope, query: &'a Query) -> Option<Self> {
        Some(Self { query, pattern: Pattern::new(query)?, rope, source: rope.to_string() })
    }

    /// The matches from `from` to `to`, or to the end (bytes).
    fn cursor(&self, from: usize, to: Option<usize>) -> Cursor<'_> {
        Cursor::new(&self.pattern, self.query, self.rope, &self.source[..to.unwrap_or(self.source.len())], from)
    }

    fn chars(&self, hit: &Hit) -> Range<usize> {
        self.rope.byte_to_char(hit.range.start)..self.rope.byte_to_char(hit.range.end)
    }

    /// `nextMatch`: the first match from `at.end` on, else the first of all.
    fn next(&self, at: &Range<usize>) -> Option<Hit> {
        let (start, end) = (self.rope.char_to_byte(at.start), self.rope.char_to_byte(at.end));
        if self.query.regex {
            return self.cursor(end, None).next().or_else(|| self.cursor(0, Some(start)).next());
        }
        let hit = self.cursor(end, None).overlapping().next().or_else(|| self.cursor(0, None).overlapping().next())?;
        (hit.range != (start..end)).then_some(hit)
    }

    /// `prevMatch`: the last match before `at`, else the last of all.
    fn previous(&self, at: usize) -> Option<Hit> {
        let at = self.rope.char_to_byte(at);
        let rest = if self.query.regex { at } else { 0 };
        self.cursor(0, Some(at)).overlapping().last().or_else(|| self.cursor(rest, None).overlapping().last())
    }

    /// What `hit` is replaced with (`getReplacement`): for a regular expression `$&` is the
    /// match, `$1` a group and `$$` a dollar.
    fn replacement(&self, hit: &Hit, replacement: &str) -> String {
        let text = unquote(replacement);
        if !self.query.regex {
            return normalize(&text);
        }
        let group = |i: usize| hit.groups.get(i).map(|g| g.clone().map_or("", |g| &self.source[g]));
        let mut out = String::new();
        let mut rest = text.as_str();
        while let Some(at) = rest.find('$') {
            out.push_str(&rest[..at]);
            rest = &rest[at + 1..];
            let digits = rest.bytes().take_while(u8::is_ascii_digit).count();
            // The longest number that is a group's.
            let numbered = (1..=digits).rev().find_map(|n| {
                let i = rest[..n].parse().ok().filter(|i| *i > 0)?;
                Some((n, group(i)?))
            });
            let (taken, with) = match rest.bytes().next() {
                Some(b'$') => (1, "$"),
                Some(b'&') => (1, group(0).unwrap_or_default()),
                _ => numbered.unwrap_or((0, "$")),
            };
            out.push_str(with);
            rest = &rest[taken..];
        }
        normalize(&(out + rest))
    }
}

/// The 1-based place of `range` among `ranges`, or 0 when it is not one of them.
#[must_use]
pub fn match_index(ranges: &[Range<usize>], range: &Range<usize>) -> usize {
    ranges
        .binary_search_by(|r| r.start.cmp(&range.start))
        .ok()
        .filter(|i| ranges[*i].end == range.end)
        .map_or(0, |i| i + 1)
}

/// Find as you type (`matchFrom`): the first match from `from` on, else from the top.
#[must_use]
pub fn match_from(text: &Rope, query: &Query, from: usize) -> Option<Range<usize>> {
    let find = Find::new(text, query)?;
    let at = text.char_to_byte(from);
    let hit = find.cursor(at, None).chain(find.cursor(0, Some(at))).find(|hit| !hit.range.is_empty())?;
    Some(find.chars(&hit))
}

/// The match after the selection (`findNext`), or with `backward` the one before it
/// (`findPrevious`).
#[must_use]
pub fn next_match(ed: &Editor, query: &Query, backward: bool) -> Option<Range<usize>> {
    let sel = ed.selection().range();
    let find = Find::new(ed.rope(), query)?;
    let hit = if backward { find.previous(sel.start) } else { find.next(&(sel.end..sel.end)) }?;
    Some(find.chars(&hit))
}

/// Replaces the match at the selection, if the selection is one, and selects the next match
/// (`replaceNext`). Returns whether it replaced.
pub fn replace_next(ed: &mut Editor, query: &Query, replacement: &str, now: f64) -> bool {
    let sel = ed.selection().range();
    let Some(find) = Find::new(ed.rope(), query) else { return false };
    let Some(hit) = find.next(&(sel.start..sel.start)) else { return false };
    let at = find.chars(&hit);
    let replaces = hit.precise && at == sel;
    let next = if replaces || !hit.precise { find.next(&at).map(|hit| find.chars(&hit)) } else { Some(at.clone()) };
    let changes = if replaces { vec![(at, find.replacement(&hit, replacement))] } else { Vec::new() };
    let sel = next.map_or(ed.selection(), |next| Selection { anchor: next.start, head: next.end });
    let sel = map_selection(&changes, sel, false);
    if replaces {
        ed.commit(&changes, sel, false, now);
    } else {
        ed.apply(Command::Select(sel), now);
    }
    replaces
}

/// Replaces every match (not only the first [`MATCH_LIMIT`]) as one undo step. Returns how
/// many it replaced.
pub fn replace_all(ed: &mut Editor, query: &Query, replacement: &str, now: f64) -> usize {
    let Some(find) = Find::new(ed.rope(), query) else { return 0 };
    let changes: Vec<_> = find.cursor(0, None).filter(|hit| hit.precise).map(|hit| (find.chars(&hit), find.replacement(&hit, replacement))).collect();
    let sel = map_selection(&changes, ed.selection(), false);
    ed.commit(&changes, sel, false, now);
    changes.len()
}

/// The offset a go-to-line entry names, or None when it names none. The grammar is
/// CodeMirror's `gotoLine` (`12`, `+5`, `-5`, `50%`, `12:4`), with columns from 1
/// (`resolveGoToLine`).
#[must_use]
pub fn go_to_line(ed: &Editor, input: &str) -> Option<usize> {
    let input = input.trim();
    let (sign, rest) = match input.chars().next() {
        Some(c @ ('+' | '-')) => (Some(c), &input[1..]),
        _ => (None, input),
    };
    let (rest, percent) = match rest.strip_suffix('%') {
        Some(r) => (r, true),
        None => (rest, false),
    };
    let (line_text, column_text) = match rest.split_once(':') {
        Some((l, c)) => (l, Some(c)),
        None => (rest, None),
    };
    let digits = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
    if !(line_text.is_empty() || digits(line_text)) || column_text.is_some_and(|c| !digits(c)) {
        return None;
    }
    if line_text.is_empty() && column_text.is_none() {
        return None;
    }
    let lines = ed.len_lines() as f64;
    let current = ed.line_col().0 as f64;
    let mut line = if line_text.is_empty() { current } else { line_text.parse::<f64>().ok()? };
    if !line_text.is_empty() && percent {
        let fraction = line / 100.0;
        line = match sign {
            Some(s) => (lines * (fraction * if s == '-' { -1.0 } else { 1.0 } + current / lines)).round(),
            None => (lines * fraction).round(),
        };
    } else if !line_text.is_empty() && let Some(s) = sign {
        line = if s == '-' { current - line } else { current + line };
    }
    let line = line.clamp(1.0, lines) as usize;
    let column = column_text.map_or(Some(1), |c| c.parse().ok())?;
    Some(ed.offset_of(line, column))
}
