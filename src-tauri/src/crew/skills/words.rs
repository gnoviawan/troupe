//! The words of a message that the user typed: without what an app put around
//! them, without the name of what the user only picked, and without the lines
//! the user quotes. Where something was cut stands [`CUT`], so that no words
//! come together over the gap.

use agent_client_protocol::v1::schema::{ContentBlock, TextContent};
use troupe_crew_words::first_words::is_unseen;
use troupe_crew_words::sent_by_app::is_sent_by_app;
use troupe_protocol::ws::{WrittenBy, WRITTEN_BY};

use crate::crew::check::CHECK_OPENS;
use crate::crew::follow_up::EDIT_OPENS;

/// Stands where something was cut. It is part of no word.
pub(super) const CUT: char = '\u{fffc}';
/// How a message begins that the host wrote. The last two stand in the talk as
/// the user's own, so an app offers to send them again, and they name the
/// addresses and amounts of a member.
const BY_HOST: [&str; 4] = ["<troupe-", "<termul-", CHECK_OPENS, EDIT_OPENS];
/// A chat, a note or a canvas in a message: how it begins, and what stands
/// behind its name.
const LABELS: [(&str, &str); 3] = [
    ("(conversation: ", " [termul-chat:"),
    ("(note: ", " [troupe-note:"),
    ("(canvas: ", " [troupe-canvas:"),
];
const SKILLS: &str = "# Agent Skills\n\n";

/// The words that the user sent with one message, apart by who wrote them.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SentWords {
    /// What [`typed`] says: only these show what the user wants.
    pub typed: String,
    /// What [`pressed`] says.
    pub pressed: String,
}

impl SentWords {
    #[must_use]
    pub fn of(content: &[ContentBlock]) -> Self {
        Self {
            typed: typed(content),
            pressed: pressed(content),
        }
    }

    #[must_use]
    pub fn typed(typed: String) -> Self {
        Self {
            typed,
            ..Self::default()
        }
    }

    #[must_use]
    pub fn pressed(pressed: String) -> Self {
        Self {
            pressed,
            ..Self::default()
        }
    }
}

/// What the blocks of one message say in the user's own words. A block that says
/// who else wrote it has none: the user pressed a button in a card of an AI.
#[must_use]
pub fn typed(content: &[ContentBlock]) -> String {
    words_of(content, false)
}

/// What they say in words that somebody else wrote and the user sent, such as
/// those of a button in a card of an AI.
#[must_use]
pub fn pressed(content: &[ContentBlock]) -> String {
    words_of(content, true)
}

fn words_of(content: &[ContentBlock], by_another: bool) -> String {
    let picked: Vec<&str> = content
        .iter()
        .filter_map(|block| match block {
            ContentBlock::ResourceLink(file) => Some(file.name.as_str()),
            _ => None,
        })
        .collect();
    let texts = content.iter().filter_map(|block| match block {
        ContentBlock::Text(text) if is_written_by_another(text) == by_another => {
            Some(own_words(&without_names(&text.text, &picked)))
        }
        ContentBlock::Text(_) => Some(String::new()),
        _ => None,
    });
    texts.collect::<Vec<_>>().join(&format!("\n{CUT}\n"))
}

fn is_written_by_another(text: &TextContent) -> bool {
    let meta = text.meta.as_ref();
    meta.is_some_and(|meta| meta.contains_key(WRITTEN_BY))
}

pub(super) fn mark_written_by_ai(text: &mut TextContent) {
    let meta = text.meta.get_or_insert_with(Default::default);
    meta.entry(WRITTEN_BY)
        .or_insert_with(|| serde_json::json!(WrittenBy::Ai));
}

/// [`typed`] of one text.
#[must_use]
pub fn own_words(text: &str) -> String {
    let start = text.trim_start();
    if is_sent_by_app(text) || BY_HOST.iter().any(|opening| start.starts_with(opening)) {
        return String::new();
    }
    let text = without_pills(&without_skills(text));
    // Before the labels: a sign of theirs in a quote would take the lines
    // between it and a real one along, and with them the sign of the quote.
    without_labels(&without_quotes(&text))
}

fn without_quotes(text: &str) -> String {
    let cut = CUT.to_string();
    let own = |line| if is_quoted(line) { cut.as_str() } else { line };
    text.lines().map(own).collect::<Vec<_>>().join("\n")
}

/// A sign that nobody sees before the `>` hides no quote, and neither does one
/// that an app writes for itself.
fn is_quoted(line: &str) -> bool {
    let is_passed_over = |c: char| {
        c.is_whitespace()
            || is_unseen(c)
            || matches!(c, '\u{200c}' | '\u{200d}' | '\u{e000}'..='\u{f8ff}')
    };
    line.trim_start_matches(is_passed_over).starts_with('>')
}

/// Whether there is a word in `text`, and not only what [`typed`] left there.
pub(super) fn says_something(text: &str) -> bool {
    text.contains(char::is_alphanumeric)
}

/// `text` without each "(name)" of `names`.
fn without_names(text: &str, names: &[&str]) -> String {
    let cut = CUT.to_string();
    names.iter().fold(text.to_string(), |text, name| {
        text.replace(&format!("({name})"), &cut)
    })
}

/// `text` without the list of the skills that were picked for it, which a
/// command may stand before, and without their names.
fn without_skills(text: &str) -> String {
    let start = text.trim_start();
    let list = match start.split_once(' ') {
        Some((command, list)) if command.starts_with('/') => list,
        _ => start,
    };
    let Some(list) = list.strip_prefix(SKILLS) else {
        return text.to_string();
    };
    let (list, own) = list.split_once("\n---\n").unwrap_or((list, ""));
    let names = list.lines().filter_map(|line| line.split_once(": "));
    let names: Vec<&str> = names.map(|(name, _)| name).collect();
    without_names(own, &names)
}

/// `text` without what the app writes between two private characters, such as a
/// file or a chosen piece of a chat. The first of each two has an even number.
fn without_pills(text: &str) -> String {
    let mut own = String::with_capacity(text.len());
    let mut last: Option<char> = None;
    for c in text.chars() {
        if last.is_some() {
            last = last.filter(|last| *last != c);
        } else if matches!(c, '\u{e000}'..='\u{e01f}') {
            own.push(CUT);
            let c = u32::from(c);
            last = char::from_u32(c + 1).filter(|_| c % 2 == 0);
        } else {
            own.push(c);
        }
    }
    own
}

fn without_labels(text: &str) -> String {
    let mut text = text.to_string();
    for (opening, tag) in LABELS {
        let mut parts = text.split(opening);
        let mut own = parts.next().unwrap_or_default().to_string();
        for part in parts {
            // The last tag is its own: one before it is part of the name.
            match part.rfind(tag) {
                Some(at) => {
                    let end = part[at..].find("])").map(|end| at + end + 2);
                    own.push(CUT);
                    own.push_str(&part[end.unwrap_or(part.len())..]);
                }
                None => {
                    own.push_str(opening);
                    own.push_str(part);
                }
            }
        }
        text = own;
    }
    text
}

#[cfg(test)]
#[path = "words_tests.rs"]
mod tests;
