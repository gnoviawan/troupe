//! Where each chat of the crew shows. A teammate has their own chat with the user and one more for
//! every group they work in (`model::crew_places`), and only the first is in a list. So a notice,
//! a count, a request and a link ask here which page a chat belongs to, and what it is called.
//!
//! A host that names no chat per group leaves all of this as it was: every chat is a teammate's own.

use model::crew::{CrewMemberView, CrewPage, WorkspaceMode};
use model::crew_activity::PAST;
use model::crew_groups::CrewGroupView;
use model::crew_places::{Place, Seat};
use model::crew_requests::ApprovalRequest;
use model::crew_rooms::{Room, Turn, TurnState};

use crate::new_chat::QuickView;
use crate::{Route, State};

/// The page where a chat of the crew is read and answered.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Way {
    /// The group's conversation.
    Group(String),
    /// The teammate's own chat.
    Member(String),
    /// The chat by itself: its group is deleted, or it is for no group.
    Alone(String),
}

/// Whether a turn of this conversation made the request, and so shows it.
pub(super) fn made_in(room: &Room, r: &ApprovalRequest) -> bool {
    room.turns().any(|turn| turn.asked_for(r))
}

impl State {
    /// The group a chat belongs to, while that group exists.
    pub(super) fn chat_group(&self, chat: &str) -> Option<&CrewGroupView> {
        self.group_named(self.crew.seat(chat)?.place.group()?)
    }

    /// Where a chat is read. None for one that is not the crew's.
    pub(super) fn way_to_chat(&self, chat: &str) -> Option<Way> {
        let seat = self.crew.seat(chat).filter(Seat::on_crew)?;
        if let Some(group) = seat.place.group().and_then(|id| self.group_named(id)) {
            return Some(Way::Group(group.id.clone()));
        }
        Some(match seat.member.filter(|_| seat.is_personal()) {
            Some(member) => Way::Member(member.id.clone()),
            None => Way::Alone(chat.to_owned()),
        })
    }

    /// Open the page a chat of the crew is read on, in the workspace on screen. False when the
    /// chat is not the crew's.
    pub(crate) fn open_chat_in_place(&mut self, chat: &str) -> bool {
        let Some(way) = self.way_to_chat(chat) else { return false };
        self.go_to_chat(&way);
        true
    }

    pub(super) fn go_to_chat(&mut self, way: &Way) {
        match way {
            Way::Group(id) => self.open_group_here(id),
            Way::Member(id) => self.open_member_here(id),
            Way::Alone(chat) => self.open_chat_alone(chat),
        }
    }

    /// Show a chat that no page of the crew holds, to read and answer. It is no tab: Code's tabs
    /// are in the workspace record, which other devices share.
    pub(super) fn open_chat_alone(&mut self, chat: &str) {
        log::info!("[crew.places] open {chat} by itself", chat = model::log_ids::redact_session_id(chat));
        self.chat_open_asked(chat);
        self.load_freed_chat(chat);
        if self.crew.mode == WorkspaceMode::Crew {
            self.open_crew_page(CrewPage::Chat {
                session_id: chat.to_owned(),
            });
            return;
        }
        // A member's chat still on its way must not take the place of what the user opened now.
        self.crew_ui.code_open = None;
        self.leave_ssh_workspace_if_open();
        self.route = Route::Workspace;
        self.crew_ui.code_tabs.chat_over(chat, self.new_chat.quick.as_ref());
        self.new_chat.quick = Some(QuickView::Chat(chat.to_owned()));
        self.close_drawer_raw();
    }

    /// A chat that stopped while it was off screen has lost its messages here. One that kept them
    /// needs no agent to be read.
    pub(super) fn load_freed_chat(&mut self, chat: &str) {
        if !self.session.chat.acp.messages.contains_key(chat) {
            self.open_stopped_chat(chat);
        }
    }

    /// Who asks and where, for a notice: "Raka in Shop team". None for a teammate's own chat,
    /// whose name is theirs, and for a chat that is not the crew's.
    pub(crate) fn crew_chat_name(&self, chat: &str) -> Option<String> {
        let seat = self.crew.seat(chat)?;
        let place = self.place_words(&seat)?;
        Some(format!("{} {place}", seat.name.unwrap_or(PAST)))
    }

    /// The title of a chat that is in no list: "Raka's work in Shop team".
    pub(crate) fn work_title(&self, chat: &str) -> Option<String> {
        let seat = self.crew.seat(chat)?;
        // Until the chat that takes over is here, this one is still theirs.
        let place = self.place_words(&seat).filter(|_| !self.goes_on_elsewhere(chat))?;
        let what = if seat.place == Place::Earlier { "chat" } else { "work" };
        Some(format!("{}'s {what} {place}", seat.name.unwrap_or(PAST)))
    }

