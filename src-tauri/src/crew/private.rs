//! What a member learns in a group that keeps to itself is told only in that
//! group. This says which groups that are, for whatever a member can learn. It
//! is judged when something is told, not when it was learned: once the group
//! stops keeping to itself, what was learned in it counts everywhere, and the
//! other way round.
//!
//! A group that is deleted is in no record any more, so whether it was open is
//! remembered here. One that nobody remembers counts as one that kept to itself.
//! The digest, look back and the reason why a turn waits (`rooms/engine`) say no
//! for every deleted group, also an open one: they tell of work, and that goes
//! with the group, while what a member learned there stays its own.
//!
//! The list that says where things were learned can be lost: its file cannot be
//! read, or a Troupe with another version of it wrote it. Then [`can_be_of`]
//! says of which groups each thing is until somebody knows better. That is the
//! person, with "Use everywhere".
//!
//! A client makes the id of a group from its name, so a later group can have the
//! id of a deleted one. What is left of the deleted one gets another id then
//! ([`Retired`]), wherever it is kept: when the group is deleted, and again
//! before a group with its id is made. The second finds what the first missed: a
//! group that an older Troupe deleted, one that was lost with the record, and
//! what a host left that stopped in between. The transcripts of a group have no
//! need of it, because `rooms` deletes them at both moments.

use std::collections::{BTreeSet, HashMap};

use serde::{Deserialize, Serialize};
use troupe_protocol::ws::CrewNoteFrom;

use super::model::{CrewError, CrewState, MAX_ID_CHARS};
use super::place::Place;
use super::store::{io_error, CrewStore};

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Groups {
    /// Whether each group of the crew keeps to itself.
    #[serde(skip)]
    now: HashMap<String, bool>,
    /// The deleted groups that did not.
    #[serde(default)]
    open_when_gone: BTreeSet<String>,
}

fn groups_of(crew: &CrewState) -> HashMap<String, bool> {
    let groups = crew.groups.iter();
    groups
        .map(|group| (group.id.clone(), group.keeps_to_itself))
        .collect()
}

/// A member that worked in a group that kept to itself and is deleted. The crew
/// record has it, so that it outlasts a list that is lost.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PrivateWork {
    pub member_id: String,
    /// The member's `createdAt`.
    pub hire: u64,
    pub group: String,
}

/// The groups in which this hire of `member` can have learned a thing of which
/// nobody knows any more where it was: each one it has a chat for, and each one
/// that kept to itself and is deleted. The thing is of all of them, so
/// [`Groups::may_tell`] tells it nowhere that one of them could mind. A member
/// that worked in none learned nothing that is private, and is told everything.
pub(super) fn can_be_of(crew: &CrewState, member: &str, hire: u64) -> Vec<String> {
    let chats = crew.place_chats.iter();
    let chats = chats.filter(|chat| chat.member_id == member && chat.hire == hire);
    let gone = crew.private_work.iter();
    let gone = gone.filter(|work| work.member_id == member && work.hire == hire);
    let mut groups: Vec<String> = chats
        .filter_map(|chat| chat.place.group())
        .chain(gone.map(|work| work.group.as_str()))
        .map(str::to_string)
        .collect();
    groups.sort();
    groups.dedup();
    groups
}

/// How much of the new id nobody can guess.
const UNIQUE_CHARS: usize = 16;

/// A group that is gone, and the id that what is left of it gets. That is an id
/// as any other, because an older Troupe reads it too: to that one it is a
/// deleted group.
pub(super) struct Retired {
    pub(super) id: String,
    now: String,
}

impl Retired {
    pub(super) fn new(id: &str) -> Self {
        let unique = uuid::Uuid::new_v4().simple().to_string();
        let head: String = id.chars().take(MAX_ID_CHARS - UNIQUE_CHARS - 1).collect();
        let head = head.trim_end_matches('-');
        Self {
            id: id.to_string(),
            now: format!("{head}-{}", &unique[..UNIQUE_CHARS]),
        }
    }

