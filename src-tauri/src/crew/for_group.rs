//! For which group a member may suggest a routine: the one it speaks in, or the
//! one a person picked when they asked the member for a routine.
//!
//! What a person picked is in memory only. After a restart of the host the
//! member is refused, and can suggest one of its own or ask again.

use std::collections::HashMap;

use parking_lot::Mutex;

use super::model::{CrewGroup, MemberId};
use super::remembered::Hire;
use super::store::CrewStore;

/// The group each member was last asked for a routine for.
#[derive(Default)]
pub(super) struct Picked(Mutex<HashMap<Hire, String>>);

impl CrewStore {
    /// The turn begins in which a person asks `member` for a routine, for `group` or
    /// for the member itself.
    pub(super) fn asks_routine_for(&self, member: &MemberId, group: Option<&str>) {
        let Some(hire) = self.hire_of(member) else {
            return;
        };
        let mut picked = self.picked.0.lock();
        match group {
            Some(group) => picked.insert(hire, group.to_string()),
            None => picked.remove(&hire),
        };
    }

    /// The group that a routine suggested in `chat` can be for. The member has to
    /// be in it. One picked from outside is none any more once it keeps to itself:
    /// the member's own chat is no place to tell of it.
    pub(crate) fn may_suggest_for(&self, chat: &str) -> Option<CrewGroup> {
        let (member, place) = self.member_and_place(chat)?;
        let is_there = place.group().is_some();
        let id = match place.group() {
            Some(group) => group.to_string(),
            None if place.is_personal() => {
                let hire = self.hire_of(&member)?;
                self.picked.0.lock().get(&hire).cloned()?
            }
            None => return None,
        };
        let crew = self.state();
        let group = crew.group(&id)?;
        let is_in_it = group.members.iter().any(|id| id == member.as_str());
        (is_in_it && (is_there || !group.keeps_to_itself)).then(|| group.clone())
    }
}
