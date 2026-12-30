//! What the teammates wrote into their notes: the `remembered` scope of the Crew watch, which turn a
//! change stands under, and the words for it.

use serde_json::Value;
use troupe_protocol::ws::{CrewNoteBy, CrewNoteFrom, CrewPlace, CrewRemembered, CrewRememberedKind as Kind};

pub const SCOPE: &str = "remembered";
/// The most changes the host lists at first.
pub const LISTED: usize = 300;
/// How much of a note one line shows.
const SHOWN: usize = 80;
const SECRET: &str = "a note that looks like a password";

/// The changes the host still has, the oldest first.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Remembered {
    changes: Vec<CrewRemembered>,
}

/// The changes of a frame, without those of a kind this client does not know. None when it has no
/// list at all: an older host answers a scope it does not know with the Crew view.
fn read(frame: &Value) -> Option<Vec<CrewRemembered>> {
    let rows = frame.get("changes")?.as_array()?;
    Some(rows.iter().filter_map(|row| serde_json::from_value(row.clone()).ok()).collect())
}

impl Remembered {
    /// Everything there is. False when the host does not know these.
    pub fn replace(&mut self, frame: &Value) -> bool {
        let Some(changes) = read(frame) else { return false };
        self.changes = changes;
        true
    }

    /// What is new. The ids of the teammates whose notes it is about.
    pub fn add(&mut self, frame: &Value) -> Vec<String> {
        let mut members = Vec::new();
        for change in read(frame).unwrap_or_default() {
            let member = change.member_id.clone();
            if self.put(change) && !members.contains(&member) {
                members.push(member);
            }
        }
        members
    }

    /// One change as the host has it now. False for what is known already: an answer and the frame
    /// about it come in either order.
    pub fn put(&mut self, change: CrewRemembered) -> bool {
        match self.changes.iter_mut().find(|known| known.id == change.id) {
            Some(known) if known.rev >= change.rev => return false,
            Some(known) => *known = change,
            None => self.changes.push(change),
        }
        true
    }

    /// Every change the host still has, the oldest first.
    #[must_use]
    pub fn all(&self) -> &[CrewRemembered] {
        &self.changes
    }

    /// Whether the host may have left out changes made at `since` or later: it listed as many as it
    /// can, and none is older.
    #[must_use]
    pub fn cut(&self, since: i64) -> bool {
        let is_since = |change: &CrewRemembered| i64::try_from(change.from.at).is_ok_and(|at| at >= since);
        self.changes.len() >= LISTED && self.changes.iter().all(is_since)
    }

    #[must_use]
    pub fn get(&self, id: &str) -> Option<&CrewRemembered> {
        self.changes.iter().find(|change| change.id == id)
    }

    /// What the turn with the chat's own id `turn` changed, or work that went on after it and has no
    /// place of its own: `placed` says whether another turn has one.
    #[must_use]
    pub fn of_turn(&self, chat: &str, turn: &str, placed: impl Fn(&str) -> bool) -> Vec<&CrewRemembered> {
        let here = |change: &&CrewRemembered| stands_under(&change.from, chat, turn, &placed);
        let mut out: Vec<&CrewRemembered> = self.changes.iter().filter(here).collect();
        // What may be a password is what one wants to take back at once.
        out.sort_by_key(|change| !change.secret);
        out
    }
}

/// Whether what a teammate did at `from` stands under the turn `turn` of `chat`: it is that turn's, or
/// that of work which went on after it and has no place of its own (`placed`).
#[must_use]
pub fn stands_under(from: &CrewNoteFrom, chat: &str, turn: &str, placed: impl Fn(&str) -> bool) -> bool {
    let own = from.turn_id.as_deref();
    let after = || from.goes_on_with.as_deref() == Some(turn) && !own.is_some_and(placed);
    from.by == CrewNoteBy::Member && from.chat_id.as_deref() == Some(chat) && (own == Some(turn) || after())
}

/// `text` as far as one line shows it.
#[must_use]
pub fn short(text: &str) -> String {
    let mut out: String = text.chars().take(SHOWN).collect();
    if out.len() < text.len() {
        out.push('…');
    }
    out
}

/// What the note says after the change, or said last.
#[must_use]
pub fn note(change: &CrewRemembered) -> Option<&str> {
    let back = change.kind == Kind::Changed && change.undone;
    if back { change.before.as_deref() } else { change.text.as_deref() }
}

/// What the note said on the other side of a change.
#[must_use]
pub fn other(change: &CrewRemembered) -> Option<&str> {
    if change.kind != Kind::Changed {
        return None;
    }
    if change.undone { change.text.as_deref() } else { change.before.as_deref() }
}

fn lead(change: &CrewRemembered) -> &'static str {
    match (change.kind, change.undone) {
        (Kind::Added, false) => "Remembered",
        (Kind::Added, true) => "Forgotten",
        (Kind::Changed, false) => "Changed a note",
        (Kind::Changed, true) => "Changed back",
        (Kind::Removed, false) => "Forgot",
        (Kind::Removed, true) => "Remembered again",
    }
}

fn said(change: &CrewRemembered, words: impl Fn(&str) -> String) -> String {
    let note = note(change).filter(|_| !change.secret);
    let note = note.map_or_else(|| SECRET.to_owned(), |note| format!("\u{201c}{}\u{201d}", words(note)));
    format!("{}: {note}", lead(change))
}

