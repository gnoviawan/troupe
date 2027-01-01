//! The word with which a member says that it has nothing to add. It is for the
//! host alone: no person ever reads it, also not while it is being written.
//!
//! AIs write it in many ways, so it is read with care for that: in capitals,
//! with a space in it, in quotes or backticks, or in a block of code.

/// What a member that passes answers with, and nothing else.
pub const WORD: &str = "<pass/>";

/// The same word as some AIs write it, when it stands alone on its line.
const ALONE: [&str; 4] = [WORD, "<pass>", "</pass>", "<pass></pass>"];

/// What may stand around the word and says nothing by itself.
const AROUND: &[char] = &['`', '*', '_', '"', '\'', '.'];

/// A reply, read for the word.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Reply {
    /// It is the word, or has it alone on its first or last line.
    pub(super) is_pass: bool,
    /// What a person may read of it: all but the word.
    pub(super) text: Option<String>,
}

pub(super) fn read(reply: &str) -> Reply {
    let mut lines = reply.lines().filter(|line| !line.trim().is_empty());
    let first = lines.next().is_some_and(is_word);
    let last = lines.next_back().is_some_and(is_word);
    if !first && !last && find(reply).is_none() {
        return Reply {
            is_pass: false,
            text: Some(reply.to_string()).filter(|text| !text.trim().is_empty()),
        };
    }
    let mut kept = Vec::new();
    for line in reply.lines().filter(|line| !is_word(line)) {
        kept.push(without(line));
    }
    let text = kept.join("\n").trim().to_string();
    let says_nothing = text
        .chars()
        .all(|c| c.is_whitespace() || AROUND.contains(&c));
    Reply {
        is_pass: first || last || says_nothing,
        text: (!says_nothing).then_some(text),
    }
}

/// What a person may read of `reply`, when the member could not pass with it.
pub(super) fn without_word(reply: Option<String>) -> Option<String> {
    reply.and_then(|reply| read(&reply).text)
}

/// How much of `text`, which is still being written, a person may read: all
/// before the word, and before what can still become it.
pub(super) fn may_show(text: &str) -> usize {
    let held = text.match_indices('<').map(|(at, _)| at).find(|at| {
        let line = text[..*at].rfind('\n').map_or(0, |end| end + 1);
        let begins_line = text[line..*at]
            .chars()
            .all(|c| c.is_whitespace() || AROUND.contains(&c));
        match word_at(&text[*at..]) {
            At::Word(_) | At::MayBecome => true,
            At::Open => begins_line,
            At::Other => false,
        }
    });
    held.map_or(text.len(), |at| text[..at].trim_end_matches(AROUND).len())
}

/// Whether `text`, which is still being written, has nothing yet that a person
/// may read.
pub(super) fn shows_nothing(text: &str) -> bool {
    text[..may_show(text)].trim().is_empty()
}

/// What begins with a `<`.
enum At {
    /// The word, so many bytes long.
    Word(usize),
    /// `<pass>`, which is the word only where it stands alone.
    Open,
    /// The text ends before that is known.
    MayBecome,
    Other,
}

fn word_at(text: &str) -> At {
    let mut rest = text.char_indices().skip(1);
    for letter in "pass".chars() {
        match rest.next() {
            None => return At::MayBecome,
            Some((_, c)) if c.eq_ignore_ascii_case(&letter) => {}
            Some(_) => return At::Other,
        }
    }
    let mut is_closed = false;
    for (at, c) in rest {
        match c {
            ' ' | '\t' if !is_closed => {}
            '/' if !is_closed => is_closed = true,
            '>' if is_closed => return At::Word(at + 1),
            '>' => return At::Open,
            _ => return At::Other,
        }
    }
    At::MayBecome
}

/// Where the word first stands in `text`.
fn find(text: &str) -> Option<(usize, usize)> {
    text.match_indices('<').find_map(|(at, _)| {
        let At::Word(len) = word_at(&text[at..]) else {
            return None;
        };
        Some((at, at + len))
    })
}

/// `line` without the word, and without the backticks of it.
fn without(line: &str) -> String {
    let mut line = line.to_string();
    while let Some((from, to)) = find(&line) {
        let before = line[..from].trim_end_matches('`');
        let after = line[to..].trim_start_matches('`');
        line = format!("{before}{after}");
    }
    line.trim_end().to_string()
}

fn is_word(line: &str) -> bool {
    let line: String = line
        .chars()
        .filter(|c| !c.is_whitespace() && !AROUND.contains(c))
        .collect();
    ALONE.iter().any(|word| line.eq_ignore_ascii_case(word))
}

#[cfg(test)]
#[path = "pass_tests.rs"]
mod tests;
