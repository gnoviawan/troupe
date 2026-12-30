//! In which groups the lines of a member's notes were learned, and what
//! follows from it: a line is told only where [`Groups`] allows it.
//!
//! This is beside the changes, not in them. Those are a history: old ones go,
//! and a heading or a new date is in none. A line that lost its groups would
//! be told everywhere. It has only the digests of the lines, never words.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::io;
use std::sync::atomic::Ordering;

use serde::{Deserialize, Serialize};
use troupe_protocol::ws::{CrewNoteBy, CrewNoteFrom, CrewRemembered};

use super::lines::{digest, lines, names, words, Line};
use super::row::Row;
use super::{Held, Hire, Remembered, Watch, MAX_SENT};
use crate::crew::home::RoleText;
use crate::crew::memory::line_text;
use crate::crew::model::CrewState;
use crate::crew::place::Place;
use crate::crew::private::{Groups, Retired};
use crate::crew::store::CrewStore;

/// The groups a line was learned in, by its digest. A line that was learned in
/// none, or nobody knows where, is not there.
pub(super) type Known = BTreeMap<String, Vec<String>>;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Learned {
    pub(super) member_id: String,
    pub(super) hire: u64,
    lines: Known,
    /// Those that may be secrets and are in the notes no more, for an undo. A
    /// digest says too much of such a line to be saved.
    #[serde(skip)]
    removed: Known,
}

impl Learned {
    pub(super) fn is_of(&self, (member, hire): &Hire) -> bool {
        self.member_id == *member && self.hire == *hire
    }

    fn retire(&mut self, gone: &Retired) -> bool {
        let mut had = false;
        for learned_in in self.lines.values_mut().chain(self.removed.values_mut()) {
            for id in &mut *learned_in {
                had |= gone.rename(id);
            }
            learned_in.sort();
        }
        had
    }

    /// What the changes say, for a host that kept only those.
    pub(super) fn from_changes(changes: &[Row]) -> Vec<Self> {
        let mut all: Vec<Self> = Vec::new();
        for row in changes {
            let hire = (row.member_id.clone(), row.hire);
            let known = all.iter().find(|learned| learned.is_of(&hire));
            let before = row
                .before
                .as_ref()
                .filter(|_| row.from.by != CrewNoteBy::User);
            let before = before
                .zip(known)
                .and_then(|(line, known)| known.lines.get(&line.digest));
            let mut learned_in = before.cloned().unwrap_or_default();
            learned_in.extend(group_of(&row.from));
            if let Some(line) = row.after.as_ref().filter(|_| !learned_in.is_empty()) {
                add(
                    &mut put(&mut all, &hire).lines,
                    line.digest.clone(),
                    learned_in,
                );
            }
        }
        all
    }
}

pub(super) fn add(known: &mut Known, digest: String, mut learned_in: Vec<String>) {
    learned_in.sort();
    learned_in.dedup();
    if !learned_in.is_empty() {
        known.insert(digest, learned_in);
    }
}

fn put<'a>(all: &'a mut Vec<Learned>, hire: &Hire) -> &'a mut Learned {
    let at = all.iter().position(|learned| learned.is_of(hire));
    let at = at.unwrap_or_else(|| {
        all.push(Learned {
            member_id: hire.0.clone(),
            hire: hire.1,
            lines: Known::new(),
            removed: Known::new(),
        });
        all.len() - 1
    });
    &mut all[at]
}

pub(super) fn group_of(from: &CrewNoteFrom) -> Option<String> {
    let group = from.place.as_ref()?.group()?;
    Some(group.to_string())
}

