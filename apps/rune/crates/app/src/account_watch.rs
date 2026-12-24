//! Keeps the Connect account's computers current with no panel open (#3461): a quiet fleet
//! read every 30 s while the window is visible, and right away when it is looked at again or
//! the link to a computer drops. Connect closes the relay of a computer that leaves the
//! account, so that drop is how the change arrives without waiting. The React twin is
//! `use-connect-account-watch.ts`.

use std::collections::BTreeSet;

use client::link::Status;

use crate::State;

/// How often a visible, signed-in window re-reads its account.
const WATCH_SECS: f64 = 30.0;
/// Focus changes and a flapping link never read it more often than this.
const MIN_GAP_SECS: f64 = 5.0;

#[derive(Default)]
pub struct AccountWatch {
    /// When the last fleet read, quiet or not, was sent (app clock).
    read_at: Option<f64>,
    /// `fleet_seq` at that read: a panel's own refresh counts too.
    seen_seq: u64,
    /// Something suggests the account changed: read as soon as the gap allows.
    wanted: bool,
    /// The window was visible and focused at the last tick.
    watched: bool,
    /// Computers whose link was live at the last tick.
    live: BTreeSet<String>,
    /// The last read this watch sent. Its failure is logged, not shown.
    pub(crate) quiet_seq: Option<u64>,
}

impl State {
    fn live_computers(&self) -> BTreeSet<String> {
        let shown = (&self.host_switcher.active_host_id, &self.session.status);
        let parked = self.fleet.parked.iter().map(|(id, state)| (id, &state.session.status));
        std::iter::once(shown)
            .chain(parked)
            .filter(|(_, status)| **status == Status::Live)
            .map(|(id, _)| id.clone())
            .collect()
    }

    /// Reads the account when it is due. Returns when it is due next.
    pub(crate) fn account_watch_tick(&mut self, now: f64, visible: bool) -> Option<f64> {
        let live = self.live_computers();
        let watched = visible && self.notify.focused;
        let seq = self.troupe_connect.fleet_seq;
        let loading = self.troupe_connect.model.loading;
        let signed_in = self.troupe_connect.model.session.is_some() && self.troupe_connect.oauth_poll.is_none();

        let watch = &mut self.troupe_connect.account_watch;
        watch.wanted |= !watch.live.is_subset(&live) || (watched && !watch.watched);
        watch.live = live;
        watch.watched = watched;
        if watch.read_at.is_none() || !signed_in || watch.seen_seq != seq {
            // Launch, sign-in and an open panel read the account themselves.
            watch.wanted &= watch.read_at.is_some() && signed_in;
            watch.read_at = Some(now);
            watch.seen_seq = seq;
        }
        if !signed_in || !visible {
            return None;
        }
        let read_at = watch.read_at.unwrap_or(now);
        let due = read_at + if watch.wanted { MIN_GAP_SECS } else { WATCH_SECS };
        if now < due {
            return Some(due);
        }
        if loading {
            // A read is on its way; one more follows it, as it may predate the change.
            watch.wanted = true;
            watch.read_at = Some(now);
            return Some(now + MIN_GAP_SECS);
        }
        self.troupe_connect_fetch_fleet();
        let seq = self.troupe_connect.fleet_seq;
        let watch = &mut self.troupe_connect.account_watch;
        watch.wanted = false;
        watch.read_at = Some(now);
        watch.seen_seq = seq;
        watch.quiet_seq = Some(seq);
        Some(now + WATCH_SECS)
    }
}
