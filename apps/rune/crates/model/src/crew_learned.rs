//! The words for what a teammate learned to do in a turn: the line under the answer, and what opens
//! under it.

use troupe_protocol::ws::{CrewSkillChange, CrewSkillChangeKind as Kind};

use crate::crew_remembered::short;

fn quoted(words: &str) -> String {
    format!("\u{201c}{words}\u{201d}")
}

/// Whether a line under an answer tells it. A teammate deletes no skill, and what a newer host calls
/// something else has no words here.
#[must_use]
pub fn is_told(change: &CrewSkillChange) -> bool {
    matches!(change.kind, Kind::Learned | Kind::Changed)
}

/// `Learned: “Monthly invoices”`, `Changed “Monthly invoices”: “Put the total on top.”`. `again` is
/// for one that was taken back and put in place again.
#[must_use]
pub fn line_words(change: &CrewSkillChange, again: bool) -> String {
    let name = quoted(&change.name);
    if change.kind == Kind::Learned {
        let lead = match (change.undone, again) {
            (true, _) => "Taken back",
            (false, true) => "Learned again",
            (false, false) => "Learned",
        };
        return format!("{lead}: {name}");
    }
    if change.undone {
        return format!("Changed back: {name}");
    }
    match (change.added.as_slice(), change.removed.as_slice()) {
        ([], []) => format!("Changed {name}"),
        ([line], [] | [_]) => format!("Changed {name}: {}", quoted(&short(line))),
        ([], [line]) => format!("Changed {name}: took out {}", quoted(&short(line))),
        (new, old) => format!("Changed {} lines of {name}", new.len().max(old.len())),
    }
}

/// What the line leaves out.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct More {
    /// The lines that are new, those of a new skill all of them.
    pub lines: Vec<String>,
    /// What went, as sentences.
    pub went: Vec<String>,
    /// Whose words led to it.
    pub because: Option<String>,
}

impl More {
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.lines.is_empty() && self.went.is_empty() && self.because.is_none()
    }
}

/// What opens under the line. Nothing once it is taken back: the lines are not what counts then.
#[must_use]
pub fn more(change: &CrewSkillChange) -> More {
    if change.undone {
        return More::default();
    }
    let because = change.because.as_deref().map(|wrote| format!("Because you wrote: {}", quoted(wrote)));
    let (new, old) = (change.added.as_slice(), change.removed.as_slice());
    let whole = |line: &str| short(line) == line;
    let on_the_line = change.kind == Kind::Changed && matches!((new, old), ([line], [] | [_]) if whole(line));
    let lines = if on_the_line { Vec::new() } else { new.to_vec() };
    let went = match (new, old) {
        ([_], [was]) => vec![format!("It was {}", quoted(was))],
        // The line has these words already.
        ([], [gone]) if whole(gone) => Vec::new(),
        (_, gone) => gone.iter().map(|line| format!("Gone: {}", quoted(line))).collect(),
    };
    More { lines, went, because }
}

#[cfg(test)]
#[path = "crew_learned_tests.rs"]
mod tests;