/// What is in `now` and was not in `was` was learned in `groups`. It stays with
/// the groups of a line that is gone too when both are the same note: other
/// words take nothing out of a group. A line with the words of an earlier one
/// and only another date stays where that was, so it goes into no group either.
fn learn(known: &mut Known, was: &str, now: &str, groups: &[String]) {
    let was: HashSet<&str> = lines(was).into_iter().collect();
    let now: HashSet<&str> = lines(now).into_iter().collect();
    let mut everywhere: HashSet<String> = HashSet::new();
    let mut dated: HashMap<String, Vec<String>> = HashMap::new();
    let mut gone: HashMap<String, Vec<String>> = HashMap::new();
    for line in &was {
        let Some(learned_in) = known.get(&digest(line)) else {
            everywhere.insert(words(line));
            continue;
        };
        if now.contains(line) {
            continue;
        }
        let same = dated.entry(words(line)).or_default();
        same.extend_from_slice(learned_in);
        for name in names(line) {
            gone.entry(name).or_default().extend_from_slice(learned_in);
        }
    }
    for line in now.difference(&was) {
        let digest = digest(line);
        let mut learned_in = known.remove(&digest).unwrap_or_default();
        let words = words(line);
        if everywhere.contains(&words) {
            continue;
        }
        if let Some(same) = dated.get(&words).cloned() {
            add(known, digest, same);
            continue;
        }
        learned_in.extend_from_slice(groups);
        for from in names(line).iter().filter_map(|name| gone.get(name)) {
            learned_in.extend_from_slice(from);
        }
        add(known, digest, learned_in);
    }
}

impl Watch {
    /// The groups a line can come from that was written since the notes were
    /// last read. When two chats worked it can be of either, so what one of
    /// them keeps to itself is kept.
    pub(super) fn groups(&self) -> Vec<String> {
        let works = self.works.values();
        let working = works.filter_map(|work| group_of(&work.from));
        working.chain(self.lost_in.iter().cloned()).collect()
    }

    fn retire(&mut self, gone: &Retired) -> bool {
        let mut had = false;
        for work in self.works.values_mut() {
            had |= gone.rename_origin(&mut work.from);
        }
        for id in &mut self.lost_in {
            had |= gone.rename(id);
        }
        had
    }
}

impl Held {
    /// The groups of the lines of `text`, the notes of `hire` as they are now.
    /// Some of them may have been written since the last reading.
    pub(super) fn learned(&self, hire: &Hire, text: &str) -> Known {
        let mut all = self.saved.learned.iter().flatten();
        let known = all.find(|learned| learned.is_of(hire));
        let mut known = known.map_or_else(Known::new, |learned| {
            let mut known = learned.lines.clone();
            known.extend(learned.removed.clone());
            known
        });
        let watch = self.watched.get(hire);
        if let Some((watch, was)) = watch.and_then(|watch| Some((watch, watch.notes.as_ref()?))) {
            learn(&mut known, was, text, &watch.groups());
        } else if let Some(work) = self.saved.at_work.iter().find(|work| work.is_of(hire)) {
            work.learn(&mut known, text);
        }
        known
    }

    /// The line `after` will be `before` in other words, written in the group
    /// `written_in`, and stays where that was. Answers whether any group has it.
    pub(super) fn stays_with(
        &mut self,
        hire: &Hire,
        before: &Line,
        after: &Line,
        written_in: Option<String>,
    ) -> bool {
        let all = self.saved.learned.get_or_insert_with(Vec::new);
        let known = &mut put(all, hire).lines;
        let mut learned_in = known.get(&before.digest).cloned().unwrap_or_default();
        learned_in.extend(written_in);
        let is_kept = !learned_in.is_empty();
        add(known, after.digest.clone(), learned_in);
        is_kept
    }

    /// Whether the member may be told `line`, which is or was one of its notes,
    /// in `place`.
    pub(super) fn may_tell(&self, hire: &Hire, line: &Line, place: &Place) -> bool {
        let ids = self.learned_in(hire, line);
        ids.is_empty() || self.saved.groups.may_tell(ids, place)
    }

    /// The groups in which `line` was learned, which is or was a note.
    pub(super) fn learned_in(&self, hire: &Hire, line: &Line) -> &[String] {
        let mut all = self.saved.learned.iter().flatten();
        let known = all.find(|learned| learned.is_of(hire));
        let ids = known.and_then(|known| {
            let now = known.lines.get(&line.digest);
            now.or_else(|| known.removed.get(&line.digest))
        });
        ids.map_or(&[], Vec::as_slice)
    }

