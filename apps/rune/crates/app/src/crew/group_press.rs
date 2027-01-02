//! A press on a card in a teammate's answer in a group: its words go to the group as the person's
//! message, to who drew the card. An AI wrote them, and the host is told so, or it would take them for
//! the person's own yes. What stands in the box stays as it is.
//!
//! When the link drops under a press, it goes out once more on the next one as the same command. What
//! the host refuses comes back to the box, and keeps the mark there for as long as something of it is
//! left.

use model::crew_box_words::NOT_OF_AI;
use model::crew_groups::CrewGroupView;
use model::crew_mentions;
use model::crew_rooms::{self, Message};
use model::crew_via::split;
use serde_json::Value;
use troupe_protocol::ws::WsError;

use super::{NOT_SENT, send_payload};
use crate::State;
use crate::composer_from_ai::is_left;
use crate::crew::rooms::{GroupRoom, NOT_ANSWERED, RoomCall, words_or};
use crate::crew::routine_commands::fingerprint;
use crate::ids::now_ms;
use crate::sync::CLOSED;

const SEND: &str = "crew_group_send";
const NOT_SENT_TITLE: &str = "Your message was not sent";

/// What a press sends.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Press {
    text: String,
    mentions: Vec<String>,
}

impl Press {
    fn payload(&self, group: &str) -> Value {
        send_payload(group, &self.text, &self.mentions, &[], false, true)
    }
}

impl GroupRoom {
    /// Whether an AI wrote something of `text`, which is on its way out of the box.
    pub(in crate::crew) fn is_of_ai(&self, text: &str) -> bool {
        self.from_ai.iter().any(|written| is_left(written, split(text).1))
    }

    /// A message went out. What an AI wrote of the draft that is left, or is offered over it, stays known.
    pub(in crate::crew) fn forget_ai_words(&mut self) {
        let (draft, back) = (&self.draft.text, self.back.as_deref().unwrap_or_default());
        self.from_ai.retain(|written| is_left(written, draft) || is_left(written, back));
    }
}

impl State {
    /// Who gets the words of a card that `member` drew: that teammate, and the one who leads when they
    /// left the group or the crew.
    fn pressed_for(&self, group: &CrewGroupView, member: &str) -> Vec<String> {
        self.group_people(group).into_iter().filter(|m| m.id == member).map(|m| m.id.clone()).collect()
    }

    /// Whether a card of `member` in this group can send its words.
    pub(crate) fn group_takes_press(&self, id: &str, member: &str) -> bool {
        let rooms = &self.crew_ui.rooms;
        if self.group_box_locked(id) || rooms.unsupported || rooms.group(id).is_none_or(|room| !room.room.loaded) {
            return false;
        }
        self.shown_group(id).is_some_and(|group| !self.pressed_for(&group, member).is_empty() || self.group_lead(&group).is_some())
    }

    /// Send the words of a button in a card that `member` drew.
    pub(crate) fn press_in_group(&mut self, id: &str, member: &str, words: String, tx: &mut rune::Tx) {
        let Some(group) = self.shown_group(id).filter(|_| self.group_takes_press(id, member)) else {
            // A tool ran in between, and the group was archived meanwhile.
            log::warn!("[crew.rooms] group {id} does not take what a card sends");
            let why = self.groups_locked().unwrap_or_else(|| "This group takes no messages now.".to_owned());
            self.toast_error(NOT_SENT_TITLE, &why);
            return;
        };
        if self.crew_ui.rooms.group(id).is_some_and(|room| !room.room.takes_written_by) {
            log::warn!("[crew.rooms] the host of group {id} is too old for what a card sends");
            self.toast_error(NOT_SENT_TITLE, NOT_OF_AI);
            return;
        }
        log::info!("[crew.rooms] a card sends a message to group {id}");
        let press = Press { text: words, mentions: self.pressed_for(&group, member) };
        self.crew_ui.rooms.looks.person_is_here();
        self.send_press(id, press);
        tx.scroll_to_bottom_instant(ui::chat::scroll_key(&crew_rooms::scope(id)));
    }

    fn send_press(&mut self, id: &str, press: Press) {
        self.room_command(SEND, press.payload(id), RoomCall::Pressed(id.to_owned(), press));
    }

    pub(in crate::crew) fn press_answered(&mut self, id: &str, press: Press, result: Result<Option<Value>, WsError>) {
        let Some(room) = self.crew_ui.rooms.groups.get_mut(id) else { return };
        match result {
            Ok(value) => {
                room.room.changed(&value.unwrap_or_default());
            }
            Err(e) if e.code == CLOSED => room.outbox.lost.push(press),
            Err(e) => {
                self.press_failed(id, press, &words_or(&e, NOT_SENT));
                self.note_view_only(&e);
            }
        }
    }

    /// What the last link dropped goes once more, on the next one. True when there was any.
    pub(super) fn press_again(&mut self) -> bool {
        let rooms = self.crew_ui.rooms.groups.iter_mut();
        let lost: Vec<(String, Press)> =
            rooms.flat_map(|(id, room)| std::mem::take(&mut room.outbox.lost).into_iter().map(move |press| (id.clone(), press))).collect();
        let any = !lost.is_empty();
        for (id, press) in lost {
            let print = fingerprint(SEND, &press.payload(&id));
            // The host may have forgotten the command by now, and would post the message twice.
            if self.crew_ui.rooms.sent_as(print, now_ms()).is_some() {
                self.send_press(&id, press);
            } else {
                self.press_failed(&id, press, NOT_ANSWERED);
            }
        }
        any
    }

    /// The words come back to the box, as those of a message that did not go do, and it is said why.
    fn press_failed(&mut self, id: &str, press: Press, why: &str) {
        let words = self.addressed(id, &press.text, &press.mentions);
        self.give_press_back(id, words, press.text);
        self.crew_ui.rooms.group_mut(id).error = Some(why.to_owned());
        self.say_not_sent(id, why);
    }

    /// The words of `message` for the box. A card's do not say who gets them.
    pub(in crate::crew) fn words_for_box(&self, id: &str, message: &Message) -> String {
        if message.of_ai() && split(&message.text).0.is_none() {
            self.addressed(id, &message.text, &message.mentions)
        } else {
            message.text.clone()
        }
    }

    /// `text` with the names of who gets it before it, without those it has.
    fn addressed(&self, id: &str, text: &str, mentions: &[String]) -> String {
        let Some(group) = self.shown_group(id) else { return text.to_owned() };
        let people = self.group_people(&group);
        let said = crew_mentions::shown(text, &people).1;
        let missing = people.iter().filter(|m| mentions.contains(&m.id) && !said.iter().any(|(_, named)| named.id == m.id));
        missing.map(|m| format!("@{} ", m.name)).chain([text.to_owned()]).collect()
    }
}

#[cfg(test)]
#[path = "group_press_tests.rs"]
mod tests;
