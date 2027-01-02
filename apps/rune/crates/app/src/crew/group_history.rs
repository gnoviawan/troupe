//! Arrow Up and Down in a group's box walk what was written there before, as in a chat's box
//! (`composer_keys`).

use model::crew_mentions;
use model::crew_rooms::Message;
use model::crew_via::split;
use model::prompt_history::{self, Direction};
use rune::{Key, KeyEvent, Mods, Tx};

use super::group_drafts::fill;
use super::rooms::GroupRoom;
use crate::composer_keys::{caret_on_edge_line, Browse};
use crate::State;

impl GroupRoom {
    fn browsing(&self) -> bool {
        self.browse.nav.index.is_some() && self.draft.text == self.browse.shown
    }

    /// Where the message in the field is among the earlier ones, and how many there are.
    pub(super) fn history_position(&self) -> Option<(usize, usize)> {
        let index = self.browse.nav.index.filter(|_| self.browsing())?;
        Some((index + 1, self.browse.entries.len()))
    }

    /// An earlier message that was changed is a draft like any other.
    pub(super) fn end_stale_browse(&mut self) {
        if self.browse.nav.index.is_some() && !self.browsing() {
            self.browse = Browse::default();
        }
    }

    /// What people wrote, newest first. One sent twice in a row is there once.
    fn written(&self) -> Vec<String> {
        let mut out: Vec<String> = Vec::new();
        for message in self.room.messages().into_iter().rev().filter(|message| message.routine.is_none()) {
            // What a message answers is not a part of its words.
            let typed = split(&message.text).1;
            if !typed.trim().is_empty() && out.last().is_none_or(|last| last != typed) {
                out.push(typed.to_owned());
            }
        }
        out
    }
}

impl State {
    /// An open @ menu has the arrows, unless an earlier message shows.
    pub(super) fn group_history_key(&mut self, id: &str, key: &KeyEvent, tx: &mut Tx) -> bool {
        let direction = match key.key {
            Key::Up if key.mods == Mods::default() => Direction::Older,
            Key::Down if key.mods == Mods::default() => Direction::Newer,
            _ => return false,
        };
        let field = self.group_field(id);
        let Some(group) = self.shown_group(id) else {
            return false;
        };
        let Some(room) = self.crew_ui.rooms.group(id) else {
            return false;
        };
        if room.draft.preedit().is_some() || !caret_on_edge_line(&room.draft, &field, direction, tx)
        {
            return false;
        }
        let browse = if room.browsing() {
            room.browse.clone()
        } else if direction == Direction::Newer || self.group_menu_open(id) {
            return false;
        } else {
            Browse {
                entries: room.written(),
                ..Browse::default()
            }
        };
        let (current, _) = self.group_message(&group);
        let Some(step) = prompt_history::step(&browse.nav, &browse.entries, direction, &current)
        else {
            return false;
        };
        let Some(words) = step.text else { return true };
        let (text, names) = crew_mentions::shown(&words, &self.group_people(&group));
        let names: Vec<_> = names
            .into_iter()
            .map(|(at, m)| (at, m.id.clone()))
            .collect();
        let room = self.crew_ui.rooms.group_mut(id);
        fill(&mut room.draft, &text, &names);
        let is_it = |message: &&Message| message.of_ai() && split(&message.text).1 == words;
        if room.room.messages().iter().any(is_it) && !room.from_ai.contains(&text) {
            room.from_ai.push(text);
        }
        room.browse = match step.nav.index {
            Some(_) => Browse {
                nav: step.nav,
                entries: browse.entries,
                shown: room.draft.text.clone(),
            },
            None => Browse::default(),
        };
        self.group_draft_changed(id);
        // The field holds a new text now: the caret stays in it.
        tx.focus(field, true);
        true
    }
}

#[cfg(test)]
#[path = "group_history_tests.rs"]
mod tests;
