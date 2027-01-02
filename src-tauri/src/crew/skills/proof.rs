//! What the user wrote for the turn a member's chat runs.
//!
//! This is the proof of what a member says the user asked for: it copies the
//! words of the user, and they must stand in here, word for word
//! ([`Said::proves`]). A mail, a page, a file or another member cannot make that
//! match. Which words of a message are the user's is in [`super::words`]. They
//! are only ever in memory, and never in a log.

use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;

use agent_client_protocol::v1::schema::ContentBlock;
use parking_lot::Mutex;

use super::sentence::sentence_with;
use super::words::{mark_written_by_ai, own_words, pressed, says_something, typed, CUT};
use super::CrewStore;
use crate::crew::draft::DraftText;
use crate::crew::follow_up::{is_check, request_of};
use crate::crew::rooms::began_on_phone;
use crate::crew::tidy::is_tidy_turn;

/// The messages of one turn.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Said {
    typed: Vec<Message>,
    /// Those that an AI wrote and the user sent, such as a press on its button.
    /// They prove nothing. It needs no proof to stop something or to do less.
    pressed: Vec<Message>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Message {
    /// As the user wrote it.
    text: String,
    /// The same as [`plain`] makes it.
    plain: String,
    /// They typed it on their phone, into a question.
    is_from_phone: bool,
}

impl Message {
    fn of(message: &str, is_from_phone: bool) -> Option<Self> {
        says_something(message).then(|| Self {
            text: message.to_string(),
            plain: plain(message),
            is_from_phone,
        })
    }
}

impl Said {
    #[cfg(test)]
    pub(super) fn of(message: &str) -> Self {
        let mut said = Self::default();
        said.add(message, false);
        said
    }

    fn add(&mut self, message: &str, is_from_phone: bool) {
        self.typed.extend(Message::of(message, is_from_phone));
    }

    /// Whether the user wrote any of it. What an AI wrote and the user only sent
    /// does not count.
    pub(in crate::crew) fn is_typed(&self) -> bool {
        !self.typed.is_empty()
    }

    /// Whether the user sent any of it, also what an AI wrote.
    pub(in crate::crew) fn is_of_user(&self) -> bool {
        !self.typed.is_empty() || !self.pressed.is_empty()
    }

    /// Whether the user typed any of it on their phone, in the middle of work
    /// that began in Troupe.
    pub(super) fn has_from_phone(&self) -> bool {
        self.typed.iter().any(|message| message.is_from_phone)
    }

    /// The messages but those that are `left_out`.
    #[must_use]
    pub fn without(mut self, left_out: impl Fn(&str) -> bool) -> Self {
        for messages in [&mut self.typed, &mut self.pressed] {
            messages.retain(|message| !left_out(&message.text));
        }
        self
    }

    /// Whether `quote` stands in one of the messages and says something. "OK"
    /// does not: it proves nothing.
    #[must_use]
    pub fn proves(&self, quote: &str) -> bool {
        message_with(&self.typed, quote, 2).is_some()
    }

    /// The whole sentence that `quote` was taken from. `None` when it proves
    /// nothing.
    pub(super) fn sentence_with(&self, quote: &str) -> Option<String> {
        let message = message_with(&self.typed, quote, 2)?;
        sentence_with(&message.text, quote)
    }

    /// Whether the user wrote this whole line themselves.
    #[must_use]
    pub fn has_line(&self, line: &str) -> bool {
        message_with(&self.typed, line, 3).is_some()
    }

    pub(super) fn messages(&self) -> impl Iterator<Item = &str> {
        self.typed.iter().map(|message| message.text.as_str())
    }

    /// The sentence with `quote` in what an AI wrote and the user sent, or the
    /// message that it is all of. Ask it only for what stops something or makes
    /// it less.
    #[must_use]
    pub fn pressed_sentence(&self, quote: &str) -> Option<String> {
        let Some(message) = message_with(&self.pressed, quote, 2) else {
            return whole(&self.pressed, quote).map(|message| message.text.clone());
        };
        Some(sentence_with(&message.text, quote).unwrap_or_else(|| message.text.clone()))
    }

