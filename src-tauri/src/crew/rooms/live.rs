//! The answer of a turn while it is written. It is in no store: when the turn
//! ends, the host reads the whole answer from the chat and saves that.
//!
//! What is here is what the turn would be saved with if it ended now
//! (`newest_reply` in [`crate::acp::host_mcp::chat_reader`]): the member's own
//! words since its last tool call. So the saved answer takes the place of the
//! same words. A tool's output, the thinking and the words of a sub-agent are
//! never here. The word with which a member passes ([`pass`]) is held back, and so
//! are the sign of a reaction and all that can still become one of them. The words
//! after a reaction stream on, and the reaction itself goes to the store
//! ([`RoomStore::reacted`](super::store::RoomStore::reacted)).
//!
//! The watchers of a group get what was added since they last heard, all its
//! turns in one delta, at most once every [`EVERY`].
//!
//! Lock order: the watch hub, then [`Live::chats`]. Nothing is called with
//! `chats` held.

use std::collections::{BTreeSet, HashMap};
use std::sync::{Arc, Weak};
use std::time::Duration;

use parking_lot::Mutex;
use serde_json::{json, Value};
use tokio::sync::Notify;

use super::engine::RoomsEngine;
use super::model::{TurnState, MAX_REPLY_BYTES};
use super::store::cut;
use super::{pass, watch};
use crate::crew::secrets::contains_secret;

/// The least time between two deltas with words. So short that they come in
/// like those of a chat, which sends each piece as the agent gives it: a fast
/// one gives 30 a second. A delta has about 210 bytes around its words, and a
/// piece of a chat about 200, so a group costs a phone no more than the chat.
///
/// The check does not depend on it: no word is sent before it is whole and was
/// read with what stands before it ([`Words::check`]).
pub(super) const EVERY: Duration = Duration::from_millis(50);

/// How far before new words the check for a secret begins, in bytes. A secret
/// is known by the few words before it.
const CHECK_FROM: usize = 4 * 1024;

/// What a chat says in the turn it runs.
#[derive(Debug, Default, PartialEq, Eq)]
struct Words {
    /// The entry of the group that shows them.
    turn: String,
    group: String,
    /// As the agent wrote it.
    text: String,
    /// So much of `text` was looked at.
    looked_at: usize,
    /// The next words do not go on with these.
    is_whole: bool,
    /// What of `text` was checked and may be shown.
    shown: String,
    /// So much of `shown` the watchers were sent.
    sent: usize,
    /// Somebody may have words that `text` replaced.
    is_stale: bool,
    /// There is a secret behind `shown`: no more is shown.
    is_held: bool,
    /// The entry has ended, or never was one that runs in a group.
    is_over: bool,
    /// Somebody could read words of the entry, perhaps others than these.
    was_read: bool,
    /// The first emoji that the member put on the message, in these words or in
    /// earlier ones of the turn.
    reaction: Option<String>,
    /// The store has it.
    is_kept: bool,
}

impl Words {
    fn of(turn: &str) -> Self {
        Self {
            turn: turn.to_string(),
            ..Self::default()
        }
    }

    fn clear(&mut self) {
        // It may have come since the last look.
        self.look();
        self.text = String::new();
        // Also when nothing was sent: a new watcher starts with what is checked.
        self.is_stale |= !self.shown.is_empty();
        self.shown = String::new();
        (self.looked_at, self.sent) = (0, 0);
        (self.is_whole, self.is_held) = (false, false);
    }

    fn add(&mut self, text: &str) {
        if self.is_over {
            return;
        }
        if self.text.is_empty() || self.is_whole {
            if text.trim().is_empty() {
                return;
            }
            self.clear();
        } else if self.is_held {
            return;
        }
        let left = MAX_REPLY_BYTES - self.text.len();
        self.text.push_str(cut(text, left));
    }

    fn check(&mut self) {
        let Some(mut text) = self.look().filter(|_| !self.is_held) else {
            return;
        };
        let end = whole_words(&text);
        if end <= self.shown.len() {
            return;
        }
        let before = cut(&text, self.shown.len().saturating_sub(CHECK_FROM));
        let from = before.rfind(char::is_whitespace).unwrap_or(0);
        if contains_secret(&text[from..end]) {
            self.is_held = true;
            return;
        }
        text.truncate(end);
        if !text.starts_with(&self.shown) {
            (self.sent, self.is_stale) = (0, true);
        }
        self.shown = text;
    }