    fn place_words(&self, seat: &Seat<'_>) -> Option<String> {
        Some(match seat.place {
            Place::Personal => return None,
            Place::Earlier => "from before".to_owned(),
            Place::Group(id) => {
                let name = self.group_named(id).map(|group| group.name.as_str());
                format!("in {}", name.unwrap_or("a deleted group"))
            }
            Place::Teammates => "for teammates".to_owned(),
            Place::Initiative => "on ideas".to_owned(),
        })
    }

    /// Whether this request waits in the member's own chat. One from their work in a group is that
    /// group's.
    pub(super) fn asks_in_own_chat(&self, r: &ApprovalRequest, member: &CrewMemberView) -> bool {
        !self.crew.only_to_read(&r.session_id)
            && self
                .crew_approval_member(r)
                .is_some_and(|m| m.id == member.id)
    }

    /// Whether a request is from a teammate's chat for this group. None when its chat is for no
    /// group, or the host does not say.
    pub(super) fn in_chat_of_group(&self, r: &ApprovalRequest, group: &str) -> Option<bool> {
        let seat = self.crew.seat(&r.session_id)?;
        (!seat.is_personal()).then_some(seat.place == Place::Group(group))
    }

    /// Whether a request waits in this chat for a group. It is drawn with its turn or by itself,
    /// so the turn needs no words that point to the chat.
    pub(super) fn asks_for_group(&self, chat: &str) -> bool {
        self.crew.only_to_read(chat)
            && self
                .crew_ui
                .approvals
                .pending()
                .any(|r| r.session_id == chat)
    }

    /// Whether the member of an old turn, which ran in their own chat, has a chat for the group now.
    /// What their own chat asks since is then not about that turn.
    pub(super) fn has_moved_to_group(&self, turn: &Turn) -> bool {
        let own = |chat: &str| self.crew.seat(chat).is_some_and(|seat| seat.is_personal());
        let theirs = |seat: Seat<'_>| seat.member.is_some_and(|m| m.id == turn.member_id);
        turn.chat_id.as_deref().is_some_and(own)
            && turn
                .group_id
                .as_deref()
                .is_some_and(|group| self.crew.chats_in(group).any(theirs))
    }

    /// The chats of a group that wait for something no turn on its page shows: a question whose
    /// turn is not loaded, or one asked after the turn. Chats with a request to approve are not
    /// here; `stray_requests` has those.
    pub(super) fn stray_chats<'a>(&'a self, group: &'a str) -> impl Iterator<Item = Seat<'a>> {
        let rooms = &self.crew_ui.rooms;
        let room = rooms.group(group).filter(|_| rooms.follows(group));
        self.crew.chats_in(group).filter(move |seat| {
            if !self.chat_needs_you(seat.chat, false) {
                return false;
            }
            let asked = self
                .crew_ui
                .approvals
                .pending()
                .any(|r| r.session_id == seat.chat);
            // A question that was answered here a moment ago counts as shown: the host still says
            // that the chat waits.
            let shown = room.is_some_and(|room| {
                let theirs = |turn: &&Turn| turn.chat_id.as_deref() == Some(seat.chat);
                room.room
                    .turns()
                    .filter(theirs)
                    .any(|turn| self.turn_needs(turn) || self.turn_answer(turn).is_some())
            });
            !asked && !shown
        })
    }

    /// Whether a group's conversation is what the user looks at, with nothing over it.
    pub(super) fn group_talk_on_screen(&self, group: &str) -> bool {
        let ui = &self.crew_ui;
        self.groups_on_screen().iter().any(|id| id == group)
            && !(self.in_crew() && super::shell::hiring(self))
            && ui.groups.about.as_deref() != Some(group)
            && self.work_in(group).is_none()
            && ui.rooms.group(group).is_some_and(|room| room.room.loaded)
    }

    /// Whether what this chat asks is on screen: in its group's conversation, or in the chat itself.
    pub(super) fn asks_on_screen(&self, chat: &str) -> bool {
        self.work_on_screen() == Some(chat)
            || self
                .chat_group(chat)
                .is_some_and(|group| self.group_talk_on_screen(&group.id))
    }

    /// Whether a turn of a group's conversation on screen asked this. The chat can be the
    /// teammate's own, so the turn says which group it is. The chat can hear of its request before
    /// the ledger does: then it is the turn that works there now.
    pub(super) fn asked_in_group_on_screen(&self, chat: &str, asked: &str) -> bool {
        let listed = self.crew_ui.approvals.requests.iter().find(|r| r.request_id == asked);
        self.groups_on_screen().iter().filter(|id| self.group_talk_on_screen(id)).any(|id| match listed {
            Some(request) => self.request_group(request).as_ref() == Some(id),
            None => self.crew_ui.rooms.group(id).is_some_and(|room| {
                room.room.turns().any(|turn| turn.state == TurnState::Running && turn.chat_id.as_deref() == Some(chat))
            }),
        })
    }
}

#[cfg(test)]
#[path = "places_tests.rs"]
mod tests;
