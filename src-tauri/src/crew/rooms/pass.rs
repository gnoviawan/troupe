//! The word with which a member says that it has nothing to add. It is for the
//! host alone: no person ever reads it, also not while it is being written.
//!
//! AIs write it in many ways, so it is read with care for that: in capitals,
//! with spaces in it, in quotes, brackets or backticks, as `&lt;pass/&gt;`, or in a
//! block of code.

/// What a member that passes answers with, and nothing else.
pub const WORD: &str = "<pass/>";

/// The same word as some AIs write it, when it stands alone on its line.
const ALONE: [&str; 4] = [WORD, "<pass>", "</pass>", "<pass></pass>"];

/// What may stand around the word and says nothing by itself.
const AROUND: &[char] = &['`', '*', '_', '"', '\'', '.', '\\', '(', ')', '[', ']'];
/// How the word begins and ends in an answer that was made ready for a web page.
const ESCAPED: [&str; 2] = ["&lt;", "&gt;"];

/// A reply, read for the word.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Reply {
    /// It is the word, or has it alone on its first or last line.
    pub(super) is_pass: bool,
    /// What a person may read of it: all but the word.
    pub(super) text: Option<String>,
}

pub(super) fn read(reply: &str) -> Reply {
    let whole = without_its_blocks(reply);
    let mut lines = whole.iter().filter(|line| !line.trim().is_empty());
    let first = lines.next().is_some_and(|line| is_word(line));
    let last = lines.next_back().is_some_and(|line| is_word(line));
    if !first && !last && find(reply).is_none() {
        return Reply {
            is_pass: false,
            text: Some(reply.to_string()).filter(|text| !text.trim().is_empty()),
        };
    }
    let mut kept = Vec::new();
    for line in whole.iter().filter(|line| !is_word(line)) {
        kept.push(without(line));
    }
    let text = kept.join("\n").trim().to_string();
    let says_nothing = says_nothing(&text);
    Reply {
        is_pass: first || last || says_nothing,
        text: (!says_nothing).then_some(text),
    }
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
fn is_fence(line: &str) -> bool {
    let info = line.trim_start().strip_prefix("```");
    info.is_some_and(|info| !info.trim_start_matches('`').contains('`'))
}

/// Whether `text` has only marks and lines that open or close a block of code.
fn says_nothing(text: &str) -> bool {
    let is_mark = |c: char| {
        // The dashes, quotes and dots that are not ASCII.
        let is_other = matches!(c, '\u{2010}'..='\u{205E}' | '\u{3000}'..='\u{301F}' | '«' | '»');
        c.is_whitespace() || c.is_ascii_punctuation() || is_other
    };
    let mut lines = text.lines().filter(|line| !is_fence(line));
    lines.all(|line| line.chars().all(is_mark))
}

/// What a person may read of `reply`, when the member could not pass with it.
pub(super) fn without_word(reply: Option<String>) -> Option<String> {
    reply.and_then(|reply| read(&reply).text)
}

/// How much of `text`, which is still being written, a person may read: all
/// before the word, and before what can still become it. A line that opens a block
/// of code waits for what is in the block.
pub(super) fn may_show(text: &str) -> usize {
    let held = begins(text).find(|at| {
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
    let end = held.map_or(text.len(), |at| text[..at].trim_end_matches(AROUND).len());
    let shown = text[..end].trim_end();
    let line = shown.rfind('\n').map_or(0, |end| end + 1);
    let fences = shown.lines().filter(|line| is_fence(line)).count();
    if is_fence(&shown[line..]) && fences % 2 == 1 {
        return line;
    }
    end
}

/// Whether `text`, which is still being written, has nothing yet that a person
/// may read.
pub(super) fn shows_nothing(text: &str) -> bool {
    says_nothing(&text[..may_show(text)])
}

/// Where the word could begin in `text`.
fn begins(text: &str) -> impl Iterator<Item = usize> + '_ {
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

fn word_at(text: &str) -> At {
    let [open, close] = ESCAPED;
    let begin = match text.strip_prefix(open) {
        Some(_) => open.len(),
        None if text.starts_with('<') => 1,
        None if open.starts_with(text) => return At::MayBecome,
        None => return At::Other,
    };
    let begin = text.len() - text[begin..].trim_start_matches([' ', '\t']).len();
    let mut rest = text[begin..].char_indices().map(|(at, c)| (begin + at, c));
    for letter in "pass".chars() {
        match rest.next() {
            None => return At::MayBecome,
            Some((_, c)) if c.eq_ignore_ascii_case(&letter) => {}
            Some(_) => return At::Other,
        }
    }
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
