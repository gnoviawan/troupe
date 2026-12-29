//! Work outside a group: in which of its member's chats a turn runs, who has
//! the member ask first there, and what the member's own chat hears of work the
//! member began by itself.
//!
//! What one member hands another never runs in the chat a person writes in. It
//! runs in the chat the asked member has for its teammates, or in the one for
//! its own ideas when a member began the work by itself. The answers come back
//! to the chat that asked.

use std::collections::BTreeSet;
use std::future::Future;

use super::in_chat::{AsksFor, WorkFor};
use super::{hire, log_turn, now, target, RoomsEngine, Turn};
use crate::acp::orchestrator::SubagentApprovals;
use crate::acp::provider_errors::WENT_IN_CIRCLES;
use crate::crew::place::Place;
use crate::crew::rooms::installed;
use crate::crew::rooms::model::{Cause, End, TurnState, OWN_HOP_CAP};
use crate::crew::rooms::sink::{How, Over};

/// Members by id and hire: all that a piece of work came through before it got
/// to the one who does it.
pub(crate) type Askers = BTreeSet<(String, i64)>;

impl RoomsEngine {
    /// Which of its member's chats `turn` runs in. Work of a group stays there,
    /// and so does work a member began by itself. Any other hand-off goes to
    /// the asked member's chat for its teammates. A turn that goes on with an
    /// earlier one runs where that one ran.
    pub(super) fn place_for(&self, turn: &Turn) -> rusqlite::Result<Place> {
        let mut turn = turn.clone();
        loop {
            if let Some(id) = turn.group_id {
                return Ok(Place::Group { id });
            }
            let before = match turn.cause {
                Cause::Handoff => return self.place_of_hand_off(&turn),
                Cause::Message => return Ok(self.ran_in(&turn).unwrap_or_default()),
                Cause::Replies | Cause::Continue => turn.from_turn_id,
                Cause::Cap => Some(turn.request_id),
            };
            let before = before.map(|id| self.store.turn(&id)).transpose()?;
            let Some(before) = before.flatten() else {
                return Ok(Place::Personal);
            };
            if let Some(place) = self.ran_in(&before) {
                return Ok(place);
            }
            turn = before;
        }
    }

    fn place_of_hand_off(&self, turn: &Turn) -> rusqlite::Result<Place> {
        let asker = turn.from_turn_id.as_deref();
        let asker = asker.map(|id| self.store.turn(id)).transpose()?.flatten();
        let from_ideas = asker.and_then(|asker| self.ran_in(&asker)) == Some(Place::Initiative);
        // Also one that began in a personal chat, before ideas had their own.
        let is_alone = from_ideas || self.outside_groups(turn)? == WorkFor::Alone;
        Ok(if is_alone {
            Place::Initiative
        } else {
            Place::Teammates
        })
    }

    /// What the chat that took `turn`, which is in no group, is for.
    fn ran_in(&self, turn: &Turn) -> Option<Place> {
        let place = self.crew.place_of(turn.chat_id.as_deref()?)?;
        place.group().is_none().then_some(place)
    }

    /// Who of `askers` has the member ask first who works for them. What one
    /// hands over is never done with fewer questions than it would raise at
    /// home. One who was let go asks.
    pub(super) fn who_asks(&self, askers: &Askers) -> Option<AsksFor> {
        let crew = self.crew.state();
        askers.iter().find_map(|(id, hired)| {
            let member = crew.member(id).filter(|member| hire(member) == *hired);
            let Some(member) = member else {
                return Some(AsksFor::Unknown);
            };
            let asks = member.approvals != SubagentApprovals::AllowAll;
            asks.then(|| AsksFor::Teammate(member.name.clone()))
        })
    }

    /// Keeps a row for the work that the member of `chat` began by itself with
    /// the turn `root`, so that its own chat hears of it. Answers the row's id;
    /// `None` when `chat` is no hired member's or the row was not saved.
    fn note_own_work(&self, chat: &str, root: &str) -> Option<String> {
        let member = self.crew.member_working_in(chat)?;
        // A hand-off of that turn may have made the row already.
        let _active = self.active.lock();
        let noted = self.store.own_turn(chat, root).and_then(|known| {
            if known.is_some() {
                return Ok(known);
            }
            let Ok(member) = target(&self.crew.state(), &member.id) else {
                return Ok(None);
            };
            let store = &self.store;
            let opened = store.open_own_turn(member, chat, root, OWN_HOP_CAP, now());
            opened.map(Some)
        });
        match noted {
            Ok(turn) => turn.map(|turn| turn.id),
            Err(error) => {
                log::warn!("[crew-rooms] that a member began something was not saved: {error}");
                None
            }
        }
    }

    /// The work of [`Self::note_own_work`] is over.
    async fn own_work_ended(&self, id: &str, chat: &str, over: Option<Over>) {
        let end = match over {
            Some(Over {
                turn,
                how: How::Done,
            }) => End::Done(self.reply(chat, turn).await),
            Some(Over {
                how: How::Cancelled,
                ..
            }) => End::Stopped,
            Some(Over {
                how: How::InCircles,
                ..
            }) => End::Failed(WENT_IN_CIRCLES),
            _ if self.is_shutting_down() => End::Failed("host_stopped"),
            _ => End::Failed("turn_failed"),
        };
        let said = match &end {
            End::Done(Some(text)) => Some(text.clone()),
            _ => None,
        };
        let saved = self
            .store
            .finish(id, TurnState::Running, end, now())
            .and_then(|ended| match (ended, said) {
                // The queue ended it first, as it does when it handed work off.
                (None, Some(text)) => self.store.add_text(id, &text),
                (ended, _) => Ok(ended),
            });
        match saved {
            Ok(Some(turn)) => log_turn("ended", &turn),
            Ok(None) => {}
            Err(error) => log::warn!("[crew-rooms] the end of turn {id} was not saved: {error}"),
        }
        self.wake();
    }
}

/// Follows the work that the member of `chat` began by itself with the turn
/// `root` until it is over, however many turns the host goes on with it for, and
/// keeps what came of it for the member's own chat. Answers whether a person
/// stopped it; `None` when it failed or nobody can tell. Call it when the chat
/// has the turn.
pub(crate) fn own_work_in(
    chat: &str,
    root: &str,
) -> impl Future<Output = Option<bool>> + Send + 'static {
    let followed = installed().map(|rooms| {
        let ends = rooms.sink.end_of(chat, root);
        let noted = rooms.note_own_work(chat, root);
        (rooms, ends, noted)
    });
    let chat = chat.to_string();
    async move {
        let (rooms, ends, noted) = followed?;
        let over = ends.await.ok();
        let how = over.as_ref().map(|over| over.how);
        if let Some(id) = noted {
            rooms.own_work_ended(&id, &chat, over).await;
        }
        match how? {
            How::Done => Some(false),
            How::Cancelled => Some(true),
            How::Failed | How::InCircles | How::MoveFailed => None,
        }
    }
}
