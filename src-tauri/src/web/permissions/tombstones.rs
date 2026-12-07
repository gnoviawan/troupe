//! Bounded memory of resolved ticket ids, shared by the permission and the
//! question rendezvous.

use std::collections::{HashMap, VecDeque};

/// How many resolved ticket ids each rendezvous remembers. A later answer to
/// a remembered id reads `already_resolved`; an older one falls off the end
/// and reads `stale` (bounded so a long-lived host cannot grow without limit).
///
/// Tickets have no timeout, so an id is recorded when it is answered or when
/// its session ends (turn end, close, agent death). Every released ticket adds
/// one id, and a client may come back to a ticket after a long absence, so the
/// memory is four times the old size. An id is about 45 bytes, so the cap costs
/// well under 150 KiB per rendezvous.
pub const RESOLVED_TOMBSTONE_CAPACITY: usize = 1024;

/// Bounded FIFO memory of resolved ticket ids (answered or released), with the
/// optional name of the external actor that answered it.
pub(super) struct Tombstones {
    order: VecDeque<String>,
    ids: HashMap<String, Option<String>>,
}

impl Tombstones {
    pub(super) fn new() -> Self {
        Self {
            order: VecDeque::new(),
            ids: HashMap::new(),
        }
    }

    pub(super) fn record(&mut self, id: &str) {
        self.record_with_by(id, None);
    }

    pub(super) fn record_with_by(&mut self, id: &str, answered_by: Option<String>) {
        if let Some(existing) = self.ids.get_mut(id) {
            if existing.is_none() && answered_by.is_some() {
                *existing = answered_by;
            }
            return;
        }
        self.ids.insert(id.to_string(), answered_by);
        self.order.push_back(id.to_string());
        while self.order.len() > RESOLVED_TOMBSTONE_CAPACITY {
            if let Some(evicted) = self.order.pop_front() {
                self.ids.remove(&evicted);
            }
        }
    }

    pub(super) fn contains(&self, id: &str) -> bool {
        self.ids.contains_key(id)
    }

    pub(super) fn answered_by(&self, id: &str) -> Option<&str> {
        self.ids.get(id).and_then(Option::as_deref)
    }
}
