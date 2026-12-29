//! What Activity tells beside requests, runs, hand-offs and jobs: what a teammate wrote into their
//! notes, what they learned to do, that they go on with another AI, and that a limit of their AI
//! stopped them. Each stands at a time the host named. What a person did on a page of their own has
//! no row, but for a skill they gave or said yes to: the teammate has something new from it.

use troupe_protocol::ws::{CrewNoteBy, CrewNoteFrom, CrewRemembered, CrewRememberedKind, CrewSkillChange, CrewSkillChangeKind};

use crate::crew_activity::{KEEP_MS, Row, What};
use crate::crew_remembered::short;
use crate::crew_works_told::ms;

const SECRET: &str = "a note that looks like a password";
/// So many notes or skills of a row stand in its second line, and the rest is a number.
const NAMED: usize = 3;

/// What a teammate changed in their notes in one answer.
#[derive(Clone, Debug, PartialEq)]
pub struct Noted<'a> {
    /// At least one, the oldest first.
    changes: Vec<&'a CrewRemembered>,
}

/// What a teammate can do since one answer, or since a person's yes.
#[derive(Clone, Debug, PartialEq)]
pub struct Learned<'a> {
    /// At least one, the oldest first.
    changes: Vec<&'a CrewSkillChange>,
    how: How,
}

/// Who a skill came from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum How {
    /// The teammate wrote it down.
    Own,
    /// The teammate suggested it, and the person said yes.
    Yes,
    /// The person gave them the skill of somebody else. None when that one left since.
    Given(Option<String>),
}

/// A teammate went on with another AI in a new chat.
#[derive(Clone, Debug, PartialEq)]
pub struct Moved {
    pub member: String,
    /// The chat that began then.
    pub chat: String,
    pub at: i64,
    pub ai: String,
    /// None when nobody knows it any more.
    pub before: Option<String>,
}

/// The last answer in a teammate's own chat ended at the limit of their AI.
#[derive(Clone, Debug, PartialEq)]
pub struct Limited {
    pub member: String,
    pub chat: String,
    /// When something was last said there before it stopped.
    pub at: i64,
    /// None for an AI this app has no name for.
    pub ai: Option<String>,
    /// "Leo goes on at 13:00".
    pub on: String,
}

/// All of it, as long as the rows of a page need it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Told<'a> {
    pub noted: Vec<Noted<'a>>,
    pub learned: Vec<Learned<'a>>,
    pub moved: Vec<Moved>,
    pub limited: Vec<Limited>,
}

/// Whether two changes of one teammate came with the same answer. Where the host could not tell the
/// chat, those it found at the same moment are together.
fn same_answer(a: &CrewNoteFrom, b: &CrewNoteFrom) -> bool {
    a.by == b.by && a.chat_id == b.chat_id && a.turn_id == b.turn_id && (a.turn_id.is_some() || a.at == b.at)
}

/// "“Post at 10:00”, “The rent is due on the 5th” and 2 more".
fn listed(names: &[String]) -> String {
    let named = names[..names.len().min(NAMED)].join(", ");
    match names.len().saturating_sub(NAMED) {
        0 => named,
        more => format!("{named} and {more} more"),
    }
}

fn quoted(words: &str) -> String {
    format!("\u{201c}{}\u{201d}", short(words))
}

/// "Taken back", or "1 of 3 taken back". None when all of it stands.
fn taken_back(undone: usize, all: usize) -> Option<String> {
    match undone {
        0 => None,
        n if n == all => Some("Taken back".to_owned()),
        n => Some(format!("{n} of {all} taken back")),
    }
}

/// "remembered 2 things, changed 1": the counts that are not 0.
fn counted(counts: &[(&str, usize)], one: &str, several: &str) -> String {
    let mut out = String::new();
    for (word, n) in counts.iter().filter(|(_, n)| *n > 0) {
        if out.is_empty() {
            out = format!("{word} {n} {}", if *n == 1 { one } else { several });
        } else {
            out.push_str(&format!(", {word} {n}"));
        }
    }
    out
}

impl<'a> Noted<'a> {
    /// `changes`, the oldest first, with those of one answer together. What a person wrote on the page
    /// with the notes is left out.
    #[must_use]
    pub fn of(changes: impl IntoIterator<Item = &'a CrewRemembered>) -> Vec<Self> {
        let mut out: Vec<Self> = Vec::new();
        for change in changes.into_iter().filter(|change| change.from.by != CrewNoteBy::User) {
            let same = |noted: &&mut Self| {
                let first = noted.first();
                first.member_id == change.member_id && same_answer(&first.from, &change.from)
            };
            match out.iter_mut().find(same) {
                Some(noted) => noted.changes.push(change),
                None => out.push(Self { changes: vec![change] }),
            }
        }
        out
    }

