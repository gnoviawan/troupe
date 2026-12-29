//! One thing rings on the phone for what happened, and nothing is lost.
//!
//! Somebody who wrote there looks there. So the push for an answer to them, for
//! a request that came up in it, or for a job they began there is held back
//! ([`rings_for`]) until the messenger brought it. When it cannot, or did not
//! within [`HOLDS_FOR_MS`], the push goes after all.
//!
//! For everything else the push goes at once. When a phone gets one, that is
//! noted, and what the messenger tells of it later comes without a sound
//! ([`cause`]). Where no phone gets pushes, the messenger rings.
//!
//! What is held back is in memory only: a push that is five minutes old is not
//! sent any more anyway.

use std::sync::Arc;
use std::time::Duration;

use parking_lot::Mutex;
use tokio::sync::Notify;

use super::link::Messenger;
use super::routing::To;
use super::store::{self, MessengerStore, ReadUpTo};
use super::{installed, news, now};
use crate::crew::requests::RequestState;
use crate::crew::rooms::{self, began_on_phone, chat_turn_of, RoomsEngine};
use crate::web::push::events::{self, Event, Kind};
use crate::web::push::phones;

/// So long the messenger has to bring what a push would have said.
const HOLDS_FOR_MS: i64 = 30_000;
/// What the event is about is recorded a moment after it.
const RECORDED_WITHIN_MS: i64 = 1_000;
/// Between two looks at what is held back.
const SOON: Duration = Duration::from_millis(if cfg!(test) { 20 } else { 1_000 });

/// The pushes that wait for the messenger.
#[derive(Default)]
pub(super) struct Rings {
    held: Mutex<Vec<Held>>,
    has_more: Notify,
}

struct Held {
    event: Event,
    /// Who it is from.
    to: To,
    /// What the person has read once they read it in Troupe.
    seen: Option<ReadUpTo>,
    /// It has news of a job, and not of a turn or a request.
    is_of_job: bool,
    since: i64,
}

/// What becomes of a push that is held back.
enum Next {
    Waits,
    /// The person knows it, or it is over.
    Over,
    Goes,
}

impl Rings {
    fn has_any(&self) -> bool {
        !self.held.lock().is_empty()
    }

    /// Sends all that is held back: the messenger tells nothing any more.
    pub(super) fn release(&self) {
        let all = std::mem::take(&mut *self.held.lock());
        for one in all {
            events::push(one.event);
        }
    }
}

/// Whether the messenger rings for `event`, so that no push goes now. This runs
/// after every turn of every chat, so it asks first whether anybody is there.
pub(crate) fn rings_for(event: &Event) -> bool {
    let Some(messenger) = installed() else {
        return false;
    };
    takes(&messenger, event).unwrap_or_else(|error| {
        log::error!("[crew-messenger] a push does not wait: {error:?}");
        false
    })
}

fn takes(messenger: &Messenger, event: &Event) -> store::Result<bool> {
    if !messenger.has_person()? {
        return Ok(false);
    }
    let (Some(rooms), Some(chat)) = (rooms::installed(), event.chat.as_deref()) else {
        return Ok(false);
    };
    let Some(to) = news::whose(&rooms, chat) else {
        return Ok(false);
    };
    let job = news::job_of(&rooms, &event.id);
    let is_from_there = match &job {
        Some(job) => began_on_phone(job.goes_on_from()),
        None => {
            let works_for = chat_turn_of(chat);
            began_on_phone(&event.id) || works_for.is_some_and(|turn| began_on_phone(&turn))
        }
    };
    if !is_from_there || !messenger.is_on()? {
        note(messenger, event)?;
        return Ok(false);
    }
    let held = Held {
        event: event.clone(),
        seen: rooms.told_up_to(chat, to.group()),
        to,
        is_of_job: job.is_some(),
        since: now(),
    };
    messenger.rings.held.lock().push(held);
    messenger.rings.has_more.notify_one();
    Ok(true)
}

