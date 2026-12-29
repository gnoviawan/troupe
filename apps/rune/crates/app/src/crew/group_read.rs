//! How far a group was read. The host keeps one mark for each group and all devices, as it does for
//! a chat (`rail_read`), and this window says so once somebody has looked at the end of the talk.
//! The mark also places the "New" line, so it stands right in a window that never had the group
//! open.
//!
//! An older host keeps no mark. Its groups are never unread, and the line goes by what this window
//! remembers (`talk_seen`).

use std::collections::{BTreeMap, BTreeSet};

use model::crew_group_unread::{GroupRead, NewPart, read_marks, said_upto};
use model::crew_rooms::{self, Reading};
use serde_json::{Value, json};
use troupe_protocol::ws::WsError;

use super::members::Call;
use super::rooms::RoomCall;
use crate::State;
use crate::sync::Pending;

/// The wait before each time a mark that did not get through goes again, in seconds. As for a chat.
const AGAIN: [f64; 3] = [1.0, 5.0, 15.0];
/// How long the end of a talk is in view before it counts as read, in seconds. A talk opens at its
/// end and goes to where the new begins in the frame after that.
const LOOKED: f64 = 0.25;
/// Where "New" stands below the top of the talk it opens at.
const TOP: f32 = 24.0;

#[derive(Clone, Copy, Debug, PartialEq)]
enum Next {
    /// The host has not answered.
    Answer,
    /// It did not get through and goes again then, once a tick has set the time.
    Again(Option<f64>),
    /// The host has it, or it went too often. It does not go again while the talk is on screen.
    Never,
}

/// What this window told the host last of a group.
struct Sent {
    rev: i64,
    tries: usize,
    next: Next,
}

#[derive(Default)]
pub(crate) struct GroupReads {
    /// The host's marks. None for a group of a host that keeps none.
    marks: BTreeMap<String, Option<GroupRead>>,
    /// The marks came over this link.
    told: bool,
    /// The groups whose newest page came since they are watched.
    current: BTreeSet<String>,
    /// The talks on screen whose mark and page are here, and what was new in each.
    open: BTreeMap<String, Option<NewPart>>,
    /// Those that were open when the link was replaced, until their page is here again.
    again: BTreeSet<String>,
    /// The talks that are drawn. One that was not is at its end when it comes.
    drawn: BTreeSet<String>,
    /// The talks somebody pressed on before they were open.
    touched: BTreeSet<String>,
    /// The talks that go to their line once they are drawn.
    goes: BTreeSet<String>,
    /// Since when the end of a talk is in view.
    end_since: BTreeMap<String, f64>,
    sent: BTreeMap<String, Sent>,
}

impl GroupReads {
    /// A `groups` frame.
    pub fn told(&mut self, value: &Value) {
        self.marks = read_marks(value);
        self.told = true;
    }

    /// The group is watched from here on. What is here of it can be old.
    pub fn watched(&mut self, id: &str) {
        self.current.remove(id);
    }

    /// Its newest page is here.
    pub fn arrived(&mut self, id: &str) {
        self.current.insert(id.to_owned());
    }

    pub fn forget(&mut self, id: &str) {
        self.marks.remove(id);
        self.current.remove(id);
        self.open.remove(id);
        self.again.remove(id);
        self.goes.remove(id);
        self.sent.remove(id);
    }

    /// The link was replaced. What was not answered on the old one may not have arrived, so it
    /// goes again on the new one. An answer that came in between is new to who has the talk open.
    pub fn relink(&mut self) {
        self.told = false;
        self.current.clear();
        self.again.extend(self.open.keys().cloned());
        for sent in self.sent.values_mut().filter(|sent| sent.next == Next::Answer) {
            (sent.tries, sent.next) = (0, Next::Again(None));
        }
    }

    fn mark(&self, id: &str) -> Option<GroupRead> {
        self.marks.get(id).copied().flatten()
    }

    /// How far a group was read, once both that and its newest page came over this link. What this
    /// window told the host counts before the host has it.
    fn known(&self, id: &str) -> Option<GroupRead> {
        let mark = self.mark(id).filter(|_| self.told && self.current.contains(id))?;
        let sent = self.sent.get(id).map_or(0, |sent| sent.rev);
        Some(GroupRead { read: mark.read.max(sent), ..mark })
    }

    /// The talk shows what is kept of it, and can still go to its line.
    pub fn is_opening(&self, id: &str) -> bool {
        !self.open.contains_key(id)
    }

    /// Somebody pressed on the talk, so it does not move under them.
    pub fn touch(&mut self, id: &str) {
        self.touched.insert(id.to_owned());
    }

    /// More came below the end that was in view.
    pub fn look_again(&mut self, id: &str) {
        self.end_since.remove(id);
    }

