//! Who works in a group now, as the file has it. When the host is killed
//! nobody reads the notes at the end of that work, and what it had written
//! would be told everywhere. The next host finds it here and reads them.
//!
//! It is there for every group: whether one keeps to itself is judged when a
//! note is told.

use std::collections::{BTreeSet, HashSet};

use serde::{Deserialize, Serialize};

use super::learned::{add, Known};
use super::lines::{digest, lines, words};
use super::{Held, Hire};
use crate::crew::model::{CrewState, MemberId};
use crate::crew::store::CrewStore;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct AtWork {
    pub(super) member_id: String,
    pub(super) hire: u64,
    /// The groups it works in.
    groups: BTreeSet<String>,
    /// What the notes had when they were last read: the digest of each line,
    /// and that of its words when they are of no group.
    lines: BTreeSet<String>,
}

/// Not the digest of a line that has only these words.
fn digest_of_words(line: &str) -> String {
    digest(&format!("words {}", words(line)))
}

impl AtWork {
    fn new((member, hire): &Hire) -> Self {
        Self {
            member_id: member.clone(),
            hire: *hire,
            groups: BTreeSet::new(),
            lines: BTreeSet::new(),
        }
    }

    pub(super) fn is_of(&self, (member, hire): &Hire) -> bool {
        self.member_id == *member && self.hire == *hire
    }

    /// For a host that lost what it knew of the notes: each of them can be of
    /// any group its member has a chat for.
    pub(super) fn of_everybody(crew: &CrewState) -> Vec<Self> {
        let mut all: Vec<Self> = Vec::new();
        for chat in &crew.place_chats {
            let Some(group) = chat.place.group() else {
                continue;
            };
            let hire = (chat.member_id.clone(), chat.hire);
            let at = all.iter().position(|work| work.is_of(&hire));
            let at = at.unwrap_or_else(|| {
                all.push(Self::new(&hire));
                all.len() - 1
            });
            all[at].groups.insert(group.to_string());
        }
        all
    }

    fn has(&self, line: &str) -> bool {
        self.lines.contains(&digest(line)) || self.lines.contains(&digest_of_words(line))
    }

    /// What is in `now` and was not in the notes was learned in these groups.
    /// It can also be made of a line that is gone, whose words nobody has any
    /// more, so it is of the groups of those too.
    pub(super) fn learn(&self, known: &mut Known, now: &str) {
        let now: HashSet<&str> = lines(now).into_iter().collect();
        let there: HashSet<String> = now.iter().map(|line| digest(line)).collect();
        let gone = known
            .iter()
            .filter(|(line, _)| self.lines.contains(*line) && !there.contains(*line));
        let mut of: Vec<String> = gone.flat_map(|(_, ids)| ids.clone()).collect();
        of.extend(self.groups.iter().cloned());
        for line in now.into_iter().filter(|line| !self.has(line)) {
            let digest = digest(line);
            let mut learned_in = known.remove(&digest).unwrap_or_default();
            learned_in.extend_from_slice(&of);
            add(known, digest, learned_in);
        }
    }
}

impl Held {
    /// Keeps the groups `hire` works in now, with its notes as they were last
    /// read. Answers whether that is something new.
    pub(super) fn keep_at_work(&mut self, hire: &Hire) -> bool {
        let work = self.watched.get(hire).and_then(|watch| {
            let notes = watch.notes.as_deref()?;
            let groups: BTreeSet<String> = watch.groups().into_iter().collect();
            if groups.is_empty() {
                return None;
            }
            let known = self.learned(hire, notes);
            let mut had = BTreeSet::new();
            for line in lines(notes) {
                let digest = digest(line);
                if !known.contains_key(&digest) {
                    had.insert(digest_of_words(line));
                }
                had.insert(digest);
            }
            Some(AtWork {
                groups,
                lines: had,
                ..AtWork::new(hire)
            })
        });
        let all = &mut self.saved.at_work;
        let at = all.iter().position(|work| work.is_of(hire));
        let was = at.map(|at| all.swap_remove(at));
        let is_new = was != work;
        all.extend(work);
        is_new
    }
}

impl CrewStore {
    /// Reads the notes of those who worked in a group when the last host was
    /// killed. Call it before anybody works or changes a note.
    pub(in crate::crew) fn read_after_a_cut(&self) {
        if self.writable().is_err() {
            return;
        }
        let _writer = self.writer.lock();
        let hires: Vec<Hire> = {
            let held = self.remembered.held.lock();
            let at_work = held.saved.at_work.iter();
            at_work
                .map(|work| (work.member_id.clone(), work.hire))
                .collect()
        };
        for hire in hires {
            let member = MemberId::parse(&hire.0).ok();
            if member.and_then(|member| self.hire_of(&member)).as_ref() == Some(&hire) {
                log::info!("[crew] the notes of {} are read after a cut", hire.0);
                self.look(&hire, |_| {});
            }
        }
    }
}
