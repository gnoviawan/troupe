//! What the user wrote for the turn a member's chat runs.
//!
//! This is the proof of what a member says the user asked for: it copies the
//! words of the user, and they must stand in here, word for word
//! ([`Said::proves`]). A mail, a page, a file or another member cannot make that
//! match. The words are only ever in memory, and never in a log.

use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;

use agent_client_protocol::schema::v1::ContentBlock;
use parking_lot::Mutex;

use super::CrewStore;

/// What the blocks of one message say in the user's own words: not what an app
/// put around them, and not the lines the user quotes.
#[must_use]
pub fn typed(content: &[ContentBlock]) -> String {
    let texts = content.iter().filter_map(|block| match block {
        ContentBlock::Text(text) => Some(own_words(&text.text)),
        _ => None,
    });
    texts.collect::<Vec<_>>().join("\n")
}

/// [`typed`] of one text.
#[must_use]
pub fn own_words(text: &str) -> String {
    let start = text.trim_start();
    if ["<troupe-", "<termul-"]
        .iter()
        .any(|tag| start.starts_with(tag))
    {
        return String::new();
    }
    let is_own = |line: &&str| !line.trim_start().starts_with('>');
    text.lines().filter(is_own).collect::<Vec<_>>().join("\n")
}

/// The messages of one turn, as [`plain`] makes them.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Said(Vec<String>);

impl Said {
    #[cfg(test)]
    pub(super) fn of(message: &str) -> Self {
        let mut said = Self::default();
        said.add(message);
        said
    }

    fn add(&mut self, message: &str) {
        let message = plain(message);
        if !message.is_empty() {
            self.0.push(message);
        }
    }

    /// Whether `quote` stands in one of the messages and says something. "OK"
    /// does not: it proves nothing.
    #[must_use]
    pub fn proves(&self, quote: &str) -> bool {
        self.says(quote, 2)
    }

    /// Whether the user wrote this whole line themselves.
    #[must_use]
    pub fn has_line(&self, line: &str) -> bool {
        self.says(line, 3)
    }

    pub(super) fn messages(&self) -> &[String] {
        &self.0
    }

    /// Whether `text` is all of one of the messages, however short.
    #[must_use]
    pub fn is_message(&self, text: &str) -> bool {
        let bare = |text: &str| {
            let text = plain(text);
            text.trim_matches(|c: char| !c.is_alphanumeric())
                .to_string()
        };
        let text = bare(text);
        !text.is_empty() && self.0.iter().any(|message| bare(message) == text)
    }

    fn says(&self, words: &str, fewest: usize) -> bool {
        let words = plain(words);
        let words = words.trim_matches(|c: char| !c.is_alphanumeric());
        has_words(words, fewest) && self.0.iter().any(|message| stands_in(message, words))
    }
}

/// `text` in small letters, with one space between its words and one kind of
/// quote marks: an agent copies those as it likes.
fn plain(text: &str) -> String {
    let mut plain = String::with_capacity(text.len());
    let mut has_gap = false;
    for c in text.chars() {
        if c.is_whitespace() {
            has_gap = true;
            continue;
        }
        if matches!(c, '\u{200b}' | '\u{2060}' | '\u{feff}') {
            continue;
        }
        if has_gap && !plain.is_empty() {
            plain.push(' ');
        }
        has_gap = false;
        match c {
            '\u{2018}'..='\u{201f}' | '\u{2032}' | '\u{2033}' => plain.push('\''),
            '"' | '`' | '\u{ab}' | '\u{b4}' | '\u{bb}' => plain.push('\''),
            c => plain.extend(c.to_lowercase()),
        }
    }
    plain
}

/// Whether `c` is of a script that is written without spaces between words.
fn has_no_spaces(c: char) -> bool {
    matches!(
        c,
        '\u{e00}'..='\u{eff}'
            | '\u{1000}'..='\u{109f}'
            | '\u{1780}'..='\u{17ff}'
            | '\u{3040}'..='\u{30ff}'
            | '\u{3400}'..='\u{9fff}'
            | '\u{f900}'..='\u{faff}'
            | '\u{20000}'..='\u{3ffff}'
    )
}

/// Whether `text` has at least `fewest` words, and more than a few letters.
/// Without spaces two letters count as a word.
fn has_words(text: &str, fewest: usize) -> bool {
    if text.chars().filter(|c| has_no_spaces(*c)).count() >= 2 * fewest {
        return true;
    }
    let words = text.split(' ');
    let words = words.filter(|word| word.contains(char::is_alphanumeric));
    words.count() >= fewest && text.chars().count() >= 8
}

/// Whether `words` stand in `text` as whole words.
fn stands_in(text: &str, words: &str) -> bool {
    let is_in_word = |c: Option<char>| c.is_some_and(|c| c.is_alphanumeric() && !has_no_spaces(c));
    let goes_on = |left, right| is_in_word(left) && is_in_word(right);
    text.match_indices(words).any(|(at, _)| {
        let before = text[..at].chars().next_back();
        let after = text[at + words.len()..].chars().next();
        !goes_on(before, words.chars().next()) && !goes_on(words.chars().next_back(), after)
    })
}

