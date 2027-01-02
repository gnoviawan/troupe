//! The sign with which a member puts one emoji on the message it heard. No person ever reads it, also
//! not while it is being written: [`pass`](crate::pass) takes it out of every reply it reads.
//!
//! It counts at the start of a reply and at its end, where an AI writes it by mistake, and only with
//! one emoji ([`emoji::one`]) in it. Anywhere else, and with anything else in it, it is only left out.
//! Like the word to pass it is read in every form that an AI gives it: in capitals, with spaces in it,
//! in backticks, as `&lt;react 👍/&gt;`, in a block of code, as `<react>👍</react>` or
//! `<react emoji="👍"/>`.

use crate::emoji;
use crate::pass::{AROUND, Named, begins, closes, is_fence, named, opens_block, says_nothing};

/// How a member writes it, with the emoji of its choice.
pub const SIGN: &str = "<react 👍/>";

/// How much may stand in a sign, in bytes. What goes on for longer is none.
const MOST_INSIDE: usize = 160;

/// The marks that may stand around a sign, and how they end.
const PAIRS: [(char, char); 7] = [
    ('`', '`'),
    ('*', '*'),
    ('_', '_'),
    ('"', '"'),
    ('\'', '\''),
    ('(', ')'),
    ('[', ']'),
];

/// A reply without the signs in it.
pub(crate) struct Taken {
    pub(crate) emoji: Option<String>,
    pub(crate) text: String,
}

/// Takes the signs out of `reply`. `None` when it has none. While more of it comes (`is_open`) the text
/// ends where a sign may begin, and what stands around one is not known yet.
pub(crate) fn take(reply: &str, is_open: bool) -> Option<Taken> {
    let mut text = String::new();
    let mut first = None;
    // The emoji that count when nothing is said after them, with where they stood.
    let mut at_end: Vec<(usize, String)> = Vec::new();
    let mut rest = reply;
    let mut has_sign = false;
    while let Some((before, sign)) = next_sign(rest, is_open) {
        has_sign = true;
        text.push_str(&rest[..before]);
        let Sign::Whole { len, emoji } = sign else {
            hold(&mut text);
            return Some(Taken { emoji: first, text });
        };
        let is_start = says_nothing(&text);
        let after = close_gap(&mut text, &rest[before + len..], is_open);
        for (at, _) in &mut at_end {
            *at = text.len().min(*at);
        }
        if let Some(emoji) = emoji {
            if is_start {
                first.get_or_insert(emoji);
            } else {
                at_end.push((text.len(), emoji));
            }
        }
        let Some(after) = after else {
            hold(&mut text);
            return Some(Taken { emoji: first, text });
        };
        rest = after;
    }
    if !has_sign {
        return None;
    }
    text.push_str(rest);
    let is_last = |(at, _): &(usize, String)| !is_open && says_nothing(&text[*at..]);
    let last = at_end.into_iter().find(is_last).map(|(_, emoji)| emoji);
    Some(Taken {
        emoji: first.or(last),
        text,
    })
}

/// Whether a sign begins where `text` does, or can still begin there.
pub(crate) fn may_begin(text: &str) -> bool {
    sign_at(text, true).is_some()
}

enum Sign {
    /// So many bytes long, and what counts of it.
    Whole { len: usize, emoji: Option<String> },
    /// The text ends before that is known.
    MayBecome,
}

/// The next sign in `text`, with where it begins.
fn next_sign(text: &str, is_open: bool) -> Option<(usize, Sign)> {
    begins(text).find_map(|at| Some((at, sign_at(&text[at..], is_open)?)))
}