    /// The host knows that everything there was read.
    pub fn is_read(&self, id: &str) -> bool {
        self.mark(id).is_some_and(|mark| !mark.is_unread())
    }

    fn is_unread(&self, id: &str) -> bool {
        self.mark(id).is_some_and(GroupRead::is_unread)
    }

    /// The lines of the talks on screen, to tell when one comes or goes.
    pub fn lines(&self) -> String {
        format!("{:?}", self.open)
    }

    /// Where "New" stands in a group's transcript. None when this window has to say it, because the
    /// host does not.
    pub fn new_at(&self, id: &str, reading: &Reading<'_>) -> Option<Option<usize>> {
        if self.marks.get(id).is_some_and(Option::is_none) {
            return None;
        }
        Some(self.open.get(id).copied().flatten().and_then(|part| part.begins(reading)))
    }
}

impl State {
    /// Whether a row says that something in the group is unread. Not while it is on screen, as for
    /// a chat.
    pub(super) fn group_unread(&self, id: &str) -> bool {
        self.crew_ui.rooms.reads.is_unread(id) && !self.groups_on_screen().iter().any(|shown| shown == id)
    }

    fn unread_groups(&self) -> impl Iterator<Item = &str> {
        let groups = self.crew.groups.iter().filter(|group| !group.archived);
        groups.map(|group| group.id.as_str()).filter(move |id| self.crew_ui.rooms.reads.is_unread(id))
    }

    pub(crate) fn any_unread_group(&self) -> bool {
        self.unread_groups().next().is_some()
    }

    /// "Mark all as read" for the groups.
    pub(crate) fn mark_all_groups_read(&mut self) {
        let reads = &self.crew_ui.rooms.reads;
        let unread: Vec<(String, i64)> =
            self.unread_groups().filter_map(|id| Some((id.to_owned(), reads.mark(id)?.said))).collect();
        log::info!("[crew.read] mark all read ({} groups)", unread.len());
        for (id, rev) in unread {
            self.send_group_read(&id, rev, 0);
        }
    }

    /// Follows the groups on screen: where the new begins in each, and that they were read. The time
    /// is when to look again.
    pub(crate) fn crew_groups_read_tick(&mut self, now: f64, tx: &mut rune::Tx) -> (bool, Option<f64>) {
        let (changed, goes) = self.groups_open_tick();
        for id in goes {
            // Instant, and never past the end: a new part that fits the screen shows there whole.
            tx.scroll_key_to(format!("{}/crew-talk-new", ui::chat::scroll_key(&crew_rooms::scope(&id))), TOP);
        }
        (changed, self.groups_seen_tick(now))
    }

    /// Whether somebody looks at the talk of a group: the window is in front, and nothing is over
    /// the talk. The last view says whether a menu, a sheet or Settings is.
    fn group_looked_at(&self, id: &str) -> bool {
        self.window_watched() && !self.session.strips.overlay_drawn.get() && self.group_talk_on_screen(id)
    }

    /// Keeps the line of each talk on screen, and gives the talks that go to theirs now. Only one
    /// that is at its end goes: who reads further up stays there.
    pub(super) fn groups_open_tick(&mut self) -> (bool, BTreeSet<String>) {
        let shown = self.groups_on_screen();
        let mut changed = self.groups_drawn_tick(&shown);
        for id in &shown {
            let rooms = &self.crew_ui.rooms;
            let reads = &rooms.reads;
            let (Some(mark), Some(group)) = (reads.known(id), rooms.group(id)) else { continue };
            let new = NewPart::of(&group.room, mark);
            let at_end = !reads.drawn.contains(id) || !self.session.chat.reader.is_away(&crew_rooms::scope(id));
            let again = reads.again.contains(id);
            let open = reads.open.get(id).copied();
            let line = open.flatten();
            let next = match open {
                None => new,
                // Nobody looks, so the line goes to where the unread begins now.
                Some(_) if new.is_some() && !self.group_looked_at(id) => new,
                // Nobody saw it come. A line that somebody reads by stays.
                Some(_) if new.is_some() && again && (at_end || line.is_none()) => new,
                // It stays while the talk is open, until the person writes.
                Some(_) => line.filter(|part| part.is_unanswered(&group.room)),
            };
            let shows = next.is_some_and(|part| part.begins(&super::group_transcript::reading(self, group)).is_some());
            let held = open.is_none() && reads.touched.contains(id);
            let goes = shows && next != line && at_end && !held;
            let reads = &mut self.crew_ui.rooms.reads;
            reads.again.remove(id);
            reads.open.insert(id.clone(), next);
            changed |= next != line;
            if goes {
                // It is at another place in a moment, and is looked at from then on.
                reads.end_since.remove(id);
                reads.goes.insert(id.clone());
            }
        }
        let reads = &mut self.crew_ui.rooms.reads;
        reads.open.retain(|id, _| shown.contains(id));
        reads.again.retain(|id| shown.contains(id));
        let goes = std::mem::take(&mut reads.goes).into_iter().filter(|id| shown.contains(id));
        let (now, later): (BTreeSet<String>, BTreeSet<String>) = goes.partition(|id| reads.drawn.contains(id));
        reads.goes = later;
        (changed, now)
    }

