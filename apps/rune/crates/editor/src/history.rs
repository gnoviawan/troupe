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
    /// ranges of the text now, in order.
    open: Option<(f64, Vec<Range<usize>>)>,
}

impl History {
    /// Records `changes` made over `before`, which left the selection at `after`. `joins`: they
    /// can join the step before them.
    pub fn record(&mut self, before: Snapshot, changes: &[Change], after: Selection, joins: bool, now: f64) {
        self.redo.clear();
        let touch = |old: &[Range<usize>]| {
            changes.iter().any(|(new, _)| old.get(old.partition_point(|old| old.end < new.start)).is_some_and(|old| old.start <= new.end))
        };
        let joined = self.open.take().filter(|(time, old)| joins && now - time < JOIN_DELAY && touch(old));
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
        let mut changed = map_ranges(changes, &old);
        let mut shift = 0isize;
        for (range, text) in changes {
            let (start, len) = (range.start.saturating_add_signed(shift), text.chars().count());
            changed.push(start..start + len);
            shift += len as isize - range.len() as isize;
        }
        // In order and apart, so that a step of many edits doesn't pile them up.
        changed.sort_unstable_by_key(|r| r.start);
        changed.dedup_by(|next, last| {
            let one = next.start <= last.end;
            if one {
                last.end = last.end.max(next.end);
            }
            one
        });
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

/// Where `ranges` (in order) are once `changes` apply, in one pass over both.
fn map_ranges(changes: &[Change], ranges: &[Range<usize>]) -> Vec<Range<usize>> {
    let (mut rest, mut shift) = (changes, 0isize);
    let mut map = |at: usize, after: bool| {
        while let Some(((range, text), next)) = rest.split_first().filter(|((range, _), _)| range.end < at) {
            shift += text.chars().count() as isize - range.len() as isize;
            rest = next;
        }
        map_pos(rest, at, after).saturating_add_signed(shift)
    };
    ranges.iter().map(|r| map(r.start, false)..map(r.end, true)).collect()
}