    /// Whether something that `hire` learned is of a group that `line` is not of.
    pub(super) fn has_beyond(&self, hire: &Hire, line: &Line) -> bool {
        let of_line = self.learned_in(hire, line);
        let mut all = self.saved.learned.iter().flatten();
        let known = all.find(|learned| learned.is_of(hire));
        known.is_some_and(|known| {
            let mut groups = known.lines.values().chain(known.removed.values()).flatten();
            groups.any(|id| !of_line.contains(id))
        })
    }

    /// The host wrote `text` as the notes of `hire`.
    pub(super) fn reads(&mut self, hire: &Hire, text: &str) {
        let known = self.learned(hire, text);
        self.keep_learned(hire, text, known);
    }

    /// Keeps `known` for the notes `text`, without the lines that are neither
    /// in them nor in a change that can bring them back. Answers whether that
    /// is something new.
    pub(super) fn keep_learned(&mut self, hire: &Hire, text: &str, known: Known) -> bool {
        let mut used: HashSet<String> = lines(text).into_iter().map(digest).collect();
        let mut secret = HashSet::new();
        for row in self.saved.changes.iter().filter(|row| row.is_of(hire)) {
            let all = if row.secret { &mut secret } else { &mut used };
            let of = [&row.before, &row.after];
            all.extend(of.into_iter().flatten().map(|line| line.digest.clone()));
        }
        let (lines, others): (Known, Known) = known
            .into_iter()
            .partition(|(digest, _)| used.contains(digest));
        let removed: Known = others
            .into_iter()
            .filter(|(digest, _)| secret.contains(digest))
            .collect();
        let all = self.saved.learned.get_or_insert_with(Vec::new);
        let was = all.iter().find(|learned| learned.is_of(hire));
        let is_same = was.map_or(lines.is_empty() && removed.is_empty(), |was| {
            was.lines == lines && was.removed == removed
        });
        if !is_same {
            let learned = put(all, hire);
            learned.lines = lines;
            learned.removed = removed;
        }
        !is_same
    }

    /// `row` as a client gets it now.
    pub(super) fn view(&self, row: &Row) -> CrewRemembered {
        let mut all = self.saved.learned.iter().flatten();
        let known =
            all.find(|learned| learned.member_id == row.member_id && learned.hire == row.hire);
        let (there, _) = row.swap();
        let learned_in = there
            .zip(known)
            .and_then(|(line, known)| known.lines.get(&line.digest));
        CrewRemembered {
            only_in: learned_in.map_or_else(Vec::new, |ids| self.saved.groups.keeping(ids)),
            ..row.view()
        }
    }

    /// Makes `change`, and answers the changes a watcher has to hear of again:
    /// those whose note counts in other places than before, or comes from one
    /// that has another id.
    fn anew(&mut self, change: impl FnOnce(&mut Self)) -> Vec<String> {
        let before = self.places();
        change(self);
        let mut anew = self.places();
        anew.retain(|id, places| before.get(id).is_some_and(|before| *before != *places));
        let saved = &mut self.saved;
        for row in &mut saved.changes {
            if anew.contains_key(&row.id) {
                saved.rev += 1;
                row.rev = saved.rev;
            }
        }
        anew.into_keys().collect()
    }

    /// Where the note of each change that watchers have counts, and where it
    /// comes from.
    fn places(&self) -> HashMap<String, (Vec<String>, Option<Place>)> {
        let newest = self.saved.changes.iter().rev().take(MAX_SENT);
        newest
            .map(|row| {
                let view = self.view(row);
                (view.id, (view.only_in, view.from.place))
            })
            .collect()
    }

    /// What was learned in the group `gone` gets its new id, also what somebody
    /// who still works there will have learned. Answers like [`Self::anew`],
    /// `None` when there is nothing of it.
    fn retire(&mut self, gone: &Retired) -> Option<Vec<String>> {
        let mut had = false;
        let anew = self.anew(|held| {
            let saved = &mut held.saved;
            had |= saved.groups.retire(gone);
            for row in &mut saved.changes {
                had |= gone.rename_origin(&mut row.from);
            }
            for learned in saved.learned.iter_mut().flatten() {
                had |= learned.retire(gone);
            }
            for work in &mut saved.at_work {
                had |= work.retire(gone);
            }
            for watch in held.watched.values_mut() {
                had |= watch.retire(gone);
            }
        });
        had.then_some(anew)
    }

