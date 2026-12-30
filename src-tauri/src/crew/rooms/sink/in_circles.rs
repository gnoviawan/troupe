//! The steps of the members' turns, for a member that goes in circles
//! ([`crate::crew::circles`]).

use super::RoomsSink;
use crate::web::sink::AcpEvent;

impl RoomsSink {
    /// See [`super::super::RoomsEngine::person_adds`].
    pub(in crate::crew::rooms) fn begins_anew(&self, chat: &str) {
        self.circles.begins_anew(chat);
    }

    pub(super) fn hears_steps(&self, chat: &str, event: &AcpEvent) {
        let is_members = || {
            let engine = self.engine();
            engine.is_some_and(|engine| engine.is_member_chat(chat))
        };
        let has_helper = || !self.helpers_of(chat).is_empty();
        let Some(times) = self.circles.hears(chat, event, is_members, has_helper) else {
            return;
        };
        if let Some(engine) = self.engine() {
            engine.stop_in_circles(chat, times);
        }
    }
}
