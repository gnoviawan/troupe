//! One change of one note as it is kept, sent and saved.

use std::collections::HashSet;

use serde::{Deserialize, Serialize};
use troupe_protocol::ws::{CrewNoteBy, CrewNoteFrom, CrewRemembered, CrewRememberedKind};

use super::lines::Line;

/// How long a person can put back what that person took out. After that the
/// words are nowhere, as someone who removes a note expects.
pub(in crate::crew) const WAY_BACK_MS: u64 = 24 * 60 * 60 * 1000;

/// One change of one note.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Row {
    pub(super) id: String,
    pub(super) rev: u64,
    pub(super) member_id: String,
    /// The member's `createdAt`: which hire of the id has the notes.
    pub(super) hire: u64,
    pub(super) from: CrewNoteFrom,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) before: Option<Line>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) after: Option<Line>,
    /// See [`Change::below`](super::lines::Change::below).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) below: Option<String>,
    pub(super) secret: bool,
    pub(super) undone: bool,
    /// When a press on the change took the words out of the file.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) taken_out_at: Option<u64>,
}

/// Drops the changes that [are past](Row::is_past), and what was told earlier of
/// the same notes: it holds the same words, or the ones these were made from.
pub(super) fn drop_past(changes: &mut Vec<Row>, now: u64) {
    let mut dropped = HashSet::new();
    let mut gone = Vec::new();
    for row in changes.iter().filter(|row| row.is_past(now)) {
        dropped.insert(row.id.clone());
        if let (_, Some(words)) = row.swap() {
            let at = row.taken_out_at.unwrap_or(row.from.at);
            gone.push((row.hired(), words.clone(), at));
        }
    }
    while let Some((hire, words, until)) = gone.pop() {
        let told = changes.iter();
        for row in told.filter(|row| row.hired() == hire && row.from.at <= until) {
            let holds = |line: &Option<Line>| line.as_ref().is_some_and(|line| line.says(&words));
            let became = holds(&row.after);
            if !(became || holds(&row.before)) || !dropped.insert(row.id.clone()) {
                continue;
            }
            if let Some(before) = row.before.clone().filter(|_| became) {
                gone.push((hire.clone(), before, row.from.at));
            }
        }
    }
    changes.retain(|row| !dropped.contains(&row.id));
}

impl Row {
    /// Whose notes it is about.
    fn hired(&self) -> (String, u64) {
        (self.member_id.clone(), self.hire)
    }

    pub(super) fn is_of(&self, (member, hire): &(String, u64)) -> bool {
        self.member_id == *member && self.hire == *hire
    }

    /// Whether a person took the words out of the file, and too long ago to put
    /// them back.
    pub(super) fn is_past(&self, now: u64) -> bool {
        let by_user = self.from.by == CrewNoteBy::User;
        let removed = by_user && !self.undone && self.kind() == CrewRememberedKind::Removed;
        let at = self.taken_out_at.or(removed.then_some(self.from.at));
        at.is_some_and(|at| at.saturating_add(WAY_BACK_MS) <= now)
    }

    fn kind(&self) -> CrewRememberedKind {
        match (&self.before, &self.after) {
            (None, _) => CrewRememberedKind::Added,
            (Some(_), Some(_)) => CrewRememberedKind::Changed,
            (Some(_), None) => CrewRememberedKind::Removed,
        }
    }

    /// What is in the file as this left it, and what the next press puts there.
    pub(super) fn swap(&self) -> (Option<&Line>, Option<&Line>) {
        let (before, after) = (self.before.as_ref(), self.after.as_ref());
        if self.undone {
            (before, after)
        } else {
            (after, before)
        }
    }

    pub(super) fn bytes(&self) -> usize {
        let raw = |line: &Option<Line>| line.as_ref()?.raw.as_ref().map(String::len);
        raw(&self.before).unwrap_or(0) + raw(&self.after).unwrap_or(0)
    }

    /// [`Held::view`](super::Held::view) adds the groups that keep it.
    pub(super) fn view(&self) -> CrewRemembered {
        let said = |line: &Option<Line>| line.as_ref().filter(|_| !self.secret)?.said();
        let kind = self.kind();
        let removed = kind == CrewRememberedKind::Removed;
        let (_, to) = self.swap();
        CrewRemembered {
            id: self.id.clone(),
            rev: self.rev,
            member_id: self.member_id.clone(),
            kind,
            text: said(if removed { &self.before } else { &self.after }),
            before: said(&self.before).filter(|_| kind == CrewRememberedKind::Changed),
            secret: self.secret,
            from: self.from.clone(),
            only_in: Vec::new(),
            undone: self.undone,
            can_undo: to.is_none_or(|to| to.raw.is_some()),
        }
    }

    /// The row as it is saved.
    pub(super) fn on_disk(&self) -> Self {
        let mut row = self.clone();
        if row.secret {
            for line in row.before.iter_mut().chain(row.after.iter_mut()) {
                line.raw = None;
            }
            // The one that is not in the file can no longer be put there.
            let gone = if row.undone {
                &mut row.after
            } else {
                &mut row.before
            };
            if let Some(line) = gone {
                line.digest.clear();
            }
        }
        row
    }
}
