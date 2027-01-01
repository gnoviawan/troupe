//! Taking a person's message back, on every device and before any teammate
//! hears of it.

use super::{log_turn, now, watch, RoomError, RoomsEngine};
use crate::crew::rooms::store::{PostedBy, TakeBack};

impl RoomsEngine {
    /// Takes the message `id` out of the conversation of `group`, with the
    /// turns that wait on it. Answers who has read it, in which case it stays
    /// and nothing changes; nobody means that it is gone.
    pub fn take_back(&self, group: &str, id: &str) -> Result<Vec<PostedBy>, RoomError> {
        let turns = match self.store.take_back(group, id, now())? {
            TakeBack::Gone(turns) => turns,
            TakeBack::Read(readers) => return Ok(readers),
            TakeBack::Unknown => return Err(RoomError::MessageNotFound),
        };
        for turn in &turns {
            log_turn("taken back", turn);
        }
        watch::send_removed(&self.relay, group, id, turns);
        self.groups_changed();
        // The next look removes its files.
        self.wake();
        Ok(Vec::new())
    }
}
