//! Words in the box of a chat that an AI wrote: a card's message taken back out of the queue, one
//! that is edited or recalled, a suggestion that Tab put there. The person may change them before
//! they send them, and the message still says that an AI wrote it as long as something of it is
//! left. Without that the computer takes them for the person's own: it knows an address in them,
//! or begins a job.

use std::collections::HashSet;

use model::acp::types::Role;
use serde_json::{Value, json};
use troupe_protocol::ws::{is_written_by_another, mark_written_by_ai};
use ui::composer::{Send, field};

use crate::State;
use crate::composer::{Draft, Host};

/// A word that is not made of letters alone, such as an address, tells by itself when it is as long.
const TELLING: usize = 4;

/// Whether an AI wrote any of the text in `blocks`.
pub(crate) fn is_of_ai(blocks: &[Value]) -> bool {
    blocks.iter().any(is_written_by_another)
}

/// `send`, with the mark on each of its texts.
fn marked(send: Send) -> Send {
    let mark = |mut blocks: Vec<Value>| {
        blocks.iter_mut().filter(|block| block["type"] == "text").for_each(mark_written_by_ai);
        blocks
    };
    match send {
        Send::Text { text } => Send::Blocks { wire: mark(vec![json!({ "type": "text", "text": text })]), display: None },
        Send::Blocks { wire, display } => Send::Blocks { wire: mark(wire), display: display.map(mark) },
    }
}

/// The words of `text` in small letters, without the signs around them. In a script without spaces
/// each letter is one.
fn words(text: &str) -> Vec<String> {
    let mut words = Vec::new();
    for word in text.split_whitespace() {
        let word = word.trim_matches(|c: char| !c.is_alphanumeric()).to_lowercase();
        if word.contains(|c: char| c.is_alphabetic() && c >= '\u{e00}') {
            words.extend(word.chars().map(String::from));
        } else if !word.is_empty() {
            words.push(word);
        }
    }
    words
}

/// Whether something of `written` is left in `text`: two words in a row, an address or a number, or
/// all of it when it is one word.
pub(crate) fn is_left(written: &str, text: &str) -> bool {
    let (written, text) = (words(written), words(text));
    let tells = |word: &&String| word.chars().count() >= TELLING && !word.chars().all(char::is_alphabetic);
    let pairs: HashSet<&[String]> = text.windows(2).collect();
    let ones: HashSet<&String> = text.iter().collect();
    match written.as_slice() {
        [one] => ones.contains(one),
        written => written.windows(2).any(|pair| pairs.contains(pair)) || written.iter().filter(tells).any(|word| ones.contains(word)),
    }
}

impl Draft {
    /// Whether an AI wrote something of what is in the box.
    pub(crate) fn is_of_ai(&self) -> bool {
        !self.from_ai.is_empty() && {
            let text = field::doc_of(&self.edit).display_text();
            self.from_ai.iter().any(|written| is_left(written, &text))
        }
    }
}

impl State {
    /// `text` comes into the box of `host`: a message of its chat, to be sent once more. Says so
    /// when an AI wrote it.
    pub(crate) fn note_sent_before(&mut self, host: &Host, text: &str) {
        let Host::Chat(session) = host else { return };
        let sent = self.session.chat.acp.messages.get(session).into_iter().flatten();
        let is_it = sent.filter(|message| message.role == Role::User && is_of_ai(&message.blocks)).any(|message| {
            let whole: String = message.blocks.iter().filter(|block| block["type"] == "text").filter_map(|block| block["text"].as_str()).collect();
            whole == text || model::crew_via::split(&whole).1 == text
        });
        if is_it {
            self.draft_mut(host).from_ai.push(text.to_owned());
        }
    }

    /// `send` out of the box of `host`, which says when an AI wrote something of it.
    pub(crate) fn says_who_wrote(&self, host: &Host, send: Send) -> Send {
        if self.draft(host).is_some_and(Draft::is_of_ai) { marked(send) } else { send }
    }
}

#[cfg(test)]
#[path = "composer_from_ai_tests.rs"]
mod tests;