/// Notes that a push for `event` goes, when a phone gets it.
fn note(messenger: &Messenger, event: &Event) -> store::Result<()> {
    match messenger.store() {
        Ok(store) if phones::gets(event) => store.note_pushed(&event.id, now()),
        _ => Ok(()),
    }
}

/// The event that what was posted as `id` tells of, if it can be one.
pub(super) fn cause(id: &str) -> Option<&str> {
    let (what, event) = id.split_once(':')?;
    let is_told = matches!(what, "answer" | "ask" | "end") || what == news::NEWS;
    // One line for all that asks in groups that keep to themselves.
    is_told.then(|| event.strip_prefix("private:").unwrap_or(event))
}

/// Looks after what is held back. Never ends by itself.
pub(super) async fn run(messenger: Arc<Messenger>) {
    loop {
        if messenger.rings.has_any() {
            go_round(&messenger);
            tokio::time::sleep(SOON).await;
        } else {
            messenger.rings.has_more.notified().await;
        }
    }
}

fn go_round(messenger: &Messenger) {
    let (Ok(store), Some(rooms)) = (messenger.store(), rooms::installed()) else {
        return messenger.rings.release();
    };
    let is_on = messenger.is_on().unwrap_or(false);
    let all = std::mem::take(&mut *messenger.rings.held.lock());
    for one in all {
        let next = one.next(store, &rooms, is_on).unwrap_or_else(|error| {
            log::error!("[crew-messenger] a push waits no more: {error:?}");
            Next::Goes
        });
        match next {
            Next::Waits => messenger.rings.held.lock().push(one),
            Next::Over => {}
            Next::Goes => {
                if let Err(error) = note(messenger, &one.event) {
                    log::error!("[crew-messenger] a push is not noted: {error:?}");
                }
                events::push(one.event);
            }
        }
    }
}

impl Held {
    fn next(
        &self,
        store: &MessengerStore,
        rooms: &RoomsEngine,
        is_on: bool,
    ) -> store::Result<Next> {
        let waited = now() - self.since;
        let is_read = || self.seen.as_ref().is_some_and(|seen| rooms.has_read(seen));
        let is_over = || waited >= RECORDED_WITHIN_MS && self.is_over(rooms);
        if self.has_arrived(store)? || is_read() || is_over() {
            return Ok(Next::Over);
        }
        // Not either when the clock was set back.
        let may_wait = is_on && (0..HOLDS_FOR_MS).contains(&waited);
        Ok(if may_wait { Next::Waits } else { Next::Goes })
    }

    fn is_asked(&self) -> bool {
        !self.is_of_job && self.event.kind != Kind::TurnFinished
    }

    /// Whether the messenger brought it.
    fn has_arrived(&self, store: &MessengerStore) -> store::Result<bool> {
        let id = &self.event.id;
        if self.is_asked() {
            let ask = store.arrived_at(id)?;
            return Ok(ask.is_some() || store.arrived_at(&format!("private:{id}"))?.is_some());
        }
        let wrote = store.wrote_since(self.since - 1)?;
        Ok(wrote.iter().any(|who| To::of_key(who).is_beside(&self.to)))
    }

    /// Whether what was asked is answered already, by the person or a rule.
    fn is_over(&self, rooms: &RoomsEngine) -> bool {
        if !self.is_asked() {
            return false;
        }
        let (id, chat) = (&self.event.id, self.event.chat.as_deref());
        if self.event.kind == Kind::PermissionNeeded {
            let ledger = &rooms.crew_store().requests;
            return ledger.read(|all, _| {
                let mut over = all.iter().filter(|one| one.state != RequestState::Pending);
                over.any(|one| one.request_id == *id)
            });
        }
        let questions = rooms.screens().question_rendezvous();
        let Some((questions, chat)) = questions.zip(chat) else {
            return false;
        };
        let waits = questions.pending_requests(chat);
        !waits.iter().any(|one| one["questionId"] == id.as_str())
    }
}
