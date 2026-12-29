//! "Do it like this from now on": a press beside Copy on the last answer, for somebody who does not
//! know that a teammate can be told so. It sends that sentence as the person's own message, and what
//! comes of it stands under the next answer.

use model::acp::Event;
use model::acp::types::{Role, SessionStatus};
use model::crew_posts::turn_id;
use model::crew_rooms::{Turn, TurnState, scope_group};
use rune::{El, row};
use serde_json::{Value, json};
use theme::Tokens;
use theme::icons as i;
use troupe_protocol::ws::WsError;
use ui::markdown::Taught;
use ui::{IconActionButton, IconActionSize};

use super::remembered::steered;
use super::rooms::{RoomCall, send_payload, words};
use super::routine_commands::fingerprint;
use super::talk::{self, Look, Said};
use crate::State;

const SEND: &str = "crew_group_send";
const PRESS: &str = "Do it like this from now on";

/// Who hears it.
enum To {
    /// The teammate whose own chat it is.
    Alone,
    Group { group: String, member: String, name: String },
}

impl State {
    /// Whether the teammate writes down what the person wants: learning is on, and nothing keeps this
    /// device from changing their skills.
    fn learns(&self, member: &str) -> bool {
        let list = &self.crew_ui.skills.list;
        let live = self.session.status == client::link::Status::Live;
        live && !self.skills_locked() && list.learns(member) == Some(true) && !list.unreadable(member)
    }

    /// Whether something came of the turn already: then the press would ask for it again.
    fn left_a_skill(&self, chat: &str, turn: &str) -> bool {
        let list = &self.crew_ui.skills.list;
        !list.changes_of(chat, turn, |_| true).is_empty() || !list.offers_of(chat, turn, |_| true).is_empty()
    }

    /// Who hears a press on the message `id` of the talk `talk`, a chat or a group's scope. None when it
    /// is not the last answer of somebody who can learn from it.
    fn taught_by(&self, talk: &str, id: &str) -> Option<To> {
        if let Some(group) = scope_group(talk) {
            return self.group_taught_by(group, id);
        }
        let acp = &self.session.chat.acp;
        let messages = acp.messages.get(talk)?;
        messages.last().filter(|last| last.id == id && last.role == Role::Agent && !last.streaming)?;
        self.crew_home_member(talk).filter(|m| self.learns(&m.id))?;
        let session = acp.sessions.get(talk);
        let failed = session.is_some_and(|session| session.status == SessionStatus::Error || matches!(session.last_error, Some(Some(_))));
        if failed || session.is_some_and(model::acp::types::Session::turn_busy) || self.chat_needs_you(talk, false) {
            return None;
        }
        let asked = messages.iter().rfind(|message| message.role == Role::User && !steered(message));
        let turn = asked.and_then(|message| turn_id(&message.id))?;
        (!self.left_a_skill(talk, &turn)).then_some(To::Alone)
    }

    fn group_taught_by(&self, id: &str, turn: &str) -> Option<To> {
        let group = self.group_named(id).filter(|group| !group.archived)?;
        let room = self.crew_ui.rooms.group(id)?;
        if room.room.turns().any(Turn::open) || super::group_transcript::last_answer(room).as_deref() != Some(turn) {
            return None;
        }
        let turn = room.room.turn(turn).filter(|turn| turn.state == TurnState::Done && !self.turn_needs(turn))?;
        let member = self.crew.members.iter().find(|m| m.id == turn.member_id && group.members.contains(&m.id))?;
        let left = turn.chat_id.as_deref().zip(turn.chat_turn_id.as_deref()).is_some_and(|(chat, own)| self.left_a_skill(chat, own));
        let to = To::Group { group: id.to_owned(), member: member.id.clone(), name: member.name.clone() };
        (!left && self.learns(&member.id)).then_some(to)
    }

    /// Sends it as an ordinary message. The draft in the box stays.
    pub(crate) fn teach(&mut self, talk: &str, id: &str) {
        match self.taught_by(talk, id) {
            None => {}
            Some(To::Alone) => {
                log::info!("[crew.skills] a message that asks to do it like this goes to {talk}");
                self.start_auto_resume(talk);
                self.reopen_for_send(talk);
                self.acp_step(Event::SendPrompt(talk.to_owned(), format!("{PRESS}.")));
                // A chat that could not take it said so. The box has nothing of it to give back.
                self.session.composer.rejected = false;
            }
            Some(To::Group { group, member, name }) => {
                let said = format!("@{name} do it like this from now on.");
                let payload = send_payload(&group, &said, &[member], &[]);
                // The same words under a later answer are another message, also after a lost link.
                let print = fingerprint(SEND, &json!([id, payload]));
                self.room_command_as(print, SEND, payload, RoomCall::Taught(group));
            }
        }
    }

    /// The box of the group knows nothing of this message, so what went wrong is said in a notice.
    pub(super) fn group_taught(&mut self, group: &str, result: Result<Option<Value>, WsError>) {
        match result {
            Ok(value) => {
                self.crew_ui.rooms.group_mut(group).room.changed(&value.unwrap_or_default());
            }
            Err(error) => {
                self.note_view_only(&error);
                self.toast_error("Your message was not sent", &words(&error));
            }
        }
    }
}

/// Copy, with the press before it where there is one, so that Copy keeps its place.
pub(super) fn beside(s: &State, look: Look, said: Said<'_>, copy: El) -> El {
    if s.taught_by(said.session, said.id).is_none() {
        return copy;
    }
    let (session, id) = (said.session.to_owned(), said.id.to_owned());
    let glyph = rune::icon(&i::SPARKLES, talk::GLYPH).color(look.t.colors.muted_foreground);
    let press = talk::quiet_icon(look, format!("crew-teach-{id}"), PRESS, glyph).on_press(move |s: &mut State| s.teach(&session, &id));
    row().items_center().shrink_by(0.0).child(row().shrink_by(0.0).group_opacity(0.0, 1.0).child(press)).child(copy)
}

/// The same under the last answer in Code's transcript, on a desktop.
pub(crate) fn in_code(s: &State, session: Option<&str>) -> Option<Taught<State>> {
    let session = session?.to_owned();
    s.crew_home_member(&session)?;
    Some(std::rc::Rc::new(move |s: &State, t: &'static Tokens, id: &str| {
        s.taught_by(&session, id)?;
        let (session, id) = (session.clone(), id.to_owned());
        let button = IconActionButton::new(&i::SPARKLES, PRESS).size(IconActionSize::Sm).build(t).key(format!("crew-teach-{id}"));
        Some(button.on_press(move |s: &mut State| s.teach(&session, &id)))
    }))
}

/// The row under Copy in the sheet a long press opens on a phone.
pub(crate) fn sheet_row(s: &State, t: &'static Tokens, session: &str, id: &str) -> Option<El> {
    s.taught_by(session, id)?;
    let (session, id) = (session.to_owned(), id.to_owned());
    let line = ui::mobile::sheet_row(t, &i::SPARKLES, PRESS, false).key("message-sheet-teach");
    Some(line.on_press(move |s: &mut State| {
        s.close(crate::chat_select::MESSAGE_SHEET);
        s.teach(&session, &id);
    }))
}