    /// What of `text` a person may read, when there is more of it than at the last
    /// look. A reaction in it is kept.
    fn look(&mut self) -> Option<String> {
        if self.looked_at == self.text.len() {
            return None;
        }
        self.looked_at = self.text.len();
        let so_far = pass::so_far(&self.text);
        self.reaction = self.reaction.take().or(so_far.reaction);
        Some(so_far.text)
    }

    fn has_news(&self) -> bool {
        !self.is_over && (self.is_stale || self.shown.len() > self.sent)
    }

    /// What the watchers do not have yet. `from` is counted in UTF-16 units, as
    /// most clients count text.
    fn take_news(&mut self) -> Value {
        let from = self.shown[..self.sent].encode_utf16().count();
        let text = &self.shown[self.sent..];
        let news = json!({ "turnId": self.turn, "from": from, "text": text });
        self.sent = self.shown.len();
        self.is_stale = false;
        news
    }
}

/// What a look at the words of all chats found.
struct News {
    /// The groups that have some.
    groups: BTreeSet<String>,
    /// The turns whose first words these are.
    spoke: Vec<String>,
    /// The turns whose member reacted to the message, with the emoji.
    reacted: Vec<(String, String)>,
}

/// How much of `text`, which is still being written, ends with a whole word.
/// The start of a key looks like any other word, so the last word waits until
/// it can be checked.
fn whole_words(text: &str) -> usize {
    let behind = |at: Option<(usize, char)>| at.map_or(0, |(at, c)| at + c.len_utf8());
    let space = behind(text.char_indices().rfind(|(_, c)| c.is_whitespace()));
    let last = &text[space..];
    // A password in a link may hold any letter.
    if last.contains("://") {
        return space;
    }
    // From Thai on, scripts that have no space between words. No key has them.
    space + behind(last.char_indices().rfind(|(_, c)| *c >= '\u{0E00}'))
}

/// The words of every chat that a member has for a group.
#[derive(Default)]
pub(super) struct Live {
    /// By chat.
    chats: Mutex<HashMap<String, Words>>,
    /// What a chat said in late work that has no entry yet, by chat.
    held: Mutex<HashMap<String, String>>,
    /// Somebody said something, or it does not count any more.
    due: Arc<Notify>,
}

impl Live {
    pub(super) fn due(&self) -> Arc<Notify> {
        Arc::clone(&self.due)
    }

    /// The agent of `chat` said `text`, which the entry `turn` shows.
    /// `group_of` answers the group of an entry that runs.
    pub(super) fn add(
        &self,
        chat: &str,
        turn: &str,
        text: &str,
        group_of: impl FnOnce(&str) -> Option<String>,
    ) {
        let is_new = {
            let mut chats = self.chats.lock();
            let is_new = chats.get(chat).is_none_or(|words| words.turn != turn);
            if is_new {
                chats.insert(chat.to_string(), Words::of(turn));
            }
            is_new
        };
        // Read once the words are there: an entry that ends from here on finds
        // them ([`Self::end`]).
        let group = is_new.then(|| group_of(turn));
        let mut chats = self.chats.lock();
        let Some(words) = chats.get_mut(chat).filter(|words| words.turn == turn) else {
            return;
        };
        match group {
            Some(Some(group)) => words.group = group,
            Some(None) => words.is_over = true,
            None => {}
        }
        words.add(text);
        drop(chats);
        self.due.notify_one();
    }

    /// What `chat` said in late work, with `text`. `None` as long as nothing of it
    /// may be read: then it gets no entry, for its member may pass. With an entry
    /// (`is_shown`) the words hold back by themselves.
    pub(super) fn to_show(&self, chat: &str, text: &str, is_shown: bool) -> Option<String> {
        let mut held = self.held.lock();
        let all = held.remove(chat).unwrap_or_default() + text;
        if !is_shown && pass::shows_nothing(&all) {
            held.insert(chat.to_string(), all);
            return None;
        }
        Some(all)
    }

    /// What `chat` said does not count any more: it used a tool.
    pub(super) fn clear(&self, chat: &str) {
        self.held.lock().remove(chat);
        if let Some(words) = self.chats.lock().get_mut(chat) {
            words.clear();
        }
        self.due.notify_one();
    }