    /// Each of these answers whether it was the group's.
    pub(super) fn rename(&self, id: &mut String) -> bool {
        let is_its = *id == self.id;
        if is_its {
            id.clone_from(&self.now);
        }
        is_its
    }

    pub(super) fn rename_in(&self, ids: &mut BTreeSet<String>) -> bool {
        let is_its = ids.remove(&self.id);
        if is_its {
            ids.insert(self.now.clone());
        }
        is_its
    }

    pub(super) fn rename_place(&self, place: &mut Place) -> bool {
        if let Place::Group { id } = place {
            self.rename(id)
        } else {
            false
        }
    }

    pub(super) fn rename_origin(&self, from: &mut CrewNoteFrom) -> bool {
        let place = from.place.as_mut();
        place.is_some_and(|place| self.rename_place(place))
    }
}

impl CrewStore {
    /// What was learned in the group `gone` gets its new id. The notes come
    /// first: with them is whether the group was open. Call it with the writer
    /// locked.
    pub(super) fn retire(&self, gone: &Retired) -> Result<(), CrewError> {
        self.remembered
            .retire(gone)
            .map_err(|error| io_error("saving where notes were learned", &error))?;
        self.retire_skills(gone)
    }

    /// A Troupe from before this one left what is kept of a deleted group under
    /// its id, and another group can have that by now. Nobody can say of which
    /// of the two something is, so all of it is of the deleted one. Call it
    /// before anybody works.
    pub(super) fn retire_older(&self) {
        if self.writable().is_err() {
            return;
        }
        let _writer = self.writer.lock();
        let mut next = self.state();
        let ids: BTreeSet<String> = next
            .private_work
            .iter()
            .filter(|work| next.group(&work.group).is_some())
            .map(|work| work.group.clone())
            .collect();
        for id in ids {
            let gone = Retired::new(&id);
            // The record goes last: it is why the next start tries again.
            if self.retire(&gone).is_err() {
                return;
            }
            next.retire(&gone);
        }
        if let Err(error) = self.finish(next) {
            log::warn!("[crew] a deleted group keeps its id ({})", error.code());
        }
    }
}

impl Groups {
    /// What is left of `gone` is as open as it was. The old id stays until a
    /// group has it: a host that stops now may not have renamed all of it.
    pub(super) fn retire(&mut self, gone: &Retired) -> bool {
        let was_open = self.open_when_gone.contains(&gone.id);
        if was_open {
            self.open_when_gone.insert(gone.now.clone());
        }
        was_open
    }

    /// Whether these are the groups of `crew`, as they are there.
    pub(super) fn are_of(&self, crew: &CrewState) -> bool {
        self.now == groups_of(crew)
    }

    pub(super) fn follow(&mut self, crew: &CrewState) {
        let before = std::mem::replace(&mut self.now, groups_of(crew));
        self.open_when_gone.extend(
            before
                .into_iter()
                .filter(|(_, keeps_to_itself)| !keeps_to_itself)
                .map(|(id, _)| id),
        );
        self.open_when_gone.retain(|id| !self.now.contains_key(id));
    }

    /// Those of the groups `learned_in` that keep to themselves.
    pub(super) fn keeping(&self, learned_in: &[String]) -> Vec<String> {
        let keeps = |id: &&String| {
            let now = self.now.get(*id).copied();
            now.unwrap_or_else(|| !self.open_when_gone.contains(*id))
        };
        learned_in.iter().filter(keeps).cloned().collect()
    }

    /// Whether a member may be told in `place` what it learned in the groups
    /// `learned_in`. What was learned in none of them may be told everywhere,
    /// and what comes from two that keep to themselves nowhere.
    pub(super) fn may_tell(&self, learned_in: &[String], place: &Place) -> bool {
        let keeping = self.keeping(learned_in);
        keeping.iter().all(|id| place.group() == Some(id.as_str()))
    }
}

#[cfg(test)]
#[path = "private_tests.rs"]
mod tests;