/// `Remembered: “Invoices go out on Fridays”`.
#[must_use]
pub fn line_words(change: &CrewRemembered) -> String {
    said(change, short)
}

/// [`line_words`] with every word of the note.
#[must_use]
pub fn whole_words(change: &CrewRemembered) -> String {
    said(change, str::to_owned)
}

/// Whether the line leaves out something of the change.
#[must_use]
pub fn has_more(change: &CrewRemembered) -> bool {
    let long = |note: &str| note.chars().count() > SHOWN;
    !change.secret && (other(change).is_some() || note(change).is_some_and(long))
}

/// What became of each note in several changes, and whether that was taken back. A teammate who puts
/// notes together changes one of them again and again: that is one note.
fn by_note(changes: &[&CrewRemembered]) -> Vec<(Kind, bool)> {
    let mut notes: Vec<(Kind, bool, Option<&str>)> = Vec::new();
    for change in changes {
        let was = match change.kind {
            Kind::Added => None,
            Kind::Changed => change.before.as_deref(),
            Kind::Removed => change.text.as_deref(),
        };
        let is_it = |note: &(Kind, bool, Option<&str>)| note.0 != Kind::Removed && note.1 == change.undone && was.is_some() && note.2 == was;
        let earlier = notes.iter().rposition(is_it).map(|at| notes.remove(at).0);
        // What is new in this turn is new, however often it was worded.
        let kind = if earlier == Some(Kind::Added) && change.kind == Kind::Changed { Kind::Added } else { change.kind };
        notes.push((kind, change.undone, change.text.as_deref()));
    }
    notes.into_iter().map(|(kind, undone, _)| (kind, undone)).collect()
}

/// The line over several changes of one turn: "Remembered 3 things", or "Remembered 2 things, forgot
/// 1", or "Changed 3 notes, forgot 5" after a teammate tidied up. What was taken back is counted apart.
#[must_use]
pub fn several_words(changes: &[&CrewRemembered]) -> String {
    let notes = by_note(changes);
    let count = |kind| notes.iter().filter(|note| **note == (kind, false)).count();
    let undone = notes.iter().filter(|(_, undone)| *undone).count();
    let said = [("Remembered", count(Kind::Added)), ("Changed", count(Kind::Changed)), ("Forgot", count(Kind::Removed)), ("Took back", undone)];
    let mut out = String::new();
    for (word, n) in said.into_iter().filter(|(_, n)| *n > 0) {
        if out.is_empty() {
            let what = if word == "Changed" { "note" } else { "thing" };
            out = format!("{word} {n} {what}{}", if n == 1 { "" } else { "s" });
        } else {
            // A no-break space: a line may not begin with a number alone.
            out.push_str(&format!(", {}\u{a0}{n}", word.to_lowercase()));
        }
    }
    out
}

/// Where a note of the teammate `name` was learned: "From Shop team, Tuesday". `group` is what the
/// group is called now. None when only the time is known.
#[must_use]
pub fn origin_words(from: &CrewNoteFrom, name: &str, group: Option<&str>, when: &str) -> Option<String> {
    let place = match (from.by, &from.place) {
        (CrewNoteBy::User, _) => "Added by you".to_owned(),
        (CrewNoteBy::Unclear, _) | (_, None) => return None,
        (CrewNoteBy::Member, Some(place)) => match place {
            CrewPlace::Personal => "From your chat".to_owned(),
            CrewPlace::Group { .. } => format!("From {}", group.unwrap_or("a group that is gone")),
            CrewPlace::Teammates => "From work for a teammate".to_owned(),
            CrewPlace::Initiative => format!("From {name}'s own ideas"),
        },
    };
    Some(format!("{place}, {when}"))
}

/// Where a note counts that groups keep to themselves: "only for Board team". `names` has one for each
/// of them, None for one that is gone. None when the note counts everywhere.
#[must_use]
pub fn kept_words(names: &[Option<&str>]) -> Option<String> {
    match names {
        [] => None,
        [Some(name)] => Some(format!("only for {name}")),
        // It is told in a group only when no other one keeps it.
        _ => Some("used nowhere".to_owned()),
    }
}

/// What stands under a note that is `kept` ([`kept_words`]): "Only for Board team, Tuesday" when it was
/// learned there, else where it comes from too: "From a group that is gone, Tuesday · used nowhere".
#[must_use]
pub fn kept_origin(kept: &str, origin: Option<&str>, learned_there: bool, when: Option<&str>) -> String {
    if let Some(origin) = origin.filter(|_| !learned_there) {
        return format!("{origin} \u{b7} {kept}");
    }
    let mut letters = kept.chars();
    let first = letters.next().map(|first| first.to_uppercase().to_string()).unwrap_or_default();
    let when = when.map(|when| format!(", {when}")).unwrap_or_default();
    format!("{first}{}{when}", letters.as_str())
}

/// [`origin_words`] once for `notes` notes that follow each other: "3 notes from Shop team, Tuesday".
#[must_use]
pub fn origin_of_several(words: &str, notes: usize) -> String {
    let mut letters = words.chars();
    match letters.next().filter(|_| notes > 1) {
        Some(first) => format!("{notes} notes {}{}", first.to_lowercase(), letters.as_str()),
        None => words.to_owned(),
    }
}

#[cfg(test)]
#[path = "crew_remembered_tests.rs"]
mod tests;