fn sign_at(text: &str, is_open: bool) -> Option<Sign> {
    let begin = match named(text, "react") {
        Named::Ends(at) => at,
        Named::MayBecome => return is_open.then_some(Sign::MayBecome),
        // Left over from `<react 👍></react>`.
        Named::Other => return end_at(text, is_open),
    };
    let inside = &text[begin..];
    match inside.chars().next() {
        None if is_open => return Some(Sign::MayBecome),
        // The name of something else, such as `<React.Fragment>`.
        Some(c) if c.is_alphanumeric() || matches!(c, '-' | '_' | '.') => return None,
        _ => {}
    }
    let end = inside
        .char_indices()
        .take_while(|(at, _)| *at < MOST_INSIDE)
        .find_map(|(at, _)| Some((at, closes(&inside[at..])?)));
    let Some((end, close)) = end else {
        if is_open && inside.len() < MOST_INSIDE {
            return Some(Sign::MayBecome);
        }
        // It never ends. The words after it are for the person.
        let word = inside.split_whitespace().next().unwrap_or_default();
        let is_part = emoji::one(value(word)).is_some();
        let word = if is_part {
            inside.find(word).unwrap_or(0) + word.len()
        } else {
            0
        };
        return Some(Sign::Whole {
            len: begin + word,
            emoji: None,
        });
    };
    let len = begin + end + close;
    let inside = &inside[..end];
    if !inside.trim().is_empty() {
        return Some(Sign::Whole {
            len,
            emoji: emoji::one(value(inside)),
        });
    }
    // `<react>`, with the emoji between it and its end.
    let after = &text[len..];
    let mut ends = begins(after).take_while(|at| *at < MOST_INSIDE);
    let end = ends.find_map(|at| Some((at, end_at(&after[at..], is_open)?)));
    Some(match end {
        Some((at, Sign::Whole { len: end, .. })) => Sign::Whole {
            len: len + at + end,
            emoji: emoji::one(value(&after[..at])),
        },
        Some((_, Sign::MayBecome)) => Sign::MayBecome,
        None if is_open && after.len() < MOST_INSIDE => Sign::MayBecome,
        None => Sign::Whole { len, emoji: None },
    })
}

/// `</react>` at the start of `text`.
fn end_at(text: &str, is_open: bool) -> Option<Sign> {
    let begin = match named(text, "/react") {
        Named::Ends(at) => at,
        Named::MayBecome => return is_open.then_some(Sign::MayBecome),
        Named::Other => return None,
    };
    let rest = text[begin..].trim_start_matches([' ', '\t']);
    let begin = text.len() - rest.len();
    match closes(rest) {
        Some(close) => Some(Sign::Whole {
            len: begin + close,
            emoji: None,
        }),
        None if is_open && "&gt;".starts_with(rest) => Some(Sign::MayBecome),
        None if rest.is_empty() => Some(Sign::Whole {
            len: begin,
            emoji: None,
        }),
        None => None,
    }
}

/// What a sign has in it, without a name before it, as in `emoji="👍"`, and without quotes.
fn value(inside: &str) -> &str {
    let is_name = |name: &str| name.trim().chars().all(|c| c.is_ascii_alphabetic());
    let named = inside
        .split_once(['=', ':'])
        .filter(|(name, _)| is_name(name));
    let value = named.map_or(inside, |(_, value)| value);
    let is_around = |c: char| {
        c.is_whitespace() || AROUND.contains(&c) || matches!(c, '/' | '\u{201C}' | '\u{201D}')
    };
    let value = value.trim_matches(is_around);
    value
        .trim_start_matches("&quot;")
        .trim_end_matches("&quot;")
}

/// Leaves out of `text`, which ends where a sign stood, and of what comes `after` it all that was
/// there for the sign: marks around it, a block of code with nothing else in it, the space. Answers
/// what is left of `after`, or `None` when that is not known yet.
fn close_gap<'a>(text: &mut String, mut after: &'a str, is_open: bool) -> Option<&'a str> {
    loop {
        let end = text.trim_end_matches('\\').len();
        text.truncate(end);
        let pair = PAIRS.iter().find(|(open, _)| text.ends_with(*open));
        let Some((_, close)) = pair else {
            break;
        };
        match after.strip_prefix(*close) {
            Some(rest) => after = rest,
            None if after.is_empty() && is_open => return None,
            None => break,
        }
        text.pop();
    }
    if let Some(block) = opens_block(text) {
        let next = after.trim_start();
        let line = next.lines().next().unwrap_or_default();
        if line.len() >= 3 && is_fence(line) {
            text.truncate(block);
            after = &next[line.len()..];
        } else if is_open && "```".starts_with(line) {
            return None;
        } else if next.is_empty() {
            text.truncate(block);
        }
    }
    if text.trim().is_empty() {
        text.clear();
    }
    Some(if text.is_empty() || text.ends_with('\n') {
        after.trim_start()
    } else if text.ends_with(char::is_whitespace) {
        after.trim_start_matches([' ', '\t'])
    } else {
        after
    })
}

/// Leaves out of `text` what may stand there for a sign that is not whole yet.
fn hold(text: &mut String) {
    let end = text.trim_end_matches(AROUND).len();
    let end = opens_block(&text[..end]).unwrap_or(end);
    text.truncate(end);
}

#[cfg(test)]
#[path = "reaction_tests.rs"]
mod tests;
