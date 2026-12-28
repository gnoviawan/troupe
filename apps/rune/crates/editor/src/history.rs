//! Undo and redo as rope snapshots. A rope clone shares every node it does not change, so a
//! step costs a few nodes, not a copy of the file. Steps join the way CodeMirror's `history()`
//! joins them: a typed character or a deletion joins the step before it when it touches what
//! that step changed, within [`JOIN_DELAY`] seconds, and the caret wasn't moved in between.

use std::ops::Range;

use ropey::Rope;

use crate::Selection;
use crate::lines::{Change, map_pos};

/// CodeMirror's `newGroupDelay`, in seconds.
pub const JOIN_DELAY: f64 = 0.5;

/// Steps kept; the oldest go first.
const DEPTH: usize = 10_000;

type Snapshot = (Rope, Selection);

/// The state that a step goes to, and the selection to return to when it is taken back again:
/// the one the edit left, or found, whatever was selected since.
type Step = (Snapshot, Selection);

#[derive(Clone, Default)]
pub struct History {
    undo: Vec<Step>,
    redo: Vec<Step>,
    /// The step that the next edit can join: when its last edit was, and what it changed, as
    /// ranges of the text now.
    open: Option<(f64, Vec<Range<usize>>)>,
}

impl History {
    /// Records `changes` made over `before`, which left the selection at `after`. `joins`: they
    /// can join the step before them.
    pub fn record(&mut self, before: Snapshot, changes: &[Change], after: Selection, joins: bool, now: f64) {
        self.redo.clear();
        let touches = |old: &Range<usize>| changes.iter().any(|(new, _)| new.end >= old.start && new.start <= old.end);
        let joined = self.open.take().filter(|(time, old)| joins && now - time < JOIN_DELAY && old.iter().any(touches));
        match self.undo.last_mut() {
            Some(step) if joined.is_some() => step.1 = after,
            _ => {
                if self.undo.len() == DEPTH {
                    self.undo.remove(0);
                }
                self.undo.push((before, after));
            }
        }
        let old = joined.map_or_else(Vec::new, |(_, old)| old);
        let mut changed: Vec<_> = old.iter().map(|r| map_pos(changes, r.start, false)..map_pos(changes, r.end, true)).collect();
        let mut shift = 0isize;
        for (range, text) in changes {
            let (start, len) = (range.start.saturating_add_signed(shift), text.chars().count());
            changed.push(start..start + len);
            shift += len as isize - range.len() as isize;
        }
        self.open = Some((now, changed));
    }

    /// The caret was moved: the next edit is a step of its own.
    pub fn end_step(&mut self) {
        self.open = None;
    }

    pub fn undo(&mut self, text: &Rope) -> Option<Snapshot> {
        self.open = None;
        step(&mut self.undo, &mut self.redo, text)
    }

    pub fn redo(&mut self, text: &Rope) -> Option<Snapshot> {
        self.open = None;
        step(&mut self.redo, &mut self.undo, text)
    }

    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }
}

fn step(from: &mut Vec<Step>, back: &mut Vec<Step>, text: &Rope) -> Option<Snapshot> {
    let (to, here) = from.pop()?;
    back.push(((text.clone(), here), to.1));
    Some(to)
}
