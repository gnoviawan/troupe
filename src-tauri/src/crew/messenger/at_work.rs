//! What the person sees while somebody works for them: that somebody writes, for
//! two minutes, and after that a line with a button to stop it.
//!
//! Only while that is so. A turn that waits in a queue shows nothing, and
//! neither does one that waits for the person: then it is the person's turn.
//! One that waits for the limit of its AI says until when.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

use parking_lot::Mutex;
use tokio::sync::Notify;

use super::inbox::{at_limit, name};
use super::link::{plain, Messenger};
use super::routing::{is_gone, To};
use super::store::{self, About, MessengerStore, Parcel, PressFor, Say};
use super::{now, words, Button, Courier, Does, Failed, Out};
use crate::crew::rooms::{self, Own, RoomsEngine};

/// How often it is shown again: the messenger shows it for about 5 seconds.
const EVERY: Duration = Duration::from_millis(if cfg!(test) { 20 } else { 4_000 });
/// So often it is shown, which is two minutes.
const MOST: u32 = if cfg!(test) { 10 } else { 30 };
const LONG: Duration = Duration::from_secs(60);

/// The turns from the phone that somebody works on now.
#[derive(Default)]
pub(super) struct AtWork {
    turns: Mutex<HashMap<String, Turn>>,
    began: Notify,
}

struct Turn {
    to: To,
    /// So often it was shown.
    shown: u32,
}

impl AtWork {
    /// Somebody has the turn. Told again it changes nothing.
    pub(super) fn begins(&self, turn_id: &str, to: &To) {
        let turn = || Turn {
            to: to.clone(),
            shown: 0,
        };
        let mut turns = self.turns.lock();
        turns.entry(turn_id.to_string()).or_insert_with(turn);
        self.began.notify_one();
    }

    /// Nobody works on it now.
    pub(super) fn rests(&self, turn_id: &str) {
        self.turns.lock().remove(turn_id);
    }

    /// Forgets all that `is_known` does not know.
    pub(super) fn keep(&self, is_known: impl Fn(&str) -> bool) {
        self.turns.lock().retain(|turn, _| is_known(turn));
    }

    fn all(&self) -> Vec<(String, To)> {
        let turns = self.turns.lock();
        let all = turns.iter();
        all.map(|(id, turn)| (id.clone(), turn.to.clone()))
            .collect()
    }

    /// Counts that it is shown once more. `false` when that was often enough.
    fn is_shown(&self, turn_id: &str) -> bool {
        let mut turns = self.turns.lock();
        let Some(turn) = turns.get_mut(turn_id) else {
            return true;
        };
        turn.shown = turn.shown.saturating_add(1);
        turn.shown <= MOST
    }
}

/// The task that shows it, beside the one that sends.
pub(super) struct Shows {
    messenger: Arc<Messenger>,
    courier: Arc<dyn Courier>,
}

impl Shows {
    pub(super) fn new(messenger: Arc<Messenger>, courier: Arc<dyn Courier>) -> Self {
        Self { messenger, courier }
    }

    /// Never ends by itself.
    pub(super) async fn run(self) {
        loop {
            let pause = self.look().await.unwrap_or_else(|error| {
                log::error!("[crew-messenger] who works cannot be shown: {error:?}");
                LONG
            });
            if pause == LONG {
                tokio::select! {
                    () = self.messenger.queue.at_work.began.notified() => {}
                    () = tokio::time::sleep(pause) => {}
                }
            } else {
                tokio::time::sleep(pause).await;
            }
        }
    }

    async fn look(&self) -> store::Result<Duration> {
        let turns = self.messenger.queue.at_work.all();
        if turns.is_empty() {
            return Ok(LONG);
        }
        let (Some(talk), Some(rooms)) = (self.messenger.talk_now()?, rooms::installed()) else {
            return Ok(EVERY);
        };
        let mut writes = false;
        for (turn_id, to) in turns {
            if self.works(&rooms, &to)? {
                if self.messenger.queue.at_work.is_shown(&turn_id) {
                    writes = true;
                } else {
                    self.says_it_takes_long(&rooms, &turn_id, &to)?;
                }
            }
        }
        if writes {
            // Nobody misses one that did not arrive.
            if let Err(Failed::TooMany(wait)) = self.courier.busy(&talk).await {
                return Ok(wait.max(EVERY));
            }
        }
        Ok(EVERY)
    }

    /// Whether whoever `to` is works on it, and does not wait for anything.
    fn works(&self, rooms: &RoomsEngine, to: &To) -> store::Result<bool> {
        let To::Member(id) = to else {
            // Not of a group that keeps to itself by now.
            return Ok(is_gone(to, &rooms.crew_now()).is_none());
        };
        Ok(match rooms.own_chat_of(id) {
            Own::AtWork => true,
            Own::Free | Own::WaitsForUser => false,
            Own::AtLimit(at) => {
                // Some AIs keep the turn open until then.
                let say = at_limit(to, &name(to, &rooms.crew_now()), at, now());
                if let Ok(store) = self.messenger.store() {
                    store.post(&say.id, &say.parcel, &say.about, now())?;
                }
                false
            }
        })
    }

    fn says_it_takes_long(&self, rooms: &RoomsEngine, turn_id: &str, to: &To) -> store::Result<()> {
        let id = line_of(turn_id);
        let Ok(store) = self.messenger.store() else {
            return Ok(());
        };
        if store.was_posted(&id)? {
            return Ok(());
        }
        // Held until it is posted: whoever ends the turn takes it out here
        // first, and then finds the line.
        let turns = self.messenger.queue.at_work.turns.lock();
        if !turns.contains_key(turn_id) {
            return Ok(());
        }
        let stop = PressFor::Stop {
            turn_id: turn_id.to_string(),
        };
        let codes = store.offer(&[stop], now())?;
        let buttons = codes.into_iter().map(|code| Button {
            words: words::STOP.to_string(),
            does: Does::Press(code.into()),
        });
        let line = Out {
            buttons: buttons.collect(),
            // The answer rings.
            silent: true,
            ..plain(&words::still_works(&name(to, &rooms.crew_now())))
        };
        let about = About {
            to: Some(to.key()),
            turn_id: Some(turn_id.to_string()),
            request_id: Some(id.clone()),
            ..About::default()
        };
        store.post(&id, &Parcel::Message(line), &about, now())?;
        Ok(())
    }
}

/// The id of the line that a turn takes long.
pub(super) fn line_of(turn_id: &str) -> String {
    format!("still:{turn_id}")
}

/// What to send so that the line of `turn_id` becomes `words`, now that nobody
/// works on it any more. `None` when there is no line. One that still waits to
/// go out does not go.
pub(super) fn is_over(
    store: &MessengerStore,
    turn_id: &str,
    words: &str,
) -> store::Result<Option<Say>> {
    let line = line_of(turn_id);
    if !store.was_posted(&line)? {
        return Ok(None);
    }
    store.not_sent(&line)?;
    Ok(Some(Say {
        id: format!("still-over:{turn_id}"),
        parcel: Parcel::ChangeAbout(line, plain(words)),
        about: About::default(),
    }))
}
