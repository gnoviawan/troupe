//! The two cursors of `@codemirror/search`: a string matches by its normal form (NFKD), so an
//! accented letter is found however it is written, and a regular expression is JavaScript's.
//! Offsets are bytes of the text.

use std::ops::Range;

use regress::{Flags, Regex};
use ropey::Rope;
use unicode_normalization::UnicodeNormalization;

use crate::find::Query;
use crate::motion::{Group, group, step};

pub(crate) struct Hit {
    pub range: Range<usize>,
    /// The groups of a regular expression, the whole match first.
    pub groups: Vec<Option<Range<usize>>>,
    /// Not so when the match starts or ends inside a character, as `f` in `ﬁ`: it isn't replaced.
    pub precise: bool,
}

/// A query ready to run.
pub(crate) enum Pattern {
    /// The characters to find, in the form that [`folded`] gives the text's.
    Text { chars: Vec<char>, case_sensitive: bool },
    Regex(Regex),
}

fn folded(c: char, case_sensitive: bool) -> impl Iterator<Item = char> {
    std::iter::once(c).nfkd().flat_map(move |c| {
        let lower = (!case_sensitive).then(|| c.to_lowercase());
        let same = case_sensitive.then_some(c);
        lower.into_iter().flatten().chain(same)
    })
}

/// `\n`, `\r`, `\t` and `\\` as what they stand for.
pub(crate) fn unquote(text: &str) -> String {
    let mut out = String::new();
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        let quoted = match (c, chars.peek()) {
            ('\\', Some('n')) => '\n',
            ('\\', Some('r')) => '\r',
            ('\\', Some('t')) => '\t',
            ('\\', Some('\\')) => '\\',
            _ => {
                out.push(c);
                continue;
            }
        };
        chars.next();
        out.push(quoted);
    }
    out
}

impl Pattern {
    /// None when the query is empty or no regular expression.
    pub fn new(query: &Query) -> Option<Self> {
        if query.text.is_empty() {
            return None;
        }
        if !query.regex {
            let chars = unquote(&query.text).chars().flat_map(|c| folded(c, query.case_sensitive)).collect();
            return Some(Self::Text { chars, case_sensitive: query.case_sensitive });
        }
        let flags = Flags { icase: !query.case_sensitive, multiline: true, unicode: true, ..Flags::default() };
        Regex::with_flags(&query.text, flags).ok().map(Self::Regex)
    }
}

/// The matches in `from..to` of a text, one after the other.
pub(crate) struct Cursor<'a> {
    pattern: &'a Pattern,
    text: &'a str,
    /// The text and what its words have besides letters, when only whole words are wanted.
    whole_word: Option<(&'a Rope, &'static str)>,
    /// Matches of a string can overlap.
    overlap: bool,
    at: usize,
    /// The end of the last match, which an empty one can't follow at once.
    last: Option<usize>,
    /// Beginnings of a string's match: where, how many characters, and if precise.
    begun: Vec<(usize, usize, bool)>,
}

impl<'a> Cursor<'a> {
    /// `rope` has the same text, of which `text` can leave out the end.
    pub fn new(pattern: &'a Pattern, query: &Query, rope: &'a Rope, text: &'a str, from: usize) -> Self {
        Self { pattern, text, whole_word: query.whole_word.then_some((rope, query.words)), overlap: false, at: from, last: None, begun: Vec::new() }
    }

    pub fn overlapping(self) -> Self {
        Self { overlap: true, ..self }
    }

    /// `stringWordTest` and `regexpWordTest`: neither end is in the middle of a word.
    fn is_wanted(&self, range: &Range<usize>, empty: bool) -> bool {
        let Some((rope, words)) = self.whole_word else { return true };
        let inside = |at: usize| {
            let at = rope.byte_to_char(at);
            let word = |other: usize| group(words, rope, at.min(other), at.max(other)) == Group::Word;
            word(step(rope, at, false)) && word(step(rope, at, true))
        };
        empty || !(inside(range.start) || inside(range.end))
    }

    fn next_text(&mut self, query: &[char], case_sensitive: bool) -> Option<Hit> {
        while let Some(c) = self.text[self.at..].chars().next() {
            let start = self.at;
            self.at += c.len_utf8();
            let mut forms = folded(c, case_sensitive).enumerate().peekable();
            while let Some((i, form)) = forms.next() {
                let (first, last) = (i == 0, forms.peek().is_none());
                self.begun.push((start, 0, first));
                let mut found = None;
                self.begun.retain_mut(|(from, count, precise)| {
                    if query.get(*count) != Some(&form) {
                        return false;
                    }
                    *count += 1;
                    if *count == query.len() {
                        found = Some(Hit { range: *from..self.at, groups: Vec::new(), precise: *precise && last });
                    }
                    *count < query.len()
                });
                if let Some(hit) = found.filter(|hit| self.is_wanted(&hit.range, false)) {
                    if !self.overlap {
                        self.begun.clear();
                    }
                    return Some(hit);
                }
            }
        }
        None
    }

    fn next_regex(&mut self, regex: &Regex) -> Option<Hit> {
        while self.at <= self.text.len() {
            let found = regex.find_from(self.text, self.at).next()?;
            let range = found.range();
            let empty = range.is_empty();
            // Past an empty match by one character.
            self.at = range.end + if empty { self.text[range.end..].chars().next().map_or(1, char::len_utf8) } else { 0 };
            if (empty && self.last == Some(range.end)) || !self.is_wanted(&range, empty) {
                continue;
            }
            self.last = Some(range.end);
            return Some(Hit { range, groups: found.groups().collect(), precise: true });
        }
        None
    }
}

impl Iterator for Cursor<'_> {
    type Item = Hit;

    fn next(&mut self) -> Option<Hit> {
        match self.pattern {
            Pattern::Text { chars, case_sensitive } => self.next_text(chars, *case_sensitive),
            Pattern::Regex(regex) => self.next_regex(regex),
        }
    }
}