/// The answer a member's chat gives.
struct Answer {
    number: u64,
    /// The turn that began it. One after an account limit goes on with it.
    turn: Option<String>,
    said: Said,
    /// The member saved or suggested a skill since the user's last message.
    has_saved: bool,
    /// The skills it opened for this answer.
    opened: Vec<String>,
    /// Else it was cut off, and a turn may go on with it.
    is_running: bool,
}

/// The answers that are being given, by the chat.
#[derive(Default)]
pub(super) struct Answers {
    chats: Mutex<HashMap<String, Answer>>,
    begun: AtomicU64,
}

/// Why a chat may save no skill now.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum NoSave {
    NoTurn,
    OnePerMessage,
}

impl Answers {
    /// Takes the one save that a message of the user allows. The answer has the
    /// number that [`Self::give_back`] wants.
    pub(super) fn claim(&self, chat: &str) -> Result<u64, NoSave> {
        let mut chats = self.chats.lock();
        let answer = chats.get_mut(chat).filter(|answer| answer.is_running);
        let answer = answer.ok_or(NoSave::NoTurn)?;
        if std::mem::replace(&mut answer.has_saved, true) {
            return Err(NoSave::OnePerMessage);
        }
        Ok(answer.number)
    }

    /// Nothing was saved, so the member may try again.
    pub(super) fn give_back(&self, chat: &str, number: u64) {
        let mut chats = self.chats.lock();
        let answer = chats.get_mut(chat);
        if let Some(answer) = answer.filter(|answer| answer.number == number) {
            answer.has_saved = false;
        }
    }

    pub(super) fn is_running(&self, chat: &str) -> bool {
        let chats = self.chats.lock();
        chats.get(chat).is_some_and(|answer| answer.is_running)
    }

    /// Whether the answer in `chat` opens `skill` for the first time.
    pub(super) fn opens(&self, chat: &str, skill: &str) -> bool {
        let mut chats = self.chats.lock();
        let answer = chats.get_mut(chat).filter(|answer| answer.is_running);
        let Some(answer) = answer else { return false };
        let is_first = !answer.opened.iter().any(|opened| opened == skill);
        if is_first {
            answer.opened.push(skill.to_string());
        }
        is_first
    }
}

/// A member's chat gives an answer until this ends. Dropped without that, the
/// answer was cut off: what the user wrote for it stays until another begins.
pub(crate) struct Answering {
    store: Arc<CrewStore>,
    chat: String,
    number: u64,
}

impl Answering {
    /// The answer is whole.
    pub(crate) fn end(self) {
        let mut chats = self.store.skills.answers.chats.lock();
        if chats
            .get(&self.chat)
            .is_some_and(|answer| answer.number == self.number)
        {
            chats.remove(&self.chat);
        }
    }
}

impl Drop for Answering {
    fn drop(&mut self) {
        let mut chats = self.store.skills.answers.chats.lock();
        let answer = chats.get_mut(&self.chat);
        if let Some(answer) = answer.filter(|answer| answer.number == self.number) {
            answer.is_running = false;
        }
    }
}

impl CrewStore {
    /// The turn `turn` of the member's chat `chat` is about to begin. The user
    /// wrote `said` for it, or nobody did. `cut_off` is the turn whose answer it
    /// goes on with after an account limit.
    pub(crate) fn answers(
        self: &Arc<Self>,
        chat: &str,
        turn: Option<&str>,
        cut_off: Option<&str>,
        said: Option<&str>,
    ) -> Answering {
        let number = self.skills.answers.begun.fetch_add(1, Ordering::Relaxed);
        let mut chats = self.skills.answers.chats.lock();
        let before = chats.remove(chat);
        let goes_on = |before: &Answer| cut_off.is_some() && before.turn.as_deref() == cut_off;
        let mut answer = before.filter(goes_on).unwrap_or_else(|| Answer {
            number,
            turn: turn.map(str::to_string),
            said: Said::default(),
            has_saved: false,
            opened: Vec::new(),
            is_running: true,
        });
        answer.number = number;
        answer.is_running = true;
        if let Some(said) = said {
            answer.said.add(said);
        }
        chats.insert(chat.to_string(), answer);
        drop(chats);
        Answering {
            store: Arc::clone(self),
            chat: chat.to_string(),
            number,
        }
    }

    /// What the user wrote for the answer that is given in `chat`, nothing when
    /// the user did not ask for it. `None` when none is given.
    #[must_use]
    pub fn said_in(&self, chat: &str) -> Option<Said> {
        let chats = self.skills.answers.chats.lock();
        let answer = chats.get(chat).filter(|answer| answer.is_running)?;
        Some(answer.said.clone())
    }

    /// The user wrote more while the member answers in `chat`.
    pub(crate) fn user_adds(&self, chat: &str, content: &[ContentBlock]) {
        let more = typed(content);
        let mut chats = self.skills.answers.chats.lock();
        let answer = chats.get_mut(chat).filter(|answer| answer.is_running);
        if let Some(answer) = answer.filter(|_| !more.trim().is_empty()) {
            answer.said.add(&more);
            answer.has_saved = false;
        }
    }
}

#[cfg(test)]
#[path = "proof_tests.rs"]
mod tests;
