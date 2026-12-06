//! `useEnterTracker` (`use-enter-tracker.ts`): which of a session's timeline ids arrived live,
//! after the transcript first drew, so only those play their entrance (`RowReveal`).
//!
//! - Ids present when the transcript first draws a session (restored history) never animate.
//! - Ids that show up before an id already seen (older history paged in) never animate.
//! - Ids added after the live edge animate once, with their place in that draw's burst as the
//!   stagger index, for `ENTER_WINDOW_MS`. A row that mounts again later (a turn reopened, an
//!   earlier step shown, a row scrolled back) is outside the window and mounts in place.

use std::collections::{BTreeMap, BTreeSet};

/// `ENTER_WINDOW_MS`: how long a row counts as just arrived.
pub const ENTER_WINDOW_MS: f64 = 1000.0;

/// One session's tracker.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Tracker {
    seen: BTreeSet<String>,
    /// Live arrivals: their burst index and when the transcript first drew them (ms).
    arrivals: BTreeMap<String, (usize, f64)>,
}

impl Tracker {
    /// The session's first draw: every id shown is history.
    #[must_use]
    pub fn baseline(ids: &[String]) -> Self {
        Self { seen: ids.iter().cloned().collect(), arrivals: BTreeMap::new() }
    }

    /// A later draw at `now` (ms) with the transcript's ids in timeline order.
    pub fn track(&mut self, ids: &[String], now: f64) {
        let last_seen = ids.iter().rposition(|id| self.seen.contains(id));
        let mut burst = 0;
        for (n, id) in ids.iter().enumerate() {
            if !self.seen.insert(id.clone()) {
                continue;
            }
            if last_seen.is_none_or(|last| n > last) {
                self.arrivals.insert(id.clone(), (burst, now));
                burst += 1;
            }
        }
        self.arrivals.retain(|_, (_, at)| now - *at < ENTER_WINDOW_MS);
    }

    /// `animate(id)` and `staggerIndex(id)`: the burst index while `id` is a live arrival
    /// inside its window at `now`, else None (it mounts in place).
    #[must_use]
    pub fn arrival(&self, id: &str, now: f64) -> Option<usize> {
        self.arrivals.get(id).filter(|(_, at)| now - at < ENTER_WINDOW_MS).map(|(n, _)| *n)
    }
}
