//! What a member learns in a group that keeps to itself is told only in that
//! group. This says which groups that are, for whatever a member can learn. It
//! is judged when something is told, not when it was learned: once the group
//! stops keeping to itself, what was learned in it counts everywhere, and the
//! other way round.
//!
//! A group that is deleted is in no record any more, so whether it was open is
//! remembered here. One that nobody remembers counts as one that kept to itself.
//! What a member hears of the work in a group stops when the group is deleted,
//! open or not; only what it learned there stays.

use std::collections::{BTreeSet, HashMap};

use serde::{Deserialize, Serialize};

use super::model::CrewState;
use super::place::Place;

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

impl Groups {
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
