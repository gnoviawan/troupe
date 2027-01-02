//! The word with which a member says that it has nothing to add to a group's message. No person ever
//! reads it, also not while it is being written. The app and the host read it in the same way.
//!
//! AIs write it in many ways, so it is read with care for that: in capitals,
//! with spaces in it, in quotes, brackets or backticks, as `&lt;pass/&gt;`, or in a
//! block of code.
//!
//! The sign of a [`reaction`](crate::reaction) is read here too: alone it is a pass as well, and
//! nobody reads it either.

use crate::reaction;

/// What a member that passes answers with, and nothing else.
pub const WORD: &str = "<pass/>";

/// The same word as some AIs write it, when it stands alone on its line.
const ALONE: [&str; 4] = [WORD, "<pass>", "</pass>", "<pass></pass>"];

/// What may stand around the word and says nothing by itself.
pub(crate) const AROUND: &[char] = &['`', '*', '_', '"', '\'', '.', '\\', '(', ')', '[', ']'];
/// How the word begins and ends in an answer that was made ready for a web page.
const ESCAPED: [&str; 2] = ["&lt;", "&gt;"];

/// A reply, read for the word.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Reply {
    /// It is the word, or has it alone on its first or last line, or is only a reaction.
    pub is_pass: bool,
    /// The emoji that the member put on the message it heard.
    pub reaction: Option<String>,
    /// What a person may read of it: all but the word and the sign of a reaction.
    pub text: Option<String>,
}

/// Reads a reply that is complete.
#[must_use]
pub fn read(reply: &str) -> Reply {
    let Some(taken) = reaction::take(reply, false) else {
        return read_word(reply);
    };
    let said = read_word(&taken.text);
    let text = said.text.map(|text| text.trim().to_string());
    let text = text.filter(|text| !says_nothing(text));
    Reply {
        is_pass: said.is_pass || text.is_none(),
        reaction: taken.emoji,
        text,
    }
}

/// [`read`] without a look for a reaction.
fn read_word(reply: &str) -> Reply {
    let as_it_is = || Reply {
        is_pass: false,
        reaction: None,
        text: Some(from_first_line(reply).to_string()).filter(|text| !text.trim().is_empty()),
    };
    if begins(reply).next().is_none() {
        return as_it_is();
    }
    let whole = without_its_blocks(reply);
    let mut lines = whole.iter().filter(|line| !line.trim().is_empty());
    let first = lines.next().is_some_and(|line| is_word(line));
    let last = lines.next_back().is_some_and(|line| is_word(line));
    if !first && !last && find(reply).is_none() {
        return as_it_is();
    }
    let mut kept = Vec::new();
    for line in whole.iter().filter(|line| !is_word(line)) {
        kept.push(without(line));
    }
    let text = kept.join("\n").trim().to_string();
    let says_nothing = says_nothing(&text);
    Reply {
        is_pass: first || last || says_nothing,
        reaction: None,
        text: (!says_nothing).then_some(text),
    }
}

/// `text` without the empty lines before it. An AI that used a tool or only reacted
/// before it goes on with a new paragraph.
fn from_first_line(text: &str) -> &str {
    text.trim_start_matches(['\n', '\r'])
}

/// The lines of `reply`, without the fences of a block of code that has only the
/// word in it.
fn without_its_blocks(reply: &str) -> Vec<&str> {
    let mut lines = Vec::new();
    // Where the block that is open begins, and whether the word is all it has.
    let mut open: Option<(usize, bool)> = None;
    for line in reply.lines() {
        match open {
            None if is_fence(line) => open = Some((lines.len(), false)),
            Some((begin, true)) if is_fence(line) => {
                lines.remove(begin);
                open = None;
                continue;
            }
            Some(_) if is_fence(line) => open = None,
            Some((begin, _)) => {
                let inside = lines[begin + 1..].iter().chain([&line]);
                let mut inside = inside.filter(|line| !line.trim().is_empty());
                open = Some((begin, inside.all(|line| is_word(line))));
            }
            None => {}
        }
        lines.push(line);
    }
    lines
}

/// Whether `line` opens or closes a block of code.
pub(crate) fn is_fence(line: &str) -> bool {
    let info = line.trim_start().strip_prefix("```");
    info.is_some_and(|info| !info.trim_start_matches('`').contains('`'))
}

/// Whether `text` has only marks and lines that open or close a block of code.
pub(crate) fn says_nothing(text: &str) -> bool {
    let is_mark = |c: char| {
        // The dashes, quotes and dots that are not ASCII.
        let is_other = matches!(c, '\u{2010}'..='\u{205E}' | '\u{3000}'..='\u{301F}' | '«' | '»');
        c.is_whitespace() || c.is_ascii_punctuation() || is_other
    };
    let mut lines = text.lines().filter(|line| !is_fence(line));
    lines.all(|line| line.chars().all(is_mark))
}

/// What a person may know of a reply that is still being written.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SoFar {
    /// Known as soon as its sign is whole.
    pub reaction: Option<String>,
    /// All but the word and the sign of a reaction, and nothing that can still become one of them.
    /// It only grows with the reply.
    pub text: String,
}

/// Reads `text`, which is still being written.
#[must_use]
pub fn so_far(text: &str) -> SoFar {
    let taken = reaction::take(text, true);
    let (reaction, mut text) = match taken {
        Some(taken) => (taken.emoji, taken.text),
        None => (None, from_first_line(text).to_string()),
    };
    text.truncate(before(&text, word_in(&text)));
    if says_nothing(&text) {
        text.clear();
    }
    SoFar { reaction, text }
}

