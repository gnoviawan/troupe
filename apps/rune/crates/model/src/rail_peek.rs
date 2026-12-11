//! The collapsed rail's hover panels (`RailHoverPanel`, a Radix hover card): a project's chat
//! peek and a project's icon card. Each opens [`OPEN_DELAY`] after the pointer comes to rest on
//! its trigger and closes [`CLOSE_DELAY`] after the pointer leaves both the trigger and the
//! panel, so the pointer can cross the gap between them. Keyboard focus on a trigger opens and
//! closes it the same way, and Escape closes it at once. One panel shows at a time.

/// `RAIL_HOVER_OPEN_DELAY`: the rail's hover intent, in seconds.
pub const OPEN_DELAY: f64 = 0.4;
/// `RAIL_HOVER_CLOSE_DELAY`: the pause before a left panel closes, in seconds.
pub const CLOSE_DELAY: f64 = 0.1;

/// What a hover panel shows, by project id.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Target {
    /// The chat peek: the project row and its chats drawn expanded.
    Chats(String),
    /// The project icon's card: name, worktree, diff stat and crash.
    Card(String),
}

/// The hover panels' state. Times are the app clock in seconds.
#[derive(Clone, Debug, Default)]
pub struct Peek {
    shown: Option<Target>,
    /// A trigger the pointer rests on, and when its panel opens.
    pending: Option<(Target, f64)>,
    /// When the shown panel closes, once the pointer left it and its trigger.
    closing: Option<f64>,
    /// The trigger keyboard focus is on and the focused element's key, so a focus move, even
    /// between two elements of one trigger (two chat icons of a project), reads as leaving one
    /// and entering the other.
    focused: Option<(Target, String)>,
    /// The chat peek's own "Show more" (`RailChatGroup` with no `expandedKey`): apart from the
    /// collapsed rail's, and gone when the peek closes.
    shown_all: bool,
}

impl Peek {
    #[must_use]
    pub fn shown(&self) -> Option<&Target> {
        self.shown.as_ref()
    }

    /// The pointer entered (`on`) or left `target`'s trigger.
    pub fn hover(&mut self, target: Target, on: bool, now: f64) {
        let is_shown = self.shown.as_ref() == Some(&target);
        if on {
            if is_shown {
                self.closing = None;
            } else {
                self.pending = Some((target, now + OPEN_DELAY));
                if self.shown.is_some() && self.closing.is_none() {
                    self.closing = Some(now + CLOSE_DELAY);
                }
            }
            return;
        }
        if self.pending.as_ref().is_some_and(|(t, _)| *t == target) {
            self.pending = None;
        }
        if is_shown {
            self.closing = Some(now + CLOSE_DELAY);
        }
    }

    /// Keyboard focus is now on the element keyed by the pair's string, inside the pair's
    /// target's trigger, or on none: Radix's trigger `onFocus` and `onBlur` open and close as the
    /// pointer entering and leaving it does. React bubbles focus from the trigger's children, so
    /// focus moving to another element of the same trigger is a blur then a focus: it restarts
    /// the open delay and reopens a panel Escape closed.
    pub fn focus(&mut self, focused: Option<(Target, String)>, now: f64) {
        if focused == self.focused {
            return;
        }
        if let Some((old, _)) = self.focused.take() {
            self.hover(old, false, now);
        }
        if let Some((new, _)) = focused.clone() {
            self.hover(new, true, now);
        }
        self.focused = focused;
    }

    /// Whether the chat peek lists all its chats ("Show less").
    #[must_use]
    pub fn shown_all(&self) -> bool {
        self.shown_all
    }

    /// The chat peek's "Show N more" / "Show less".
    pub fn toggle_shown_all(&mut self) {
        self.shown_all = !self.shown_all;
    }

    /// The pointer entered (`on`) or left the shown panel.
    pub fn panel_hover(&mut self, on: bool, now: f64) {
        if self.shown.is_none() {
            return;
        }
        self.closing = if on { None } else { Some(now + CLOSE_DELAY) };
    }

    /// Shows `target`'s panel at once, with no open delay: a rename started from a collapsed
    /// chat icon needs its row, drawn expanded, on screen now.
    pub fn open_now(&mut self, target: Target) {
        if self.shown.as_ref() != Some(&target) {
            self.shown_all = false;
        }
        self.shown = Some(target);
        self.pending = None;
        self.closing = None;
    }

    /// Closes at once (a chat opened from the peek, the rail expanded, Escape). Focus stays
    /// where it was, so it does not reopen the panel until it moves.
    pub fn close(&mut self) {
        *self = Self { focused: self.focused.take(), ..Self::default() };
    }

    /// Drops a shown or pending panel whose target `keep` rejects (its project removed, or no
    /// chats left to peek at), as React unmounts the trigger with it. True when anything dropped.
    pub fn retain(&mut self, keep: impl Fn(&Target) -> bool) -> bool {
        let mut dropped = false;
        if self.shown.as_ref().is_some_and(|t| !keep(t)) {
            self.shown = None;
            self.closing = None;
            self.shown_all = false;
            dropped = true;
        }
        if self.pending.as_ref().is_some_and(|(t, _)| !keep(t)) {
            self.pending = None;
            dropped = true;
        }
        dropped
    }

    /// Opens or closes what came due. `hold` keeps the shown panel up past its close and in
    /// place of a pending one (a row menu or a rename field open in it). True when what shows
    /// changed.
    pub fn tick(&mut self, now: f64, hold: bool) -> bool {
        let before = self.shown.clone();
        if self.closing.is_some_and(|at| now >= at) && !hold {
            self.closing = None;
            self.shown = None;
        }
        if let Some((target, at)) = self.pending.take() {
            // A held panel (a row menu or a rename field open in it) is not replaced by another
            // trigger's panel; that one waits until the hold ends.
            if now >= at && !(hold && self.shown.is_some()) {
                self.shown = Some(target);
                self.closing = None;
            } else {
                self.pending = Some((target, at));
            }
        }
        if self.shown != before {
            // The peek's chat list unmounts with it, and its "Show more" with that.
            self.shown_all = false;
        }
        self.shown != before
    }

    /// When [`Self::tick`] next has work.
    #[must_use]
    pub fn next(&self) -> Option<f64> {
        let pending = self.pending.as_ref().map(|(_, at)| *at);
        [pending, self.closing].into_iter().flatten().reduce(f64::min)
    }

    /// [`Self::next`] after a [`Self::tick`] at `now` with `hold`: a close the hold kept back is
    /// already due, so it is no wake time (the menu closing redraws and ticks again).
    #[must_use]
    pub fn next_wake(&self, now: f64, hold: bool) -> Option<f64> {
        // A due panel waiting on a hold has nothing to do until the hold ends.
        let held = hold && self.shown.is_some();
        let pending = self.pending.as_ref().map(|(_, at)| *at).filter(|at| !held || *at > now);
        let closing = self.closing.filter(|at| !hold || *at > now);
        [pending, closing].into_iter().flatten().reduce(f64::min)
    }
}

#[cfg(test)]
#[path = "rail_peek_tests.rs"]
mod tests;
