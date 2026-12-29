//! What a member's chat ran on when it took a turn: the AI and its model. The
//! member may have another one since, and then an old answer still says what
//! gave it.

use super::{Result, RoomStore};
use crate::crew::rooms::model::RanOn;

/// How the column `ran_on_json` holds it.
pub(super) fn json(ran_on: Option<&RanOn>) -> Option<String> {
    ran_on.and_then(|ran_on| serde_json::to_string(ran_on).ok())
}

impl RoomStore {
    /// Keeps what the chat of the running turn `id` runs on. Call it before
    /// [`RoomStore::accepted`], which tells the watchers: this gives the turn no
    /// new `rev`.
    pub fn set_ran_on(&self, id: &str, ran_on: &RanOn) -> Result<()> {
        self.db.lock().execute(
            "UPDATE entry SET ran_on_json = ?2
             WHERE id = ?1 AND kind = 'turn' AND state = 'running'",
            rusqlite::params![id, json(Some(ran_on))],
        )?;
        Ok(())
    }
}

#[cfg(test)]
#[path = "ran_on_tests.rs"]
mod ran_on_tests;
