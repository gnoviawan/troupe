//! Motion for chat updates the agent host brings.
//!
//! Rune gives motion a cause (rune `9d4b463`, `runtime/frame.rs`): a commit that no input in the
//! window caused is applied as an instant one (`Commit::without_input`). Its elements mount and
//! unmount without their `El::transition`, its layout lands, rows new to a growth stack land at
//! their height and text it mounts shows whole. Only a handler that calls `Tx::animated` keeps the
//! motion. Chat updates (streamed words, plan rows, step rows, turn labels) reach the app through
//! `poll` with no input behind them, so without this every one of them snapped into place.
//!
//! React animates them (motion/react, Streamdown's `fadeIn`) and drops that motion under reduced
//! motion. This does the same: a poll that applied a live session event asks for an animated
//! commit, unless the window prefers reduced motion. A poll that loaded a whole transcript (opening
//! a chat) still lands it at once.

use std::cell::Cell;

use rune::Tx;

/// Whether this poll's commit animates the chat updates it carries.
#[derive(Default)]
pub struct HostMotion {
    /// A live session event changed a chat since the last poll.
    pending: bool,
    /// A whole transcript arrived since the last poll: it shows in its final state.
    loaded: bool,
    /// The window prefers reduced motion, as the last view read it.
    still: Cell<bool>,
}

impl HostMotion {
    /// A live session event from the host changed a chat.
    pub(crate) fn note(&mut self) {
        self.pending = true;
    }

    /// A chat's whole transcript arrived: this poll's commit lands it rather than playing every
    /// row's entrance.
    pub(crate) fn loaded(&mut self) {
        self.loaded = true;
    }

    /// The view's reading of the window's reduced-motion setting.
    pub fn observe(&self, reduced: bool) {
        self.still.set(reduced);
    }

    /// Asks for an animated commit when this poll applied a live chat update, unless reduced
    /// motion is on or a transcript loaded in the same poll. Clears what it read; returns whether
    /// it asked.
    pub(crate) fn commit(&mut self, tx: &mut Tx) -> bool {
        let pending = std::mem::take(&mut self.pending);
        let loaded = std::mem::take(&mut self.loaded);
        if !pending {
            return false;
        }
        if loaded {
            log::debug!("[chat] a transcript loaded with live updates: this commit lands");
            return false;
        }
        if self.still.get() {
            return false;
        }
        tx.animated();
        true
    }
}

#[cfg(test)]
#[path = "host_motion_tests.rs"]
mod tests;
