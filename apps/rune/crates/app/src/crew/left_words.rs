//! What is half written to a teammate, when their talk goes on in another chat while the app is away:
//! after a new topic or with another AI. A draft is saved for the chat it was written in, and nobody
//! opens that one again. So this device keeps where the draft of each teammate's talk is
//! (`State::words_left` of the crew, under a key of its own). Once the crew is here, the draft of a chat
//! that is not theirs any more is read, and its words go along as if they had been typed in this
//! window (`another_ai`).
//!
//! Send of a new topic saves both before the computer is asked, so words that went nowhere are found
//! again. Those that are a message in the new chat already are not put into its box.

use std::collections::{BTreeMap, BTreeSet};

use model::crew::WORDS_KEY;
use serde_json::{Value, json};

use crate::State;
use crate::composer::Host;
use crate::sync::Pending;

/// What the store has of the words that are left.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Stored {
    /// It has not answered.
    #[default]
    Asked,
    /// Nothing yet: an app from before kept them with the place (`Record::words_left`).
    Nothing,
    Known,
}

/// The chat whose draft is saved under `key`.
fn chat_of(key: &str) -> &str {
    key.rsplit('/').next().unwrap_or(key)
}

impl State {
    /// The store says where the words are. Another window of this device can have written that. What this
    /// one has in its own boxes it knows better.
    pub(crate) fn crew_words_watched(&mut self, state: &Value) {
        let value = state.get("value").cloned().map(model::persistence::unwrap_stored).filter(|value| !value.is_null());
        let is_first = self.crew_ui.words == Stored::Asked;
        let Some(value) = value else {
            if is_first {
                self.crew_ui.words = Stored::Nothing;
            }
            return;
        };
        self.crew_ui.words = Stored::Known;
        match serde_json::from_value::<BTreeMap<String, String>>(value) {
            Ok(mut words) if !is_first => {
                let is_here = |chat: &str| self.key_of_saved(chat).is_some();
                let here = self.crew.members.iter().filter(|m| m.chat_id.as_deref().is_some_and(is_here)).map(|m| m.id.clone());
                let here: BTreeSet<String> = here.collect();
                words.retain(|member, _| !here.contains(member));
                self.crew.words_left.retain(|member, _| here.contains(member));
                self.crew.words_left.append(&mut words);
            }
            Ok(words) => self.crew.words_left = words,
            Err(e) => log::warn!("[crew] unreadable words that were left: {e}"),
        }
    }

    /// An app from before kept them with the place. The store has them under their own key from now on.
    pub(super) fn crew_words_kept_before(&mut self, words: BTreeMap<String, String>) {
        if self.crew_ui.words != Stored::Known {
            self.crew.words_left = words;
        }
    }

    /// Keeps where the words of each talk are, and brings along those that were left in an earlier chat.
    pub(crate) fn crew_left_words_tick(&mut self) -> bool {
        if !self.crew.loaded || !self.crew_ui.place_loaded || self.crew_ui.words == Stored::Asked {
            return false;
        }
        let talks: Vec<(String, String)> = self.crew.members.iter().filter_map(|m| Some((m.id.clone(), m.chat_id.clone()?))).collect();
        let mut left = self.crew.words_left.clone();
        left.retain(|member, _| self.crew.members.iter().any(|m| m.id == *member));
        let mut changed = false;
        for (member, chat) in talks {
            if let Some(key) = left.get(&member).filter(|key| chat_of(key) != chat) {
                // The same id can be hired again, and that is somebody else.
                let is_theirs = self.crew.seat(chat_of(key)).is_none_or(|seat| seat.member.is_some_and(|m| m.id == member));
                if is_theirs && self.old_words_wait(key) {
                    changed |= self.has_typed(chat_of(key)) && self.bring_words(&member, chat_of(key), &chat);
                    continue;
                }
                left.remove(&member);
            }
            match self.key_of_saved(&chat) {
                Some(Some(key)) => _ = left.insert(member, key),
                Some(None) => _ = left.remove(&member),
                None => {}
            }
        }
        if left != self.crew.words_left || self.crew_ui.words == Stored::Nothing && !left.is_empty() {
            self.crew_ui.words = Stored::Known;
            self.crew.words_left = left;
            self.write(WORDS_KEY, json!(self.crew.words_left), Pending::Write(WORDS_KEY.to_owned()));
        }
        changed
    }

    /// Whether the draft under `key` still has to be read, or its words are not saved in the chat of
    /// now yet.
    fn old_words_wait(&mut self, key: &str) -> bool {
        let host = Host::Chat(chat_of(key).to_owned());
        let Some(saved) = self.session.composer.saved.by_host.get_mut(&host) else {
            self.read_saved_draft(host.clone(), Some(key.to_owned()));
            if let Some(saved) = self.session.composer.saved.by_host.get_mut(&host) {
                saved.wanted = true;
            }
            return true;
        };
        saved.wanted = true;
        saved.reading || saved.unread || saved.follows.is_some() || self.has_typed(chat_of(key))
    }

    fn has_typed(&self, chat: &str) -> bool {
        self.draft(&Host::Chat(chat.to_owned())).is_some_and(|draft| !draft.edit.text.is_empty())
    }

    /// Where what is typed in `chat` is saved: nowhere when nothing is. None while that is not known.
    fn key_of_saved(&self, chat: &str) -> Option<Option<String>> {
        let saved = self.session.composer.saved.by_host.get(&Host::Chat(chat.to_owned()))?;
        let stored = saved.stored.as_deref().filter(|_| !saved.reading && !saved.unread)?;
        Some(saved.key.clone().filter(|_| !stored.is_empty() && self.has_typed(chat)))
    }
}

#[cfg(test)]
#[path = "left_words_tests.rs"]
mod tests;