    /// The message that `text` is all of, however short, in small letters and
    /// with its signs: "$3" is quoted as "3" too.
    #[must_use]
    pub fn message(&self, text: &str) -> Option<&str> {
        whole(&self.typed, text).map(|message| message.plain.as_str())
    }
}

/// The one of `messages` that `text` is all of, however short.
fn whole<'a>(messages: &'a [Message], text: &str) -> Option<&'a Message> {
    let text = bare(text);
    let mut messages = messages.iter();
    messages.find(|message| !text.is_empty() && bare(&message.plain) == text)
}

/// The first of `messages` in which `words`, at least `fewest`, stand.
fn message_with<'a>(messages: &'a [Message], words: &str, fewest: usize) -> Option<&'a Message> {
    let words = bare(words);
    if words.contains(CUT) || !has_words(&words, fewest) {
        return None;
    }
    let mut messages = messages.iter();
    messages.find(|message| stands_in(&message.plain, &words))
}

/// [`plain`] without the signs around it.
pub(super) fn bare(text: &str) -> String {
    let text = plain(text);
    let is_sign = |c: char| !c.is_alphanumeric();
    text.trim_matches(is_sign).to_string()
}

/// `text` in small letters, with one space between its words and one kind of
/// quote marks: an agent copies those as it likes.
pub(super) fn plain(text: &str) -> String {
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
pub(super) fn stands_in(text: &str, words: &str) -> bool {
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
    /// The questions that the user answers on their phone, the newest last. The
    /// answer is read a moment after it was given.
    on_phone: Mutex<VecDeque<String>>,
    /// What an AI proposed last as the user's next message, by the chat.
    proposed: Mutex<HashMap<String, Vec<String>>>,
}

/// Nobody types so many answers in that moment.
const MOST_ON_PHONE: usize = 100;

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
        let ended = {
            let mut chats = self.store.skills.answers.chats.lock();
            let answer = chats.get(&self.chat);
            let is_it = answer.is_some_and(|answer| answer.number == self.number);
            is_it.then(|| chats.remove(&self.chat)).flatten()
        };
        let Some(answer) = ended else { return };
        if answer.said.is_of_user() || answer.turn.as_deref().is_some_and(is_tidy_turn) {
            self.store.ends_tidying(&self.chat);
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
        let is_same = |before: &Answer| cut_off.is_some() && before.turn.as_deref() == cut_off;
        let before = chats.remove(chat).filter(is_same);
        let goes_on = before.is_some();
        let mut answer = before.unwrap_or_else(|| Answer {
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
            answer.said.add(said, false);
        }
        chats.insert(chat.to_string(), answer);
        drop(chats);
        if turn.is_some_and(is_tidy_turn) {
            self.begins_tidying(chat);
        }
        // The turn of an edited draft says that nobody wrote for it: half of it
        // are words of the host.
        let request = turn.and_then(request_of);
        if turn.is_some_and(is_check) {
            // All of it are, and what the user wrote before still counts.
            self.known.begins(chat, true, None);
            let ids = request.map(|request| self.requests.looked_at_with(request));
            self.known.looks_again(chat, &ids.unwrap_or_default());
        } else {
            let from_phone = said.filter(|_| turn.is_some_and(began_on_phone));
            self.known
                .begins(chat, goes_on, said.filter(|_| from_phone.is_none()));
            if let Some(said) = from_phone {
                self.known.adds_from_phone(chat, said);
            }
            let edit = request.and_then(|request| Some((request, self.requests.edit_of(request)?)));
            if let Some((request, edit)) = edit {
                let draft = self.requests.draft_of(request);
                let draft = draft.as_ref().map(DraftText::as_str);
                self.known.edits(chat, &own_words(&edit), draft);
            }
        }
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
        let words = typed(content);
        self.add_words(chat, &words, false);
        self.known.adds(chat, &words);
        self.user_presses(chat, content);
    }

    /// Notes what an AI wrote of `content`, which the user sent for the running
    /// answer of `chat`.
    pub(crate) fn user_presses(&self, chat: &str, content: &[ContentBlock]) {
        let words = pressed(content);
        self.known.presses(chat, &words);
        let mut chats = self.skills.answers.chats.lock();
        let answer = chats.get_mut(chat).filter(|answer| answer.is_running);
        if let Some(answer) = answer {
            let message = Message::of(&words, false);
            answer.said.pressed.extend(message);
        }
    }

    /// An AI proposes `texts` as the user's next message in `chat`.
    pub(crate) fn proposes(&self, chat: &str, texts: Vec<String>) {
        if self.member_of_chat(chat).is_some() {
            let mut proposed = self.skills.answers.proposed.lock();
            proposed.insert(chat.to_string(), texts);
        }
    }

    /// Says of each text in `content` that is one of those that an AI wrote it.
    /// An app that does not know the mark sends it as if the user had typed it.
    pub(crate) fn mark_proposed(&self, chat: &str, content: &mut [ContentBlock]) {
        let proposed = self.skills.answers.proposed.lock();
        let Some(proposed) = proposed.get(chat) else {
            return;
        };
        for block in content {
            if let ContentBlock::Text(text) = block {
                if proposed.iter().any(|one| one.trim() == text.text.trim()) {
                    mark_written_by_ai(text);
                }
            }
        }
    }

    /// The user typed `text` into the question `question` of the member that
    /// answers in `chat`. What the user only picks there are the words of the
    /// member.
    pub(crate) fn user_answers(&self, chat: &str, question: &str, text: &str) {
        let words = own_words(text);
        let is_from_phone = self.not_on_phone(question);
        self.add_words(chat, &words, is_from_phone);
        if is_from_phone {
            self.known.adds_from_phone(chat, &words);
        } else {
            self.known.adds(chat, &words);
        }
    }

    /// The user types the answer to `question` on their phone. Say it before the
    /// answer is given, and [`Self::not_on_phone`] when it did not count.
    pub(in crate::crew) fn answers_on_phone(&self, question: &str) {
        let mut on_phone = self.skills.answers.on_phone.lock();
        if on_phone.len() >= MOST_ON_PHONE {
            on_phone.pop_front();
        }
        on_phone.push_back(question.to_string());
    }

    /// Takes back [`Self::answers_on_phone`]. Answers whether it was said.
    pub(in crate::crew) fn not_on_phone(&self, question: &str) -> bool {
        let mut on_phone = self.skills.answers.on_phone.lock();
        let at = on_phone.iter().position(|one| one == question);
        at.and_then(|at| on_phone.remove(at)).is_some()
    }

    fn add_words(&self, chat: &str, words: &str, is_from_phone: bool) {
        let mut chats = self.skills.answers.chats.lock();
        let answer = chats.get_mut(chat).filter(|answer| answer.is_running);
        if let Some(answer) = answer.filter(|_| says_something(words)) {
            answer.said.add(words, is_from_phone);
            answer.has_saved = false;
            drop(chats);
            self.user_writes_in(chat);
        }
    }

    /// The user wrote `text` where no chat is: a role or a routine. What stood
    /// in it `before` may be the words of a member, and an address that stood
    /// there is not the user's when they change what is around it. With a `group`
    /// it is for that group alone.
    pub(crate) fn user_wrote(&self, group: Option<&str>, text: &str, before: &str) {
        let old: HashSet<&str> = before.lines().collect();
        let new = text.lines().filter(|line| !old.contains(line));
        let new = new.collect::<Vec<_>>().join("\n");
        self.known.wrote(group, &own_words(&new), before);
    }
}

#[cfg(test)]
#[path = "proof_tests.rs"]
mod tests;
