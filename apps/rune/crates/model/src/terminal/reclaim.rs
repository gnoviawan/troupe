//! Getting a terminal back whose claim the host refused. Another window that shows the same tabs
//! replaces the claim while this one is offline, and the terminal runs on. `list_preserved` gives
//! a fresh claim, and one that another attached window keeps its own beside.
//!
//! The host is asked once for each refusal, and only for a terminal the user looks at or uses.
//! When it refuses the fresh claim too, another window was faster: the next ask waits until the
//! user comes back to the terminal, so two windows never take it from each other in a loop.

use std::collections::{BTreeMap, BTreeSet};

use super::{Spawned, Status, Terminals};

/// Where the output on screen ends, so that an attach goes on right after it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Cursor {
    pub log_epoch: Option<String>,
    pub last_seq: u64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Refused {
    cursor: Cursor,
    /// The refused claim was a fresh one: the user has to come back to the terminal first.
    waits: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Reclaims {
    refused: BTreeMap<String, Refused>,
    /// The `list_preserved` calls that are out.
    asking: BTreeMap<u64, (String, Cursor)>,
    /// Terminals attached with a fresh claim that the host has not accepted yet.
    fresh: BTreeSet<String>,
}

impl Reclaims {
    pub(super) fn forget(&mut self, id: &str) {
        self.refused.remove(id);
        self.fresh.remove(id);
        self.asking.retain(|_, (asked, _)| asked != id);
    }
}

impl Terminals {
    /// The host refused the claim of `id`, whose output stands at `cursor`.
    pub fn refused(&mut self, id: &str, reason: &str, cursor: Cursor) {
        self.lost(id, reason);
        let waits = self.reclaims.fresh.remove(id);
        if self.sessions.contains_key(id) {
            self.reclaims.refused.insert(id.to_owned(), Refused { cursor, waits });
        }
    }

    /// The host accepted the claim of `id`.
    pub fn attached(&mut self, id: &str) {
        self.reclaims.fresh.remove(id);
    }

    /// The link is up again. Meanwhile a claim that was fresh may have been replaced like any other.
    pub fn linked(&mut self) {
        self.reclaims.fresh.clear();
    }

    /// The user typed into `id` or pressed on it.
    pub fn used(&mut self, id: &str) {
        if let Some(refused) = self.reclaims.refused.get_mut(id) {
            refused.waits = false;
        }
    }

    /// `shown` are the terminals on screen: the ones to ask the host for now, with their project.
    pub fn to_reclaim(&mut self, shown: &BTreeSet<String>) -> Vec<(String, String)> {
        let mut due = Vec::new();
        for (id, refused) in &mut self.reclaims.refused {
            if !shown.contains(id) {
                // Shown again later, it is looked at anew.
                refused.waits = false;
            } else if !refused.waits
                && let Some(session) = self.sessions.get(id)
            {
                due.push((id.clone(), session.project_id.clone()));
            }
        }
        due
    }

    /// Notes the `list_preserved` sent as `call` for `id`.
    pub fn reclaim(&mut self, call: u64, id: &str) {
        if let Some(refused) = self.reclaims.refused.remove(id) {
            self.reclaims.asking.insert(call, (id.to_owned(), refused.cursor));
        }
    }

    /// The terminal that `call` asked for.
    #[must_use]
    pub fn reclaiming(&self, call: u64) -> Option<&str> {
        self.reclaims.asking.get(&call).map(|(id, _)| id.as_str())
    }

    /// The link broke before `call` was answered: the question is still open.
    pub fn reclaim_failed(&mut self, call: u64) {
        if let Some((id, cursor)) = self.reclaims.asking.remove(&call) {
            self.reclaims.refused.insert(id, Refused { cursor, waits: false });
        }
    }

    /// The answer to `call`: the terminal to attach again, its fresh claim and where to go on. None
    /// when the host doesn't run it any more, and then it stays lost.
    pub fn reclaimed(&mut self, call: u64, found: Option<Spawned>) -> Option<(String, String, Cursor)> {
        let (id, cursor) = self.reclaims.asking.remove(&call)?;
        let claim = found.filter(|found| found.id == id && !found.claim.is_empty())?.claim;
        let session = self.sessions.get_mut(&id)?;
        session.claim.clone_from(&claim);
        session.status = Status::Live;
        self.reclaims.fresh.insert(id.clone());
        Some((id, claim, cursor))
    }

    /// Whether it is still open if `id` is lost: the host is asked, or will be once it is looked at.
    #[must_use]
    pub fn may_come_back(&self, id: &str) -> bool {
        self.reclaims.refused.get(id).is_some_and(|refused| !refused.waits) || self.reclaims.asking.values().any(|(asked, _)| asked == id)
    }
}

#[cfg(test)]
#[path = "reclaim_props_tests.rs"]
mod props_tests;
