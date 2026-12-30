//! A teammate's message box in the Crew workspace: the line that says who gets the words, and what
//! a chat that was closed does with them. The box is `ui::composer::talk`; a group's is
//! `group_composer`.

use model::crew::CrewMemberView;
use model::crew_box_words::{self as words, Chat};
use ui::composer::talk::{Strip, Talk};

use crate::State;
use crate::composer::Host;

impl State {
    /// What the box says for `member`, whose chat is `session`.
    pub(crate) fn crew_talk(&self, member: &CrewMemberView, session: &str) -> Talk {
        let acp = &self.session.chat.acp;
        let closed = acp
            .sessions
            .get(session)
            .is_some_and(|x| x.status == model::acp::types::SessionStatus::Closed)
            && !self.goes_on_elsewhere(session);
        let host = Host::Chat(session.to_owned());
        // The strip over the words says what a new topic waits for, and then nothing goes behind the turn.
        let state = if self.topic_next(&host) {
            Chat::Ready
        } else if crate::chat_docks::card_waits(self, session) {
            Chat::NeedsYou
        } else if self.chat_resuming_shown(session) {
            Chat::Opening
        } else if self.chat_reopening(session) {
            // Most reopen faster than a line can be read.
            Chat::Ready
        } else if closed && !crate::chat_notices::has_failed(self, session) {
            Chat::Closed
        } else if closed {
            // The failure over the words says what to do, and the line only who gets them.
            Chat::Ready
        } else if self.chat_busy(session) {
            Chat::Busy
        } else {
            Chat::Ready
        };
        let own = self.crew_home_member(session).is_some();
        Talk {
            name: member.name.clone(),
            strip: Strip {
                key: "crew-member-goes-to".to_owned(),
                faces: vec![super::member_view::avatar(
                    self,
                    member,
                    16.0,
                    ui::crew_face::Motion::Still,
                )],
                words: if own { words::chat(&member.name, state) } else { words::other_chat(&member.name, state) },
                failed: false,
            },
        }
    }

    /// A teammate's chat has no Resume button: what is sent opens it again, after a failure too.
    /// Called before the send, which then waits for the chat.
    pub(crate) fn reopen_for_send(&mut self, session: &str) {
        let waits =
            self.crew_member_for_chat(session).is_some() && self.chat_waits_for_resume(session);
        if waits && !self.chat_reopening(session) {
            log::info!("[crew] a message opens a closed chat again");
            self.session.chat.reader.dismissed_error.remove(session);
            self.resume_stopped_chat(session);
        }
    }
}

#[cfg(test)]
#[path = "message_box_tests.rs"]
mod tests;
