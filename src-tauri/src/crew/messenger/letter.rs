//! The words of messages as a teammate gets them: what the person typed as it
//! is, and what somebody else wrote with `> ` before each line. Such a line
//! proves nothing the person said (`crate::crew::skills::words::own_words`).

use super::{Forwarded, What, Written};
use crate::crew::skills::own_words;
use crate::crew::turns::escape_troupe_tags;

/// Of a name somebody gave themselves, in characters.
const MAX_NAME: usize = 64;

/// Several messages as one turn, a paragraph each.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(super) struct Letter {
    pub text: String,
    /// Only what the person typed.
    pub said: String,
}

impl Letter {
    pub(super) fn of<'a>(messages: impl Iterator<Item = &'a Written>) -> Self {
        let (mut all, mut typed) = (Vec::new(), Vec::new());
        for message in messages {
            all.extend(paragraphs(message));
            typed.extend(typed_in(message));
        }
        Self {
            text: all.join("\n\n"),
            said: own_words(&typed.join("\n\n")),
        }
    }
}

/// The message in `what`. One that was changed is one as well: it is kept as
/// such only when nobody got the first version.
pub(super) fn message(what: &What) -> Option<&Written> {
    match what {
        What::Message(written) | What::Changed(written) => Some(written),
        _ => None,
    }
}

/// What the person typed in `message`, if anything.
pub(super) fn typed_in(message: &Written) -> Option<&str> {
    let is_theirs = message.forwarded.is_none();
    Some(message.text.trim()).filter(|text| is_theirs && !text.is_empty())
}

/// Each on its own: a line right behind a quoted one would count to it.
fn paragraphs(message: &Written) -> Vec<String> {
    let mut all = Vec::new();
    if let Some(quoted) = &message.quoted {
        all.extend(quote(quoted));
    }
    if let Some(Forwarded { from }) = &message.forwarded {
        let from = from.as_ref().map(|name| one_line(name));
        let from = from.filter(|name| !name.is_empty());
        let mut lines = vec![match from {
            Some(name) => format!("> Forwarded from {name}:"),
            None => "> Forwarded:".to_string(),
        }];
        lines.extend(quote(&message.text));
        all.push(lines.join("\n"));
    }
    all.extend(typed_in(message).map(str::to_string));
    all
}

/// `text` of somebody else with `> ` before each line. Whatever a teammate or a
/// screen may take for the end of a line is one, so nothing gets out of the
/// quote.
fn quote(text: &str) -> Option<String> {
    let text = text.trim().replace("\r\n", "\n");
    if text.is_empty() {
        return None;
    }
    let lines = text.split(is_line_end).map(|line| format!("> {line}"));
    Some(escape_troupe_tags(&lines.collect::<Vec<_>>().join("\n")))
}

const fn is_line_end(c: char) -> bool {
    matches!(
        c,
        '\n' | '\r' | '\u{b}' | '\u{c}' | '\u{85}' | '\u{2028}' | '\u{2029}'
    )
}

fn one_line(name: &str) -> String {
    let words = name.split(|c: char| c.is_whitespace() || c.is_control() || is_line_end(c));
    let words: Vec<&str> = words.filter(|word| !word.is_empty()).collect();
    let short: String = words.join(" ").chars().take(MAX_NAME).collect();
    escape_troupe_tags(&short)
}

#[cfg(test)]
#[path = "letter_tests.rs"]
mod tests;
