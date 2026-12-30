//! What is half written to a teammate, when their talk goes on in another chat while the app is away:
//! after a new topic or with another AI. A draft is saved for the chat it was written in, and nobody
//! opens that one again. So this device keeps where the draft of each teammate's talk is
//! (`Record::words_left`). Once the crew is here, the draft of a chat that is not theirs any more is
//! read, and its words go along as if they had been typed in this window (`another_ai`).
//!
//! Send of a new topic saves both before the computer is asked, so words that went nowhere are found
//! again. Those that are a message in the new chat already are not put into its box.

use crate::State;
use crate::composer::Host;

/// The chat whose draft is saved under `key`.
fn chat_of(key: &str) -> &str {
    key.rsplit('/').next().unwrap_or(key)
}

impl State {
    /// Keeps where the words of each talk are, and brings along those that were left in an earlier chat.
    pub(crate) fn crew_left_words_tick(&mut self) -> bool {
        if !self.crew.loaded || !self.crew_ui.place_loaded {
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
        if left != self.crew.words_left {
            self.crew.words_left = left;
            self.persist_crew();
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
