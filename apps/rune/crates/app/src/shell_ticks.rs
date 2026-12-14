//! The poll steps of the shell's small surfaces: the SSH host editor's key inspection (and, as
//! they land, the "Switching project…" pill and the update toasts). One call from the app's poll, so the shared
//! poll function takes one line for all three.

use rune::Tx;

use crate::State;

impl State {
    /// Runs each step; returns whether a frame should redraw and the soonest time any of them
    /// wants the next poll.
    pub(crate) fn shell_ticks(&mut self, now: f64, tx: &mut Tx) -> (bool, Option<f64>) {
        let mut changed = false;
        let mut next: Vec<f64> = Vec::new();
        let (keys_changed, keys_next) = self.ssh_keys_tick(now);
        changed |= keys_changed;
        next.extend(keys_next);
        (changed, next.into_iter().reduce(f64::min))
    }
}