    /// The groups are those of `crew` now. Answers like [`Self::anew`], `None`
    /// when they are as they were.
    pub(super) fn follow_groups(&mut self, crew: &CrewState) -> Option<Vec<String>> {
        if self.saved.groups.are_of(crew) {
            return None;
        }
        Some(self.anew(|held| held.saved.groups.follow(crew)))
    }
}

impl Remembered {
    /// Which groups keep to themselves, for whatever else a member learns.
    pub(in crate::crew) fn groups(&self) -> Groups {
        self.held.lock().saved.groups.clone()
    }

    /// See [`Held::retire`]. An error says that the file still has the old id.
    /// Call it with the writer of the crew locked.
    pub(in crate::crew) fn retire(&self, gone: &Retired) -> io::Result<()> {
        let anew = self.held.lock().retire(gone);
        if anew.is_none() && !self.unsaved.load(Ordering::Acquire) {
            return Ok(());
        }
        let written = self.write();
        if let Some(anew) = anew.filter(|anew| !anew.is_empty()) {
            self.tell(&anew);
        }
        written
    }
}

impl CrewStore {
    /// Whether a member may be told in `place` what it learned in the groups
    /// `learned_in`. The one rule for whatever a member learns.
    #[must_use]
    pub fn may_tell(&self, learned_in: &[String], place: &Place) -> bool {
        let held = self.remembered.held.lock();
        held.saved.groups.may_tell(learned_in, place)
    }

    /// What `hire` may be told in `place` of `notes`, its notes as they were
    /// just read, and the lines it may not.
    pub(in crate::crew) fn tellable(
        &self,
        hire: &Hire,
        place: &Place,
        notes: &RoleText,
    ) -> (String, Vec<String>) {
        let held = self.remembered.held.lock();
        let known = held.learned(hire, &notes.text);
        if known.is_empty() {
            return (notes.text.clone(), Vec::new());
        }
        let mut told = String::new();
        let mut left_out = Vec::new();
        for (at, segment) in notes.text.split_inclusive('\n').enumerate() {
            // The file was cut here, so nobody knows which line this is of.
            if at == 0 && notes.truncated {
                continue;
            }
            let line = line_text(segment);
            let learned_in = known.get(&digest(line));
            if learned_in.is_none_or(|ids| held.saved.groups.may_tell(ids, place)) {
                told.push_str(segment);
            } else {
                left_out.push(line.to_string());
            }
        }
        (told, left_out)
    }

    /// For each of `raw`, the lines of the notes `text`, the groups that keep
    /// it to themselves.
    pub(in crate::crew) fn only_in(
        &self,
        hire: &Hire,
        text: &str,
        raw: &[&str],
    ) -> Vec<Vec<String>> {
        let held = self.remembered.held.lock();
        let known = held.learned(hire, text);
        let only_in = |line: &&str| {
            let learned_in = known.get(&digest(line));
            learned_in.map_or_else(Vec::new, |ids| held.saved.groups.keeping(ids))
        };
        raw.iter().map(only_in).collect()
    }

    /// The line `raw` of the notes of `hire` counts everywhere from now on,
    /// wherever it was learned. Call it with the writer locked.
    pub(in crate::crew) fn count_everywhere(&self, hire: &Hire, raw: &str) {
        // Else the turn that wrote it, when that still runs, says where it was
        // learned once it is over.
        self.look(hire, |_| {});
        let digest = digest(raw);
        let anew = self.remembered.held.lock().anew(|held| {
            let mut all = held.saved.learned.iter_mut().flatten();
            if let Some(learned) = all.find(|learned| learned.is_of(hire)) {
                learned.lines.remove(&digest);
            }
        });
        if anew.is_empty() {
            self.remembered.save();
        }
        self.remembered.publish(&anew);
    }
}
