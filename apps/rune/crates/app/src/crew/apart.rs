//! A teammate's work apart from their talk with the person: what others asked of them outside a
//! group, and the ideas they began by themselves. Each has a chat of its own. The teammate's own
//! chat has one row for it (`apart_row`), which opens that chat to read, and the bar of that chat has
//! the way back (`apart_bar`).

use model::crew::CrewMemberView;
use model::crew_groups::CrewGroupView;
use model::crew_places::{Place, Seat};
use model::crew_rooms::{Cause, Turn};
use rune::{El, row, text};
use theme::Tokens;
use ui::{Button, ButtonSize, ButtonVariant};

use super::group_transcript::Page;
use super::handoffs::own_room;
use super::talk::Look;
use crate::State;

/// Whether a chat is for work apart from the talk with the person and from every group.
fn is_apart(seat: &Seat<'_>) -> bool {
    matches!(seat.place, Place::Teammates | Place::Initiative)
}

/// The turn of an idea that a teammate began by themselves.
fn began_alone(chat_turn: &str) -> bool {
    chat_turn.starts_with("idea-") && chat_turn.ends_with("-self")
}

impl State {
    /// This chat of a teammate, when it is one apart.
    pub(super) fn apart(&self, chat: &str) -> Option<Seat<'_>> {
        self.crew.seat(chat).filter(is_apart)
    }

    pub(super) fn apart_of<'a>(&'a self, member: &'a str) -> impl Iterator<Item = Seat<'a>> {
        self.crew.chats_of(member).filter(is_apart)
    }

    /// The chats apart of everybody whose own chat, or one of these, is on screen.
    fn apart_on_screen(&self) -> Vec<Seat<'_>> {
        if !self.crew.seats().any(|seat| is_apart(&seat)) {
            return Vec::new();
        }
        let shown = self.viewing();
        let own = |member: &CrewMemberView| shown.iter().any(|chat| member.chat_id.as_ref() == Some(chat));
        let on = |seat: &Seat<'_>| shown.contains(seat.chat) || seat.member.is_some_and(own);
        self.crew.seats().filter(is_apart).filter(on).collect()
    }

    /// Whether the page on screen counts what teammates hand to each other in such a chat.
    pub(super) fn counts_apart(&self) -> bool {
        !self.apart_on_screen().is_empty()
    }

    /// Whether it counts the ideas they began.
    pub(super) fn counts_own_ideas(&self) -> bool {
        self.apart_on_screen().iter().any(|seat| seat.place == Place::Initiative)
    }

    /// How many things this chat waits for: its requests, or one when it needs the person for
    /// something else. A question is there before the host's record of the chat says so.
    pub(crate) fn chat_waiting(&self, chat: &str) -> usize {
        match self.crew_ui.approvals.pending().filter(|r| r.session_id == chat).count() {
            0 => usize::from(self.chat_needs_you(chat, false) || self.has_question(chat)),
            asked => asked,
        }
    }

    /// Whether a question or a form of this chat stands open on this device.
    pub(super) fn has_question(&self, chat: &str) -> bool {
        let acp = &self.session.chat.acp;
        acp.pending_questions.values().any(|q| q.session_id == chat) || acp.pending_elicitations.values().any(|e| e.session_id == chat)
    }

    /// How many things wait in the chats a teammate has apart from their own.
    pub(super) fn waiting_apart(&self, member: &str) -> usize {
        self.apart_of(member).map(|seat| self.chat_waiting(seat.chat)).sum()
    }

    /// Whether they work in one of them.
    pub(super) fn works_apart(&self, member: &str) -> bool {
        self.apart_of(member).any(|seat| self.busy_in(seat.chat))
    }

    pub(super) fn busy_in(&self, chat: &str) -> bool {
        self.rail.live.activity.get(chat).is_some_and(|record| record.busy)
    }

    /// The chat apart in which a teammate handed this on. None when that was their own chat or a
    /// group's. The host lists no turn but the ones that were handed on, so for any other turn its
    /// request says where it is.
    pub(super) fn asked_apart(&self, turn: &Turn) -> Option<Seat<'_>> {
        let asker = turn.from_member_id.as_deref()?;
        let room = &self.crew_ui.rooms.group(&own_room(asker))?.room;
        if let Some(from) = turn.from_turn_id.as_deref().and_then(|id| room.turn(id)) {
            return self.apart(from.chat_id.as_deref()?);
        }
        let mut request = room.turns().filter(|other| other.request_id == turn.request_id && other.group_id.is_none());
        request.find_map(|other| {
            if other.cause == Cause::Handoff && other.member_id == asker {
                return self.apart(other.chat_id.as_deref()?);
            }
            let theirs = other.from_member_id.as_deref() == Some(asker);
            if theirs && other.from_chat_turn_id.as_deref().is_some_and(began_alone) {
                // The one that takes new work, when a change of AI left an older one behind.
                let ideas = |seat: &Seat<'_>| seat.place == Place::Initiative && seat.member.is_some_and(|m| m.id == asker);
                return self.crew.seats().filter(ideas).min_by_key(|seat| seat.ended);
            }
            None
        })
    }

    /// Stop what a teammate does in this chat.
    fn stop_apart(&mut self, chat: &str) {
        log::info!("[crew.places] stop the work in {chat}", chat = model::log_ids::redact_session_id(chat));
        self.acp_step(model::acp::Event::CancelPrompt(chat.to_owned()));
    }
}

