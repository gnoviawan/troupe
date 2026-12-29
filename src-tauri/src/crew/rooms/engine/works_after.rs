//! What happens around the rounds of a job: when the person hears of it.
//!
//! What follows a turn of a job is decided in one place
//! ([`decide`](crate::crew::rooms::works::decide)), and [`Telling`] is part of
//! that answer. While another round follows, neither a push nor the unread mark
//! says that a turn ended ([`tells_later`]). Once none does, the job sends both
//! ([`RoomsEngine::tell`]).

use std::time::Duration;

use parking_lot::Mutex;

use super::RoomsEngine;
use crate::crew::rooms::installed;
use crate::crew::rooms::works::{Telling, TurnEnd};
use crate::crew::store::now_ms;
use crate::web::push::events::{self, Event, Kind};

/// How long a push waits for somebody who sends it. A host that starts opens
/// the queue before it can send any.
const PUSH_WAITS_MS: u64 = 60 * 1000;
/// The time between two looks for that.
const PUSH_LOOKS: Duration = Duration::from_secs(2);

/// What the engine keeps for this module.
#[derive(Default)]
pub(super) struct After {
    /// The pushes that nobody took yet.
    unsent: Mutex<Vec<Event>>,
}

/// Whether the push and the unread mark of the turn that ends in `chat` now
/// wait: it is one that a job there hears of, and the job says what the person
/// is told ([`RoomsEngine::work_turn_over`]).
pub(crate) fn tells_later(chat: &str) -> bool {
    installed().is_some_and(|rooms| rooms.tells_later(chat))
}

impl RoomsEngine {
    fn tells_later(&self, chat: &str) -> bool {
        self.sink.is_held_back(chat, |root, by_person| {
            let works = self.store.open_works().unwrap_or_else(|error| {
                log::warn!("[crew-rooms] a turn is told without its work: {error}");
                Vec::new()
            });
            works
                .iter()
                .any(|work| work.chat_id == chat && work.hears_of(root, by_person))
        })
    }

    /// The person hears of the job in `chat`, or of its turn `turn` that ended
    /// as `how`: one push and one unread mark for all that was held back.
    pub(in crate::crew::rooms) fn tell(
        &self,
        chat: &str,
        turn: &str,
        telling: Telling,
        how: TurnEnd,
    ) {
        let place = self.crew.place_of(chat);
        let is_personal = place.is_none_or(|place| place.is_personal());
        let kind = match telling {
            Telling::Later => return,
            // The group shows it, and no other chat of a member is in a list.
            Telling::OfTheTurn if !is_personal => return,
            Telling::OfTheTurn => (how != TurnEnd::Stopped).then_some(Kind::TurnFinished),
            Telling::Over => Some(Kind::TurnFinished),
            Telling::Asks => Some(Kind::QuestionWaiting),
        };
        self.relay.tell_turn_end(chat);
        let Some(kind) = kind else {
            return;
        };
        let title = self.crew.place_title(chat);
        self.after.unsent.lock().push(Event {
            // Local notifications of the turn have the same id.
            id: turn.to_string(),
            host_id: None,
            state_dir: self.relay.push_state_dir(),
            chat: Some(chat.to_string()),
            chat_title: title.or_else(|| self.relay.saved_title(chat)),
            kind,
            created: now_ms(),
            excluded_device: None,
            permission: None,
        });
        self.send_pushes();
    }

    /// Sends what [`Self::tell`] has to push. Answers when to try again.
    pub(super) fn send_pushes(&self) -> Option<Duration> {
        let mut unsent = self.after.unsent.lock();
        if unsent.is_empty() {
            return None;
        }
        if events::has_listeners() {
            let all = std::mem::take(&mut *unsent);
            drop(unsent);
            all.into_iter().for_each(events::publish);
            return None;
        }
        let now = now_ms();
        unsent.retain(|event| now.saturating_sub(event.created) < PUSH_WAITS_MS);
        (!unsent.is_empty()).then_some(PUSH_LOOKS)
    }
}