    /// What `chat` says next does not go on with its words so far, which stay
    /// until then: it thinks, for example.
    pub(super) fn pause(&self, chat: &str) {
        if let Some(words) = self.chats.lock().get_mut(chat) {
            words.is_whole = true;
        }
    }

    /// `chat` begins another turn, for the same entry or a new one.
    pub(super) fn began(&self, chat: &str) {
        self.clear(chat);
        let mut chats = self.chats.lock();
        if chats.get(chat).is_some_and(|words| words.is_over) {
            chats.remove(chat);
        }
    }

    /// The entry `turn` ended. What its chat still says is not for it.
    pub(super) fn end(&self, turn: &str) {
        let mut chats = self.chats.lock();
        for words in chats.values_mut().filter(|words| words.turn == turn) {
            words.clear();
            words.is_over = true;
        }
    }

    /// All words of `group`, for somebody who begins to watch it.
    pub(super) fn all(&self, group: &str) -> Value {
        let chats = self.chats.lock();
        let shown = |words: &&Words| words.group == group && !words.shown.is_empty();
        let live = chats.values().filter(shown);
        live.map(|words| json!({ "turnId": words.turn, "text": words.shown }))
            .collect()
    }

    /// Checks what is new.
    fn check(&self) -> News {
        let mut chats = self.chats.lock();
        let (mut spoke, mut reacted) = (Vec::new(), Vec::new());
        for words in chats.values_mut() {
            words.check();
            if !words.shown.is_empty() && !words.was_read {
                words.was_read = true;
                spoke.push(words.turn.clone());
            }
            if let Some(emoji) = words.reaction.as_ref().filter(|_| !words.is_kept) {
                reacted.push((words.turn.clone(), emoji.clone()));
                words.is_kept = true;
            }
        }
        let news = chats.values().filter(|words| words.has_news());
        let groups = news.map(|words| words.group.clone()).collect();
        News {
            groups,
            spoke,
            reacted,
        }
    }

    /// How the member of `turn` reacted to the message, also when nobody has looked
    /// at its last words yet.
    pub(super) fn reaction(&self, turn: &str) -> Option<String> {
        let mut chats = self.chats.lock();
        // After a move to another account two chats can have the turn.
        let mut of_turn = chats.values_mut().filter(|words| words.turn == turn);
        of_turn.find_map(|words| {
            words.check();
            words.reaction.clone()
        })
    }

    /// What is new in `group` for those who watch it.
    pub(super) fn take_news(&self, group: &str) -> Value {
        let mut chats = self.chats.lock();
        let news = |words: &&mut Words| words.group == group && words.has_news();
        let live = chats.values_mut().filter(news);
        live.map(Words::take_news).collect()
    }
}

impl RoomsEngine {
    /// The state of a group's watch: its newest entries, and the words of the
    /// turns that run.
    #[must_use]
    pub fn group_state(&self, group: &str) -> Value {
        let mut state = watch::group_value(self.store(), group);
        state["live"] = self.live().all(group);
        state
    }

    /// The group of the turn `id` while it runs.
    pub(super) fn group_of_running(&self, id: &str) -> Option<String> {
        let turn = self.store().turn(id).unwrap_or_else(|error| {
            log::warn!("[crew-rooms] turn {id} shows no words yet: {error}");
            None
        })?;
        turn.group_id.filter(|_| turn.state == TurnState::Running)
    }
}

/// Sends the words of all groups until the engine is gone.
pub(super) async fn keep_sending(engine: Weak<RoomsEngine>, due: Arc<Notify>) {
    loop {
        due.notified().await;
        let Some(engine) = engine.upgrade() else {
            return;
        };
        let news = engine.live().check();
        // Before the words, which the member wrote after it.
        for (turn, emoji) in &news.reacted {
            engine.keep_reaction(turn, emoji);
        }
        // Before anybody reads them: what a person has read stays in the talk.
        for turn in &news.spoke {
            if let Err(error) = engine.store().spoke(turn) {
                log::warn!("[crew-rooms] that turn {turn} said something was not saved: {error}");
            }
        }
        for group in news.groups {
            watch::send_live(engine.relay(), engine.live(), &group);
        }
        drop(engine);
        tokio::time::sleep(EVERY).await;
    }
}

#[cfg(test)]
#[path = "live_tests.rs"]
mod tests;
