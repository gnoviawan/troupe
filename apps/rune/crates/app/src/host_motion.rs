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
//! commit, unless the window prefers reduced motion.
//!
//! A chat's past lands at once: the history an open reads, a recovered snapshot, and the events the
//! host replays up to the log's head when the client subscribes. Those rows are new to a list
//! pinned to its end, so growing them from nothing blanks the pane and slides the chat down from
//! the top.
//!
//! A live update that folds or opens a plan card (the plan finished, or a new plan arrived) moves
//! the card's height on `CollapseExpandMotion`'s 250 ms tween, as the bar's press does: React runs
//! the same motion whatever changed the fold.

use std::cell::Cell;
use std::collections::BTreeMap;

use rune::{Anim, Tx};

/// Whether this poll's commit animates the chat updates it carries.
#[derive(Default)]
pub struct HostMotion {
    /// A live session event changed a chat since the last poll.
    pending: bool,
    /// Part of a chat's past arrived since the last poll: it shows in its final state.
    loaded: bool,
    /// The log head each chat's last subscribe answered with: events up to it are a replay.
    replay_heads: BTreeMap<String, u64>,
    /// The window prefers reduced motion, as the last view read it.
    still: Cell<bool>,
    /// A live update folded (`false`) or opened (`true`) a plan card since the last poll.
    fold: Option<bool>,
    /// The plan card was last drawn on a phone (folded unless the reader opened it).
    phone: Cell<bool>,
}

impl HostMotion {
    /// The host subscribed the client to `session`'s log, whose newest event is `head_seq`.
    pub(crate) fn subscribed(&mut self, session: &str, head_seq: u64) {
        self.replay_heads.insert(session.to_owned(), head_seq);
    }

    /// A session event from the host changed a chat. `seq` is its place in the log (0: none).
    pub(crate) fn event(&mut self, session: &str, seq: u64) {
        let replayed = seq > 0 && self.replay_heads.get(session).is_some_and(|head| seq <= *head);
        if replayed {
            self.loaded();
        } else {
            self.note();
        }
    }

    /// A live update from the host changed a chat.
    pub(crate) fn note(&mut self) {
        self.pending = true;
    }

    /// A chat's past arrived: this poll's commit lands it rather than playing every row's
    /// entrance.
    pub(crate) fn loaded(&mut self) {
        self.loaded = true;
    }

    /// A live update opened (`opening`) or folded a plan card: this poll's commit moves it on the
    /// accordion tween.
    pub(crate) fn fold(&mut self, opening: bool) {
        self.fold = Some(opening);
    }

    /// The place the chat was last drawn in: on a phone the plan card starts folded and a
    /// subagent's detail is a sheet on the back stack.
    pub fn observe_phone(&self, phone: bool) {
        self.phone.set(phone);
    }

    pub(crate) fn phone(&self) -> bool {
        self.phone.get()
    }

    /// The view's reading of the window's reduced-motion setting.
    pub fn observe(&self, reduced: bool) {
        self.still.set(reduced);
    }

    /// Asks for an animated commit when this poll applied a live chat update, unless reduced
    /// motion is on or a chat's past arrived in the same poll; a plan card's fold then moves on
    /// `curve(opening)`. Clears what it read; returns whether it asked.
    pub(crate) fn commit(&mut self, tx: &mut Tx, curve: impl FnOnce(bool) -> Anim) -> bool {
        let pending = std::mem::take(&mut self.pending);
        let loaded = std::mem::take(&mut self.loaded);
        let fold = self.fold.take();
        if !pending {
            return false;
        }
        if loaded {
            log::debug!("[chat] a chat's past arrived with live updates: this commit lands");
            return false;
        }
        if self.still.get() {
            return false;
        }
        tx.animated();
        if let Some(opening) = fold {
            log::debug!("[chat] a live update {} the plan: it moves on the accordion tween", if opening { "opened" } else { "folded" });
            tx.motion_curve(curve(opening));
        }
        true
    }
}

#[cfg(test)]
#[path = "host_motion_tests.rs"]
mod tests;