    #[must_use]
    pub fn first(&self) -> &'a CrewRemembered {
        self.changes[0]
    }

    fn count(&self, kind: CrewRememberedKind) -> usize {
        self.changes.iter().filter(|change| change.kind == kind).count()
    }

    /// "Leo remembered: “Pak Budi pays on the 25th”", "Leo remembered 3 things". It tells what they did
    /// then, also when it was taken back since: nobody says when that was.
    #[must_use]
    pub fn title(&self, name: &str) -> String {
        if let [change] = self.changes.as_slice() {
            let did = match change.kind {
                CrewRememberedKind::Added => "remembered",
                CrewRememberedKind::Changed => "changed a note",
                CrewRememberedKind::Removed => "forgot",
            };
            return format!("{name} {did}: {}", note(change));
        }
        let kinds = [
            ("remembered", self.count(CrewRememberedKind::Added)),
            ("changed", self.count(CrewRememberedKind::Changed)),
            ("forgot", self.count(CrewRememberedKind::Removed)),
        ];
        format!("{name} {}", counted(&kinds, "thing", "things"))
    }

    /// What the title leaves out: the notes of several, and what was taken back.
    #[must_use]
    pub fn about(&self) -> Vec<String> {
        let notes = (self.changes.len() > 1).then(|| listed(&self.notes()));
        let undone = self.changes.iter().filter(|change| change.undone).count();
        notes.into_iter().chain(taken_back(undone, self.changes.len())).collect()
    }

    /// The words of each note, for a search.
    #[must_use]
    pub fn notes(&self) -> Vec<String> {
        self.changes.iter().map(|change| note(change)).collect()
    }
}

fn note(change: &CrewRemembered) -> String {
    let words = change.text.as_deref().filter(|_| !change.secret);
    words.map_or_else(|| SECRET.to_owned(), quoted)
}

impl<'a> Learned<'a> {
    /// `changes`, the oldest first, each with whom it came from, and those of one answer together.
    #[must_use]
    pub fn of(changes: impl IntoIterator<Item = (&'a CrewSkillChange, How)>) -> Vec<Self> {
        let mut out: Vec<Self> = Vec::new();
        for (change, how) in changes {
            let same = |learned: &&mut Self| {
                let first = learned.first();
                how == How::Own && learned.how == how && first.member_id == change.member_id && same_answer(&first.from, &change.from)
            };
            match out.iter_mut().find(same) {
                Some(learned) => learned.changes.push(change),
                None => out.push(Self { changes: vec![change], how }),
            }
        }
        out
    }

    #[must_use]
    pub fn first(&self) -> &'a CrewSkillChange {
        self.changes[0]
    }

    /// Whether the teammate wrote it down in an answer of theirs.
    #[must_use]
    pub fn is_own(&self) -> bool {
        self.how == How::Own
    }

    /// "Bima learned “Monthly invoices”", "Leo got “Monthly invoices” from Bima", "Bima learned 2
    /// skills".
    #[must_use]
    pub fn title(&self, name: &str) -> String {
        if let How::Given(giver) = &self.how {
            let giver = giver.as_deref().unwrap_or("a past teammate");
            return format!("{name} got {} from {giver}", quoted(&self.first().name));
        }
        let new = self.changes.iter().filter(|change| change.kind == CrewSkillChangeKind::Learned).count();
        if let [change] = self.changes.as_slice() {
            let did = if new == 1 { "learned" } else { "changed the skill" };
            return format!("{name} {did} {}", quoted(&change.name));
        }
        format!("{name} {}", counted(&[("learned", new), ("changed", self.changes.len() - new)], "skill", "skills"))
    }

    #[must_use]
    pub fn about(&self) -> Vec<String> {
        let names = (self.changes.len() > 1).then(|| listed(&self.names()));
        let yes = (self.how == How::Yes).then(|| "You said yes to it".to_owned());
        let undone = self.changes.iter().filter(|change| change.undone).count();
        names.into_iter().chain(yes).chain(taken_back(undone, self.changes.len())).collect()
    }

    #[must_use]
    pub fn names(&self) -> Vec<String> {
        let mut out: Vec<String> = Vec::new();
        for name in self.changes.iter().map(|change| quoted(&change.name)) {
            if !out.contains(&name) {
                out.push(name);
            }
        }
        out
    }
}

impl Moved {
    #[must_use]
    pub fn title(&self, name: &str) -> String {
        format!("{name} goes on with {}", self.ai)
    }

    /// "Mia thought with Claude before".
    #[must_use]
    pub fn about(&self, name: &str) -> String {
        self.before.as_ref().map_or_else(String::new, |before| format!("{name} thought with {before} before"))
    }
}

impl Limited {
    /// "Leo stopped: Claude's limit is reached".
    #[must_use]
    pub fn title(&self, name: &str) -> String {
        match &self.ai {
            Some(ai) => format!("{name} stopped: {ai}'s limit is reached"),
            None => format!("{name} stopped: the AI's limit is reached"),
        }
    }
}

/// `rows` with one for each of `told` of the last [`KEEP_MS`], and only those of `member` when it
/// names one.
#[must_use]
pub fn with_told<'a>(mut rows: Vec<Row<'a>>, told: &'a Told<'a>, now: i64, member: Option<&str>) -> Vec<Row<'a>> {
    let noted = told.noted.iter().map(|noted| (noted.first().member_id.as_str(), ms(noted.first().from.at), What::Noted(noted)));
    let learned = told.learned.iter().map(|learned| (learned.first().member_id.as_str(), ms(learned.first().from.at), What::Learned(learned)));
    let moved = told.moved.iter().map(|moved| (moved.member.as_str(), moved.at, What::Moved(moved)));
    let limited = told.limited.iter().map(|limited| (limited.member.as_str(), limited.at, What::Limited(limited)));
    let all = noted.chain(learned).chain(moved).chain(limited);
    let ours = all.filter(|(who, at, _)| *at >= now - KEEP_MS && member.is_none_or(|id| id == *who));
    rows.extend(ours.map(|(_, at, what)| Row { at, what }));
    rows.sort_by_key(|row| std::cmp::Reverse(row.at));
    rows
}

#[cfg(test)]
#[path = "crew_activity_told_tests.rs"]
mod tests;
