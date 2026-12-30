//! A member changes or drops one of its notes with `crew_note_change`. The host
//! writes the file, so two chats that do it at once lose nothing.
//!
//! What the person wrote stays, unless they typed something for this answer,
//! and always while the member tidies up. A note that this chat may not be told
//! is refused like one that is not there. In a turn that tidies, new words may
//! only have the numbers, dates and addresses of the notes: [`facts`].
//!
//! Neither a note nor a change of one is anybody's word for an address or an
//! amount: nothing in here tells `check::known` of it.

use super::facts::are_in;
use super::learned::group_of;
use super::lines::{above, digest, is_note, lines, swapped, words, Change, Line};
use super::row::Row;
use super::Hire;
use crate::crew::memory::{entry, fits, note, note_words, Rewritten};
use crate::crew::model::{CrewError, MemberId};
use crate::crew::place::Place;
use crate::crew::skills::NotDone;
use crate::crew::store::CrewStore;
use crate::crew::tidy::is_tidy_turn;
use troupe_protocol::ws::{CrewNoteBy, CrewNoteFrom};

const LOOK_AGAIN: &str = "Read MEMORY.md again and use the note's id.";

/// What became of the note.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NoteDone {
    Changed,
    Dropped,
}

fn refused<T>(code: &'static str, message: impl Into<String>) -> Result<T, NotDone> {
    let message = message.into();
    Err(NotDone { code, message })
}

/// The refusals of the crew, for the member. None has a word of a note.
impl From<CrewError> for NotDone {
    fn from(error: CrewError) -> Self {
        let (code, message) = match error {
            CrewError::NoteChanged => (
                "note_changed",
                format!("The note is another one by now. {LOOK_AGAIN}"),
            ),
            CrewError::Invalid(message) => ("invalid_note", message),
            other => (
                "not_saved",
                format!("The note stays as it was: {other}. Go on without it."),
            ),
        };
        Self { code, message }
    }
}

/// The one line of `told`, the notes this chat is told, that `name` is for: its
/// id, the whole line, or the words of a line without an id.
fn named<'a>(told: &'a str, name: &str) -> Result<&'a str, NotDone> {
    let name = name.trim();
    let id = name.strip_prefix("crew-note:").unwrap_or(name);
    let has_id = |line: &&str| {
        let found = note(line);
        found.added_at.is_some() && found.id == id
    };
    let is_whole = |line: &&str| line.trim() == name;
    let says = |line: &&str| words(line) == words(name);
    let ways: [&dyn Fn(&&str) -> bool; 3] = [&is_whole, &has_id, &says];
    for is_it in ways {
        let mut all: Vec<&str> = lines(told);
        all.retain(|line| is_note(line) && is_it(line));
        all.sort_unstable();
        all.dedup();
        match all[..] {
            [] => {}
            [line] => return Ok(line),
            _ => {
                return refused(
                    "unknown_note",
                    "More than one of your notes is called that. Give the whole line.",
                )
            }
        }
    }
    refused(
        "unknown_note",
        format!("None of your notes in this chat is called that. {LOOK_AGAIN}"),
    )
}

/// The words of a note as the member gave them, or as it copied the whole line.
fn new_words(given: &str) -> Result<String, NotDone> {
    let new = words(given.trim());
    let new = note_words(&new)?;
    if !is_note(new) || new.contains("crew-note:") {
        return refused("invalid_note", "Give the words of the note alone.");
    }
    Ok(new.to_string())
}

fn tidies(from: &CrewNoteFrom) -> bool {
    let turns = [&from.turn_id, &from.goes_on_with];
    turns.into_iter().flatten().any(|turn| is_tidy_turn(turn))
}

impl CrewStore {
    /// The member that answers in `chat` gives its note `name` the words `new`,
    /// or drops it when there are none.
    pub fn change_own_note(
        &self,
        chat: &str,
        name: &str,
        new: Option<&str>,
    ) -> Result<NoteDone, NotDone> {
        let new = new.map(new_words).transpose()?;
        let is_asked = self.said_in(chat).is_some_and(|said| said.is_typed());
        let _writer = self.writer.lock();
        let who = self.member_working_in(chat).zip(self.place_of(chat));
        let (Some((member, place)), Some(from)) = (who, self.works_from(chat)) else {
            return refused(
                "not_a_member_chat",
                "Only a teammate has notes, in its own chats.",
            );
        };
        self.writable()?;
        let id = MemberId::parse(&member.id)?;
        let hire = (member.id, member.created_at);
        // What the member wrote into the file itself until now belongs to
        // whoever it did before this change.
        self.look(&hire, |_| {});
        let notes = self.member_notes(&id)?;
        let (told, _) = self.tellable(&hire, &place, &notes);
        let line = named(&told, name)?;
        let is_tidying = tidies(&from);
        if (is_tidying || !is_asked) && self.is_of_person(&hire, line) {
            return refused(
                "users_note",
                "The user wrote this note, so it stays. It changes only when the user writes \
                 something new about it.",
            );
        }
        if let Some(new) = &new {
            if note(line).text == *new {
                return Ok(NoteDone::Changed);
            }
            let mut known: Vec<String> = lines(&told).into_iter().map(words).collect();
            known.extend(self.changed_in(&hire, &from, &place));
            if is_tidying && !are_in(new, known.iter()) {
                return refused(
                    "not_in_notes",
                    "A number, a date or an address in these words is in none of your notes. \
                     Write each one exactly as a note has it, or leave the note as it is.",
                );
            }
        }
        let all = lines(&notes.text);
        let at = all.iter().rposition(|other| *other == line);
        let change = Change {
            before: Some(Line::of(line)),
            below: at.and_then(|at| above(&all, at)),
            after: new.as_deref().map(|new| Line::of(&reworded(line, new))),
        };
        self.make_change(&id, &hire, &from, change, || {})?;
        Ok(match new {
            Some(_) => NoteDone::Changed,
            None => NoteDone::Dropped,
        })
    }

