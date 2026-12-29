//! What was written in Telegram and nobody has seen in Troupe yet. While there is some, the
//! teammates that know of it ask first, so this window says that it was seen only when a person is
//! here: they pressed something, used a key or sent something after the words came, or opened the
//! talk with that press, and then its end was in view. An open window alone says nothing, though it
//! marks the talk as read (`rail_read`, `group_read`).

use std::collections::BTreeMap;

use model::crew_rooms;
use model::crew_talks::{Talk, UnseenTalk};
use rune::El;
use serde_json::{Value, json};
use troupe_protocol::ws::WsError;

use super::about::member_chat_id;
use super::members::Call;
use super::rooms::RoomCall;
use crate::State;
use crate::sync::Pending;

/// The wait before each time a look that did not get through goes again, in seconds.
const AGAIN: [f64; 3] = [1.0, 5.0, 15.0];
/// How long the end of the talk is in view before it was looked at, in seconds.
const LOOKED: f64 = 0.25;

#[derive(Clone, Copy, Debug, PartialEq)]
enum Look {
    /// Nobody was here since the words came.
    Nobody,
    /// A person is here. The end of the talk is in view since then.
    Here(Option<f64>),
    /// They saw it, and the host has not answered that. How often it went before.
    Sent(usize),
    /// It did not get through and goes again then, once a tick has set the time.
    Again(usize, Option<f64>),
    /// The host has it, or it went too often.
    Over,
}

/// The talks with such words, and what this window knows of each.
#[derive(Default)]
pub(crate) struct Looks(BTreeMap<Talk, (i64, Look)>);

impl Looks {
    /// A `groups` frame. More words in a talk begin anew.
    pub fn told(&mut self, value: &Value) {
        let rows = value.get("unseen").and_then(Value::as_array).into_iter().flatten();
        let rows = rows.filter_map(|row| serde_json::from_value::<UnseenTalk>(row.clone()).ok());
        let before = std::mem::take(&mut self.0);
        self.0 = rows
            .map(|UnseenTalk { talk, rev }| {
                let same = before.get(&talk).copied().filter(|(known, _)| *known == rev);
                (talk, same.unwrap_or((rev, Look::Nobody)))
            })
            .collect();
    }

    /// The link was replaced: what is on screen can be old, so it takes a person anew. A look that
    /// was not answered goes again.
    pub fn relink(&mut self) {
        for (_, look) in self.0.values_mut() {
            *look = match *look {
                Look::Here(_) => Look::Nobody,
                Look::Sent(_) => Look::Again(0, None),
                same => same,
            };
        }
    }

    /// A person did something in this window.
    pub fn person_is_here(&mut self) {
        for (_, look) in self.0.values_mut().filter(|(_, look)| *look == Look::Nobody) {
            *look = Look::Here(None);
        }
    }

    /// Whether a sign of a person would change something.
    fn waits(&self) -> bool {
        self.0.values().any(|(_, look)| *look == Look::Nobody)
    }
}

/// Notes a press anywhere in the window, while that matters.
pub(crate) fn watched(s: &State, root: El) -> El {
    if !s.crew_ui.rooms.looks.waits() {
        return root;
    }
    root.on_any_press(|s: &mut State, _, _: rune::PointerEvent, _: &mut rune::Tx| s.crew_ui.rooms.looks.person_is_here())
}

impl State {
    /// The chat that is `talk` now, when it is a teammate's own.
    fn chat_of_talk(&self, talk: &Talk) -> Option<String> {
        let Talk::Member(id) = talk else { return None };
        member_chat_id(self, self.crew.members.iter().find(|m| m.id == *id)?)
    }

    /// Whether `talk` is on screen, with what was said in it.
    pub(super) fn talk_on_screen(&self, talk: &Talk) -> bool {
        match talk {
            Talk::Group(id) => self.group_talk_on_screen(id),
            Talk::Member(_) => self.chat_of_talk(talk).is_some_and(|chat| self.session.chat.loaded.contains(&chat) && self.viewing().contains(&chat)),
        }
    }

    /// Whether `talk` can be opened: its teammate or group is there.
    pub(super) fn talk_opens(&self, talk: &Talk) -> bool {
        match talk {
            Talk::Group(id) => self.group_named(id).is_some(),
            Talk::Member(id) => self.crew.members.iter().any(|m| m.id == *id),
        }
    }

    pub(super) fn open_talk(&mut self, talk: &Talk) {
        match talk {
            Talk::Group(id) => self.open_group_here(id),
            Talk::Member(id) => self.open_member_here(id),
        }
    }

    /// Whether the end of `talk` is in view, in front, with nothing over it.
    fn end_in_view(&self, talk: &Talk) -> bool {
        let key = match talk {
            Talk::Group(id) => Some(crew_rooms::scope(id)),
            Talk::Member(_) => self.chat_of_talk(talk),
        };
        self.window_watched()
            && !self.session.strips.overlay_drawn.get()
            && self.talk_on_screen(talk)
            && key.is_some_and(|key| !self.session.chat.reader.is_away(&key))
    }

    /// Tells the host which talks a person looked at. The time is when to look again.
    pub(crate) fn crew_unseen_tick(&mut self, now: f64) -> Option<f64> {
        if self.crew_ui.rooms.looks.0.is_empty() || self.session.status != client::link::Status::Live {
            return None;
        }
        let mut wake: Option<f64> = None;
        let mut due: Vec<(Talk, i64, usize)> = Vec::new();
        let mut looks = std::mem::take(&mut self.crew_ui.rooms.looks);
        for (talk, (rev, look)) in &mut looks.0 {
            let at = match look {
                Look::Here(since) if self.end_in_view(talk) => *since.get_or_insert(now) + LOOKED,
                Look::Here(since) => {
                    *since = None;
                    continue;
                }
                Look::Again(tries, at) => *at.get_or_insert(now + AGAIN[*tries]),
                Look::Nobody | Look::Sent(_) | Look::Over => continue,
            };
            if now < at {
                wake = Some(wake.map_or(at, |wake| wake.min(at)));
                continue;
            }
            let tries = if let Look::Again(tries, _) = look { *tries + 1 } else { 0 };
            *look = Look::Sent(tries);
            due.push((talk.clone(), *rev, tries));
        }
        self.crew_ui.rooms.looks = looks;
        for (talk, rev, tries) in due {
            let payload = json!(UnseenTalk { talk: talk.clone(), rev });
            let call = RoomCall::Seen { talk, rev, tries };
            self.raw_call_with("crew_talk_seen", payload, |_| Pending::Crew(Call::Room(call, 0)));
        }
        wake
    }

    /// The host's answer. Its next `groups` frame does not have the talk any more.
    pub(super) fn talk_seen_answered(&mut self, talk: &Talk, rev: i64, tries: usize, result: &Result<Option<Value>, WsError>) {
        let Some((_, look)) = self.crew_ui.rooms.looks.0.get_mut(talk).filter(|known| **known == (rev, Look::Sent(tries))) else { return };
        // A device that may only look, or may not approve, is refused each time.
        *look = if result.is_ok() || tries == AGAIN.len() { Look::Over } else { Look::Again(tries, None) };
    }
}

#[cfg(test)]
#[path = "unseen_tests.rs"]
mod tests;