    /// Notes which talks are drawn. One that comes on screen is at its end, wherever it was left.
    fn groups_drawn_tick(&mut self, shown: &[String]) -> bool {
        let drawn: BTreeSet<String> = shown.iter().filter(|id| self.group_talk_on_screen(id)).cloned().collect();
        let reads = &mut self.crew_ui.rooms.reads;
        let mut changed = false;
        for id in drawn.difference(&reads.drawn) {
            changed |= self.session.chat.reader.set_at_end(&crew_rooms::scope(id), true);
            reads.touched.remove(id);
        }
        reads.drawn = drawn;
        changed
    }

    /// Tells the host what was read: the talk is on screen, and its end has been in view.
    fn groups_seen_tick(&mut self, now: f64) -> Option<f64> {
        if self.session.status != client::link::Status::Live {
            self.crew_ui.rooms.reads.end_since.clear();
            return None;
        }
        let mut looked = self.groups_on_screen();
        looked.retain(|id| self.group_looked_at(id));
        let reads = &mut self.crew_ui.rooms.reads;
        looked.retain(|id| reads.open.contains_key(id) && !reads.again.contains(id));
        let marks = &reads.marks;
        reads.sent.retain(|id, sent| match sent.next {
            Next::Answer => true,
            // Another device can have read it since.
            Next::Again(_) => marks.get(id).copied().flatten().is_some_and(|mark| mark.read < sent.rev),
            Next::Never => looked.contains(id),
        });
        let reader = &self.session.chat.reader;
        looked.retain(|id| !reader.is_away(&crew_rooms::scope(id)));
        reads.end_since.retain(|id, _| looked.contains(id));

        let mut wake: Option<f64> = None;
        let mut due: Vec<(String, i64, usize)> = Vec::new();
        for (id, sent) in &mut reads.sent {
            let Next::Again(at) = &mut sent.next else { continue };
            let at = *at.get_or_insert(now + AGAIN[sent.tries]);
            if now >= at {
                due.push((id.clone(), sent.rev, sent.tries + 1));
            } else {
                wake = Some(wake.map_or(at, |wake| wake.min(at)));
            }
        }
        for id in looked {
            let since = *reads.end_since.entry(id.clone()).or_insert(now);
            if now < since + LOOKED {
                wake = Some(wake.map_or(since + LOOKED, |wake| wake.min(since + LOOKED)));
                continue;
            }
            let (Some(mark), Some(group)) = (reads.mark(&id), self.crew_ui.rooms.groups.get(&id)) else { continue };
            let upto = said_upto(&group.room, mark);
            if upto > mark.read && reads.sent.get(&id).is_none_or(|sent| sent.rev < upto) {
                due.retain(|(other, ..)| *other != id);
                due.push((id, upto, 0));
            }
        }
        for (id, rev, tries) in due {
            self.send_group_read(&id, rev, tries);
        }
        wake
    }

    fn send_group_read(&mut self, id: &str, rev: i64, tries: usize) {
        let sent = Sent { rev, tries, next: Next::Answer };
        self.crew_ui.rooms.reads.sent.insert(id.to_owned(), sent);
        let call = RoomCall::Read { group: id.to_owned(), rev };
        self.raw_call_with("crew_group_mark_read", json!({"groupId": id, "rev": rev}), |_| Pending::Crew(Call::Room(call, 0)));
    }

    /// The host's answer has the mark as it stands: another device can have read further.
    pub(super) fn group_read_answered(&mut self, id: &str, rev: i64, result: Result<Option<Value>, WsError>) {
        let reads = &mut self.crew_ui.rooms.reads;
        let is_last = |sent: &&mut Sent| sent.rev == rev && sent.next == Next::Answer;
        let sent = reads.sent.get_mut(id).filter(is_last);
        match result {
            Ok(value) => {
                let read = value.as_ref().and_then(|value| value.get("readRev")).and_then(Value::as_i64);
                if let (Some(read), Some(Some(mark))) = (read, reads.marks.get_mut(id)) {
                    mark.read = mark.read.max(read);
                }
                if let Some(sent) = sent {
                    sent.next = Next::Never;
                }
            }
            Err(error) => {
                log::warn!("[crew.read] the mark of group {id} at {rev} did not get through: {}", error.code);
                if let Some(sent) = sent {
                    sent.next = if sent.tries < AGAIN.len() { Next::Again(None) } else { Next::Never };
                }
            }
        }
    }
}