    /// Whether the member works in any of its chats now.
    pub(in crate::crew) fn is_at_work(&self, hire: &Hire) -> bool {
        let held = self.remembered.held.lock();
        let watch = held.watched.get(hire);
        watch.is_some_and(|watch| watch.works.values().any(|work| !work.is_silent()))
    }

    /// Writes `change`, which has a line before it, into the file. `computed` is
    /// that of `rewrite_memory`. Call it with the writer locked.
    pub(super) fn make_change(
        &self,
        member: &MemberId,
        hire: &Hire,
        from: &CrewNoteFrom,
        change: Change,
        computed: impl FnMut(),
    ) -> Result<(), CrewError> {
        let (before, after) = (change.before.clone(), change.after.clone());
        if let (Some(before), Some(after)) = (&before, &after) {
            // Before the file has the line: a host that is killed in between
            // would tell it everywhere.
            let is_kept = {
                let mut held = self.remembered.held.lock();
                held.stays_with(hire, before, after, group_of(from))
            };
            if is_kept {
                self.remembered.save();
            }
        }
        let raw = after.as_ref().and_then(|after| after.raw.as_deref());
        let Rewritten { text, .. } = self.rewrite_memory(member, computed, |text| {
            let next = swapped(text, before.as_ref(), raw, None).ok_or(CrewError::NoteChanged)?;
            fits(&next).map(|()| next)
        })?;
        self.keep_out(hire, before.as_ref(), after.as_ref(), None);
        let added = {
            let mut held = self.remembered.held.lock();
            let added = held.add(hire, from, vec![change]);
            held.reads(hire, &text);
            added
        };
        log::info!("[crew] {member} changed one of its notes");
        self.remembered.publish(&added);
        self.announce();
        Ok(())
    }

    /// Whether the person wrote `line`, also when the member reworded it since,
    /// or whether nobody knows that the member did.
    fn is_of_person(&self, hire: &Hire, line: &str) -> bool {
        let now = Line::of(line);
        let id = |line: &str| {
            let found = note(line);
            found.added_at.map(|_| found.id)
        };
        let held = self.remembered.held.lock();
        let rows = held.saved.changes.iter();
        let mut is_members = false;
        for row in rows.filter(|row| row.is_of(hire) && !row.undone) {
            let Some(after) = &row.after else {
                continue;
            };
            let says_it = after.says(&now) || after.digest == now.digest;
            let had_id = after.raw.as_deref().and_then(id);
            if row.from.by == CrewNoteBy::User
                && (says_it || had_id.is_some_and(|had| Some(had) == id(line)))
            {
                return true;
            }
            if says_it {
                is_members = row.from.by == CrewNoteBy::Member;
            }
        }
        !is_members
    }

    /// The words that notes had before the turn of `from` changed or dropped
    /// them, when they may be told in `place`.
    fn changed_in(&self, hire: &Hire, from: &CrewNoteFrom, place: &Place) -> Vec<String> {
        let held = self.remembered.held.lock();
        let rows = held.saved.changes.iter();
        let of_the_turn = rows.filter(|row| {
            row.is_of(hire) && row.from.turn_id.is_some() && row.from.turn_id == from.turn_id
        });
        let before = of_the_turn.filter_map(|row| row.before.as_ref());
        let told = before.filter(|line| held.may_tell(hire, line, place));
        told.filter_map(|line| line.raw.as_deref().map(words))
            .collect()
    }

    /// The change `row`, and those that the member made of the same note after
    /// it, the newest last. Only `row` when the note is as that left it. Call it
    /// with the writer locked.
    pub(super) fn with_later(&self, member: &MemberId, hire: &Hire, row: Row) -> Vec<Row> {
        let Some(mut now) = row.after.clone() else {
            return vec![row];
        };
        let notes = self.homes().notes(member).unwrap_or_default();
        if lines(&notes)
            .into_iter()
            .any(|line| digest(line) == now.digest)
        {
            return vec![row];
        }
        // The turn that runs may have changed it in the file itself.
        self.look(hire, |_| {});
        let held = self.remembered.held.lock();
        let rows = held.saved.changes.iter();
        let id = row.id.clone();
        let rows = rows.skip_while(|other| other.id != id).skip(1);
        let mut all = vec![row];
        for later in rows {
            let is_next = later.is_of(hire)
                && !later.undone
                && later.from.by != CrewNoteBy::User
                && later
                    .before
                    .as_ref()
                    .is_some_and(|before| before.digest == now.digest);
            if is_next {
                all.push(later.clone());
                match &later.after {
                    Some(after) => now = after.clone(),
                    None => break,
                }
            }
        }
        all
    }
}

/// The line `line` with the words `new`: the same note, written now.
fn reworded(line: &str, new: &str) -> String {
    let was = note(line);
    let id = was.added_at.map(|_| was.id);
    entry(new, id)
}
