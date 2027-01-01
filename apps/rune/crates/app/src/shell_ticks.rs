//! The poll steps of the shell's small surfaces: the "Switching project…" pill, the SSH host
//! editor's key inspection, the update toasts and the look. One call from the app's poll, so the
//! shared poll function takes one line for all of them.

use rune::Tx;

use crate::State;

impl State {
    /// Runs each step; returns whether a frame should redraw and the soonest time any of them
    /// wants the next poll.
    pub(crate) fn shell_ticks(&mut self, now: f64, tx: &mut Tx) -> (bool, Option<f64>) {
        let mut changed = false;
        let mut next: Vec<f64> = Vec::new();
        let (switch_changed, switch_next) = self.project_switch_tick(now);
        changed |= switch_changed;
        next.extend(switch_next);
        let (keys_changed, keys_next) = self.ssh_keys_tick(now);
        changed |= keys_changed;
        next.extend(keys_next);
        changed |= self.updater_toast_sync();
        self.updater_install_tick(tx);
        changed |= self.look_tick();
        self.glass_tick(tx);
        changed |= self.terminal_paste_tick(tx.focused());
        (changed, next.into_iter().reduce(f64::min))
    }
}