/// How much of `text`, which is still being written, a person may read: all
/// before the word, and before what can still become it. A line that opens a block
/// of code waits for what is in the block. It ends before the sign of a reaction too; what comes after
/// that is in [`so_far`].
#[must_use]
pub fn may_show(text: &str) -> usize {
    let sign = reaction::take(text, true).map(|taken| taken.at);
    before(text, word_in(text).into_iter().chain(sign).min())
}

/// Where the word stands in `text`, which is still being written, or can still come.
fn word_in(text: &str) -> Option<usize> {
    begins(text).find(|at| {
        let line = text[..*at].rfind('\n').map_or(0, |end| end + 1);
        let begins_line = text[line..*at]
            .chars()
            .all(|c| c.is_whitespace() || AROUND.contains(&c));
        match word_at(&text[*at..]) {
            At::Word(_) | At::MayBecome => true,
            At::Open => begins_line,
            At::Other => false,
        }
    })
}

/// How much of `text` shows when what stands at `held` does not.
fn before(text: &str, held: Option<usize>) -> usize {
    let end = held.map_or(text.len(), |at| text[..at].trim_end_matches(AROUND).len());
    opens_block(&text[..end]).unwrap_or(end)
}

/// Where the last line of `text` begins, when it opens a block of code.
pub(crate) fn opens_block(text: &str) -> Option<usize> {
    let text = text.trim_end();
    let line = text.rfind('\n').map_or(0, |end| end + 1);
    let fences = text.lines().filter(|line| is_fence(line)).count();
    (is_fence(&text[line..]) && fences % 2 == 1).then_some(line)
}

/// Whether `text`, which is still being written, has nothing yet that a person
/// may read.
#[must_use]
pub fn shows_nothing(text: &str) -> bool {
    so_far(text).text.is_empty()
}

/// Where the word could begin in `text`.
pub(crate) fn begins(text: &str) -> impl Iterator<Item = usize> + '_ {
    let marks = text.match_indices(['<', '&']);
    marks.map(|(at, _)| at)
}

/// What begins with a `<`, or with `&lt;`.
enum At {
    /// The word, so many bytes long.
    Word(usize),
    /// `<pass>`, which is the word only where it stands alone.
    Open,
    /// The text ends before that is known.
    MayBecome,
    Other,
}

/// What follows the `<` of a word, in capitals or not.
pub(crate) enum Named {
    /// This one, which ends here.
    Ends(usize),
    /// The text ends before that is known.
    MayBecome,
    Other,
}

/// Whether `text` begins with `<` and then `name`.
pub(crate) fn named(text: &str, name: &str) -> Named {
    let [open, _] = ESCAPED;
    let begin = match text.strip_prefix(open) {
        Some(_) => open.len(),
        None if text.starts_with('<') => 1,
        None if open.starts_with(text) => return Named::MayBecome,
        None => return Named::Other,
    };
    let begin = text.len() - text[begin..].trim_start_matches([' ', '\t']).len();
    let mut rest = text[begin..].chars();
    for letter in name.chars() {
        match rest.next() {
            None => return Named::MayBecome,
            Some(c) if c.eq_ignore_ascii_case(&letter) => {}
            Some(_) => return Named::Other,
        }
    }
    Named::Ends(begin + name.len())
}

/// Where the `>` at the start of `text` ends.
pub(crate) fn closes(text: &str) -> Option<usize> {
    let [_, close] = ESCAPED;
    [">", close]
        .into_iter()
        .find(|end| text.starts_with(*end))
        .map(str::len)
}

fn word_at(text: &str) -> At {
    let [_, close] = ESCAPED;
    let begin = match named(text, "pass") {
        Named::Ends(at) => at,
        Named::MayBecome => return At::MayBecome,
        Named::Other => return At::Other,
    };
    let rest = text[begin..].char_indices().map(|(at, c)| (begin + at, c));
    let mut is_closed = false;
    for (at, c) in rest {
        let (c, end) = match &text[at..] {
            tail if tail.starts_with(close) => ('>', at + close.len()),
            tail if close.starts_with(tail) => return At::MayBecome,
            _ => (c, at + c.len_utf8()),
        };
        match c {
            ' ' | '\t' if !is_closed => {}
            '/' if !is_closed => is_closed = true,
            '>' if is_closed => return At::Word(end),
            '>' => return At::Open,
            _ => return At::Other,
        }
    }
    At::MayBecome
}

/// Where the word first stands in `text`.
fn find(text: &str) -> Option<(usize, usize)> {
    begins(text).find_map(|at| {
        let At::Word(len) = word_at(&text[at..]) else {
            return None;
        };
        Some((at, at + len))
    })
}

/// `line` without the word, and without the backticks and brackets of it.
fn without(line: &str) -> String {
    let mut line = line.to_string();
    while let Some((from, to)) = find(&line) {
        let mut before = line[..from].trim_end_matches(['`', '\\']);
        let mut after = line[to..].trim_start_matches('`');
        for (open, close) in [('(', ')'), ('[', ']')] {
            let inside = before.strip_suffix(open).zip(after.strip_prefix(close));
            (before, after) = inside.unwrap_or((before, after));
        }
        line = format!("{before}{after}");
    }
    line.trim_end().to_string()
}

fn is_word(line: &str) -> bool {
    let [open, close] = ESCAPED;
    let line: String = line
        .replace(open, "<")
        .replace(close, ">")
        .chars()
        .filter(|c| !c.is_whitespace() && !AROUND.contains(c))
        .collect();
    ALONE.iter().any(|word| line.eq_ignore_ascii_case(word))
}

#[cfg(test)]
#[path = "pass_tests.rs"]
mod tests;