/// What a teammate does who works in this chat, after their name.
pub(super) fn works_words(s: &State, chat: &str) -> &'static str {
    match s.apart(chat).map(|seat| seat.place) {
        Some(Place::Teammates) => "is working for teammates",
        Some(Place::Initiative) => "is working on an idea",
        _ => "is working",
    }
}

/// What stands under a chat that is only to read, where another has its message box, and Stop while
/// the teammate works there. That they work is said by the talk itself, and the way to the chat where
/// the user can write is in the page's bar (`apart_bar`). The group's page has both for work in a
/// group: it is a press on Back away, with Stop at the turn.
pub(crate) fn dock(s: &State, t: &'static Tokens, chat: &str, phone: bool) -> Vec<El> {
    let Some(seat) = s.crew.seat(chat) else { return Vec::new() };
    let look = Look::new(t, phone);
    // Somebody who left waits for nothing.
    let waits = seat.member.filter(|_| s.chat_waiting(chat) > 0);
    let stopped = s.chat_in_circles(chat).filter(|_| !s.job_tells_of_circles(chat));
    let read = || {
        let only = "You can only read this.";
        stopped.map_or_else(|| only.to_owned(), |(circles, member)| format!("{} {only}", circles.stopped(&member.name)))
    };
    let words = waits.map_or_else(read, |member| format!("{} needs you", member.name));
    let here = chat.to_owned();
    // Only what this device can see at work can be stopped from here.
    let stop = (is_apart(&seat) && s.chat_busy(chat) && s.groups_locked().is_none()).then(|| {
        Button::new("Stop")
            .variant(ButtonVariant::Secondary)
            .size(if phone { ButtonSize::Touch } else { ButtonSize::Xs })
            .build(t)
            .shrink_by(0.0)
            .key(format!("crew-apart-stop-{chat}"))
            .on_press(move |s: &mut State| s.stop_apart(&here))
    });
    let foot = row()
        .key("crew-apart-foot")
        .w_full()
        .min_h(if phone { 44.0 } else { 32.0 })
        .gap(8.0)
        .items_center()
        .child(text(words).font(look.small(400.0)).color(t.colors.muted_foreground).wrap().grow(1.0).min_w(0.0).role("status"))
        .children(stop);
    let limit = seat.member.and_then(|member| limit(s, t, chat, member, phone));
    limit.into_iter().chain([foot]).collect()
}

/// They asked each other as often as they may, and this chat is where the person hears of it.
fn limit(s: &State, t: &'static Tokens, chat: &str, member: &CrewMemberView, phone: bool) -> Option<El> {
    let room = s.crew_ui.rooms.group(&own_room(&member.id))?;
    let ends = |turn: &&Turn| turn.cause == Cause::Cap && turn.can_continue && turn.chat_id.as_deref() == Some(chat);
    let turn = room.room.turns().filter(ends).max_by_key(|turn| turn.created_at)?;
    let held = CrewGroupView::new(own_room(&member.id), member.name.clone(), Vec::new());
    Some(super::group_turn::limit(&Page::own(s, t, &held, room, phone), turn))
}

#[cfg(test)]
#[path = "apart_tests.rs"]
mod tests;
