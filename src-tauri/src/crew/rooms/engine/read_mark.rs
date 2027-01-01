//! A person has read a group, on any of their devices.

use super::{RoomError, RoomsEngine};
use crate::crew::CrewError;

impl RoomsEngine {
    /// `group` was read up to `rev`. Answers how far it is read now. Asked
    /// again, or with an older `rev`, it changes nothing.
    pub fn mark_read(&self, group: &str, rev: i64) -> Result<i64, RoomError> {
        if self.crew.state().group(group).is_none() {
            return Err(CrewError::UnknownGroup(group.to_string()).into());
        }
        let (read_rev, moved) = self.store.mark_read(group, rev)?;
        if moved {
            log::info!("[crew-rooms] group {group} is read up to {read_rev}");
            self.groups_changed();
        } else {
            log::debug!("[crew-rooms] group {group} was read up to {read_rev} already");
        }
        Ok(read_rev)
    }
}
