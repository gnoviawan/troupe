//! A member changes or drops one of its notes with `crew_note_change`. The host
//! writes the file, so two chats that do it at once lose nothing.
//!
//! What the person wrote stays, unless they typed something for this answer,
//! and always while the member tidies up. A note that this chat may not be told
//! is refused like one that is not there. While the member tidies, new words may
//! only have the numbers, dates and addresses of the notes: [`facts`]. What a
//! group's note says goes into no note that counts beyond the group: when the
//! member may know something from another group, each word has to stand in a
//! note that the changed one can take it from. The group can be open now and
//! keep to itself later, and then nobody would know where the words are from.
//!
//! No refusal tells the member to read MEMORY.md: it can have lines that this
//! chat is not told.
//!
//! Neither a note nor a change of one is anybody's word for an address or an
//! amount: nothing in here tells `check::known` of it.

use std::collections::HashMap;

use super::facts::{are_in, new_word};
use super::learned::group_of;
use super::lines::{above, digest, is_note, lines, swapped, words, Change, Line};
use super::row::Row;
use super::tidying::Tidying;
use super::{Hire, Remembered};
use crate::crew::made::TurnsOf;
use crate::crew::memory::{entry, fits, note, note_words, Rewritten};
use crate::crew::model::{CrewError, MemberId};
use crate::crew::place::Place;
use crate::crew::private::can_be_of;
use crate::crew::skills::{NotDone, Said};
use crate::crew::store::CrewStore;
use troupe_protocol::ws::{CrewNoteBy, CrewNoteFrom};

impl Remembered {
    /// Whether the notes of a member changed in these turns, as the line under the
    /// answer says.
    pub(crate) fn changed_in(&self, turns: &TurnsOf) -> bool {
        let held = self.held.lock();
        held.saved.changes.iter().any(|row| turns.has(&row.from))
    }
}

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

/// The refusals of the crew, for the member. Those that are about the file are
/// for a person, who can edit it.
impl From<CrewError> for NotDone {
    fn from(error: CrewError) -> Self {
        let (code, message) = if error == CrewError::NoteChanged {
            let changed = "The note was changed meanwhile. Leave it: you are told how it reads \
                           now with the next message. Do not add a second one.";
            ("note_changed", changed)
        } else {
            log::warn!("[crew] a note stays as it was: {error}");
            let not_saved = "The note stays as it was, because the host could not change it. Go \
                             on without it, and do not add a second one.";
            ("not_saved", not_saved)
        };
        Self {
            code,
            message: message.to_string(),
        }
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
        "None of your notes in this chat is called that. Use the id as it stands in the notes \
         you were told, or give the whole line. Do not add a second note.",
    )
}

/// The words of a note as the member gave them, or as it copied the whole line.
fn new_words(given: &str) -> Result<String, NotDone> {
    let new = words(given.trim());
    // "#orders is where Nina posts returns" is a note, and no heading in its line.
    let is_said = new.chars().any(char::is_alphanumeric) && !new.contains("crew-note:");
    if !is_said || note_words(&new).is_err() {
        return refused(
            "invalid_note",
            "Give the words of the note alone, on one line of at most 500 characters.",
        );
    }
    Ok(new)
}

/// The refusal of new words while the member tidies.
fn not_in_notes<T>(what: &str, tidying: Tidying) -> Result<T, NotDone> {
    let then = if tidying == Tidying::Unfinished {
        UNFINISHED
    } else {
        ""
    };
    refused(
        "not_in_notes",
        format!(
            "{what} in none of the notes that this one can take it from. Write only what those \
             notes have, as they have it. If it is in another note, that one was learned in a \
             group: leave both as they are.{then}"
        ),
    )
}

