//! A chat that goes on in another one, because its member goes on with another
//! AI. That one is told what was said before, so what the user wrote and what
//! tools gave counts there too.

use super::{Chat, Held};
use crate::crew::model::CrewState;
use crate::crew::place::Place;

impl Held {
    /// Hands what is here of a chat that is over to the new one of the same
    /// member at the same place. Call it before the new one is noted.
    pub(super) fn hand_on(&mut self, crew: &CrewState) {
        let personal = crew.members.iter().filter_map(|member| {
            let chat = member.chat_id.as_deref()?;
            Some((chat, &member.id, member.created_at, Place::Personal))
        });
        let placed = crew.place_chats.iter().filter(|chat| chat.is_open());
        let placed = placed.map(|chat| {
            let id = chat.chat_id.as_str();
            (id, &chat.member_id, chat.hire, chat.place.clone())
        });
        for (new, member, hire, place) in personal.chain(placed) {
            if self.chats.contains_key(new) {
                continue;
            }
            let over = crew.place_chats.iter().filter(|old| {
                let is_its = old.member_id == *member && old.hire == hire && old.place == place;
                let here = self.chats.get(&old.chat_id);
                is_its && here.is_some_and(|here| here.goes_on_in.is_none())
            });
            let last = over.filter(|old| old.ended_at.is_some());
            let last = last.max_by_key(|old| old.ended_at);
            let Some(old) = last.and_then(|old| self.chats.get_mut(&old.chat_id)) else {
                continue;
            };
            let chat = std::mem::take(old);
            old.goes_on_in = Some(new.to_string());
            self.chats.insert(new.to_string(), chat);
        }
    }
}