/// What the member can do about a refusal in an answer after it broke off.
const UNFINISHED: &str = " You did not finish tidying up, so its rules hold for this answer too. \
    If the user asked for this change, tell them to ask once more after it.";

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
        let said = self.said_in(chat);
        let is_asked = said.as_ref().is_some_and(Said::is_typed);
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
        let tidying = self.tidying(&hire, &place, &from, said.as_ref());
        if (tidying != Tidying::No || !is_asked) && self.is_of_person(&hire, line) {
            let stays = "The user wrote this note, so it stays.";
            let next = match tidying {
                Tidying::Asked => " Go on with the next one.",
                Tidying::Unfinished => UNFINISHED,
                Tidying::No => {
                    " Do not add a second one. If it is no longer true, tell the user in your \
                     answer."
                }
            };
            return refused("users_note", format!("{stays}{next}"));
        }
        if let Some(new) = &new {
            if note(line).text == *new {
                return Ok(NoteDone::Changed);
            }
            if tidying != Tidying::No {
                let sources = self.sources(&hire, &from, &place, &told, line);
                if !are_in(new, sources.iter()) {
                    let what = "A number, a date or an address in these words is";
                    return not_in_notes(what, tidying);
                }
                let word = new_word(new, sources.iter());
                if let Some(word) = word.filter(|_| self.may_know_beyond(&hire, line)) {
                    return not_in_notes(&format!("The word \"{word}\" is"), tidying);
                }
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

    /// Whether the member can know something from a group that `line` is not of,
    /// also from a note that is gone by now.
    fn may_know_beyond(&self, hire: &Hire, line: &str) -> bool {
        let groups = can_be_of(&self.state(), &hire.0, hire.1);
        let line = Line::of(line);
        let held = self.remembered.held.lock();
        let of_line = held.learned_in(hire, &line);
        groups.iter().any(|id| !of_line.contains(id)) || held.has_beyond(hire, &line)
    }

    /// Whether the person wrote `line`, also when the member reworded it since,
    /// or whether nobody knows that the member did. A note is the member's only
    /// when it began with the member: to reword one, or to write it into the
    /// file anew, makes it nobody else's. That another line, one of the member,
    /// has the same words says nothing for it, only that of a person against it.
    fn is_of_person(&self, hire: &Hire, line: &str) -> bool {
        let id = |line: &str| {
            let found = note(line);
            found.added_at.map(|_| found.id)
        };
        // What a note is known by, and whether it is the member's.
        let mut known: HashMap<String, bool> = HashMap::new();
        let is_members = |known: &HashMap<String, bool>, line: &Line| {
            let is_its = line.is_by().any(|it| known.get(&it) == Some(&true));
            is_its && !line.known_by().any(|it| known.get(&it) == Some(&false))
        };
        let held = self.remembered.held.lock();
        let rows = held.saved.changes.iter();
        for row in rows.filter(|row| row.is_of(hire) && !row.undone) {
            let began = row.before.as_ref().is_none_or(|before| {
                for it in before.known_by() {
                    known.entry(it).or_insert(false);
                }
                let is_its = is_members(&known, before);
                // It is gone. One that is still there and reads the same is another.
                if is_its {
                    for it in before.is_by() {
                        known.remove(&it);
                    }
                }
                is_its
            });
            let Some(after) = &row.after else {
                continue;
            };
            let had_id = after.raw.as_deref().and_then(id);
            if row.from.by == CrewNoteBy::User && had_id.is_some() && had_id == id(line) {
                return true;
            }
            let is_new = began && row.from.by == CrewNoteBy::Member;
            for it in after.known_by() {
                let whose = known.entry(it).or_insert(is_new);
                *whose &= is_new;
            }
        }
        !is_members(&known, &Line::of(line))
    }

    /// The words that `line`, one of the notes `told`, can take a number, a date
    /// or an address from: those of the notes, and what notes had before the turn
    /// of `from` changed or dropped them, when this chat may be told it. Not of
    /// one that was learned in a group `line` is not of: that group can keep to
    /// itself, or do so later, and nobody would know the words are from there.
    fn sources(
        &self,
        hire: &Hire,
        from: &CrewNoteFrom,
        place: &Place,
        told: &str,
        line: &str,
    ) -> Vec<String> {
        let held = self.remembered.held.lock();
        let of_line = held.learned_in(hire, &Line::of(line));
        let rows = held.saved.changes.iter();
        let of_the_turn = rows.filter(|row| {
            row.is_of(hire) && row.from.turn_id.is_some() && row.from.turn_id == from.turn_id
        });
        let before = of_the_turn.filter_map(|row| row.before.clone());
        let before = before.filter(|line| held.may_tell(hire, line, place));
        let all = lines(told).into_iter().map(Line::of).chain(before);
        let near = all.filter(|other| {
            let learned_in = held.learned_in(hire, other);
            learned_in.iter().all(|id| of_line.contains(id))
        });
        near.filter_map(|line| line.raw.as_deref().map(words))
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
