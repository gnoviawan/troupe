//! The crew's hand-offs outside a group's page: Today, Activity and a member's own chat. They are
//! read while a page that shows them is open, and again when the host says that they changed. A
//! host that never says so has none, and is not asked.

use std::collections::{BTreeMap, BTreeSet};

use model::crew::{CrewPage, WorkspaceMode};
use model::crew_groups::{CrewGroupView, asks_first};
use model::crew_handoffs::{self, HandOffs, LISTED};
use model::crew_requests::{Heard, unknown_command};
use model::crew_room_words::{self as words, AskedBy, Waiter, WaitingWords};
use model::crew_rooms::{Cause, Turn, WaitsFor};
use serde_json::{Value, json};
use troupe_protocol::ws::WsError;

use super::members::Call;
use crate::State;
use crate::ids::now_ms;
use crate::sync::{CLOSED, Pending};

const READ: &str = "crew_handoffs";
/// How often a list is asked for before the page says that it did not load.
const TRIES: u8 = 3;
/// How long after a failed read the next one is, times the tries so far.
const RETRY_MS: f64 = 5_000.0;
/// Starts the name a member's own hand-offs are kept under among the groups' conversations. A
/// group's id has no colon.
const OWN: &str = "member:";

/// Where the hand-offs of one member's own chat are kept.
pub(super) fn own_room(member: &str) -> String {
    format!("{OWN}{member}")
}

pub(super) fn is_own_room(id: &str) -> bool {
    id.starts_with(OWN)
}

/// Whose hand-offs a list has.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Of {
    Everyone,
    /// Those this member asked for or worked on.
    Member(String),
}

#[derive(Default)]
struct List {
    /// Newest first.
    rows: Vec<Turn>,
    /// The host had no more than these.
    whole: bool,
    reading: bool,
    /// The host's number of changes when this was asked for.
    read_at: Option<i64>,
    /// Which of all the reads this was, by when it was asked for: a later one knows more. 0 before
    /// the first.
    read: u32,
    /// The number of the read on the wire.
    sent: u32,
    /// Something changed that the host's number does not count.
    stale: bool,
    /// It was read over a link that dropped since, and the host's number may have moved.
    old: bool,
    tries: u8,
    again_at: f64,
}

impl List {
    /// Whether `turn` would be here if the host had it. A list that was cut has everything made since
    /// its oldest row, in the same millisecond too.
    fn reaches(&self, turn: &Turn) -> bool {
        self.whole || self.rows.iter().map(|row| row.created_at).min().is_some_and(|oldest| oldest <= turn.created_at)
    }
}

#[derive(Default)]
pub(crate) struct HandOffsUi {
    lists: BTreeMap<Of, List>,
    /// The host's number of changes. None until it says one.
    rev: Option<i64>,
    /// Whether the host has said that number, or that it has none.
    heard: Heard,
    unsupported: bool,
    reads: u32,
    /// Which reads of the two lists a member's own chat has.
    held: BTreeMap<String, [u32; 2]>,
    /// The groups the host last named.
    groups: BTreeSet<String>,
    /// The last read that had each hand-off. One that is not here came as the answer to a command.
    listed: BTreeMap<String, u32>,
}

impl HandOffsUi {
    /// The link was replaced: a read on the old one never answers. What was read stays.
    pub fn relink(&mut self) {
        self.rev = None;
        self.unsupported = false;
        for list in self.lists.values_mut() {
            list.reading = false;
            list.read_at = None;
            list.tries = 0;
        }
    }

    /// The link came back. The host's next frame says whether the lists still hold.
    pub(super) fn link_back(&mut self) {
        self.heard.link_back();
        for list in self.lists.values_mut() {
            list.old = true;
        }
    }

    /// What a scene's host has said of the hand-offs.
    pub(super) fn hear(&mut self, heard: Heard) {
        self.heard = heard;
    }

    /// The host refused to say how many changes there were. `unknown` when it does not know of any.
    pub(super) fn refused(&mut self, unknown: bool) {
        if unknown {
            self.heard = Heard::HasNone;
        } else {
            self.heard.refuse();
        }
    }

    /// Whether `of` is the whole truth: read over the link that is live, or known to be empty.
    pub(super) fn known(&self, of: &Of) -> bool {
        self.heard.known() && self.read(of, |list| !list.old)
    }

    /// Whether `of` can be counted: read, over a link that dropped since too, or known to be empty.
    pub(super) fn counted(&self, of: &Of) -> bool {
        self.heard >= Heard::Old && self.read(of, |_| true)
    }

    fn read(&self, of: &Of, holds: impl Fn(&List) -> bool) -> bool {
        let read = || self.lists.get(of).is_some_and(|list| list.read_at.is_some() && holds(list));
        self.rev.is_none() || self.unsupported || read() && !self.failed(of)
    }

    pub fn rows(&self, of: &Of) -> &[Turn] {
        self.lists.get(of).map_or(&[], |list| list.rows.as_slice())
    }

    fn loaded(&self, of: &Of) -> Option<i64> {
        self.lists.get(of)?.read_at
    }

    /// The host has hand-offs and none are read yet.
    pub fn waiting(&self, of: &Of) -> bool {
        self.rev.is_some() && !self.unsupported && !self.lists.get(of).is_some_and(|list| list.read_at.is_some() || list.tries > 0)
    }

    /// The last tries to read them failed.
    pub fn failed(&self, of: &Of) -> bool {
        self.lists.get(of).is_some_and(|list| list.tries >= TRIES)
    }

    /// The group a listed hand-off is in. The outer None is one that is not listed.
    pub(super) fn group_of(&self, turn: &str) -> Option<Option<&str>> {
        self.rows(&Of::Everyone).iter().find(|row| row.id == turn).map(|row| row.group_id.as_deref())
    }

    /// Every hand-off of the crew is here.
    pub(super) fn complete(&self) -> bool {
        self.whole(&Of::Everyone)
    }

    fn whole(&self, of: &Of) -> bool {
        self.lists.get(of).is_some_and(|list| list.whole && list.read_at.is_some())
    }

    /// The host no longer has a hand-off that a member's chat holds: the last list that would have
    /// it has not, and no later one had. The turns of a deleted group go like that. Their `rev` can be
    /// above the host's number then, because that is the highest one left. So `rev` says only of a
    /// turn no list ever had whether the list was asked for before it was made.
    fn gone(&self, member: &str, turn: &Turn) -> bool {
        if !matches!(turn.cause, Cause::Handoff | Cause::Cap) {
            return false;
        }
        let theirs = turn.member_id == member || turn.from_member_id.as_deref() == Some(member);
        let own = theirs.then(|| self.lists.get(&Of::Member(member.to_owned()))).flatten();
        let read = self.lists.get(&Of::Everyone).into_iter().chain(own).filter(|list| list.read_at.is_some());
        let Some(last) = read.filter(|list| list.reaches(turn)).max_by_key(|list| list.read) else { return false };
        match self.listed.get(&turn.id) {
            Some(read) => *read < last.read,
            None => last.read_at >= Some(turn.rev) || turn.group_id.as_ref().is_some_and(|id| !self.groups.contains(id)),
        }
    }

    /// An answer that came: `rows` is what the host has, and `whole` that it has no more.
    fn take(&mut self, of: Of, rows: Vec<Turn>, whole: bool, rev: i64) {
        let list = self.lists.entry(of).or_default();
        (list.rows, list.whole, list.read_at, list.read, list.tries) = (rows, whole, Some(rev), list.sent, 0);
        list.old = false;
        for row in &list.rows {
            let last = self.listed.entry(row.id.clone()).or_default();
            *last = list.read.max(*last);
        }
    }

    /// The hand-offs a scene shows.
    pub fn fill(&mut self, of: Of, rows: Vec<Turn>) {
        self.rev = Some(1);
        self.reads += 1;
        self.lists.insert(of.clone(), List { sent: self.reads, ..List::default() });
        let whole = rows.len() < LISTED;
        self.take(of, rows, whole, 1);
    }
}

impl State {
    /// The member whose own chat is on screen.
    pub(super) fn own_chat_on_screen(&self) -> Option<&str> {
        match &self.crew.crew_page {
            CrewPage::Member { id } if self.in_crew() && !self.crew_ui.about => Some(id),
            _ => None,
        }
    }

    /// The lists the page on screen shows. A member's own is only needed where the crew's does not
    /// reach back far enough: that one also has what others handed on.
    fn hand_offs_shown(&self) -> Vec<Of> {
        if let Some(id) = self.own_chat_on_screen() {
            let ui = &self.crew_ui.hand_offs;
            let whole = ui.loaded(&Of::Everyone).is_none() || ui.complete();
            return std::iter::once(Of::Everyone).chain((!whole).then(|| Of::Member(id.to_owned()))).collect();
        }
        let shown = self.in_crew() && matches!(self.crew.crew_page, CrewPage::Today | CrewPage::Activity)
            || self.code_home_on()
            || self.code_activity_on()
            || self.counts_apart()
            || self.crew.mode == WorkspaceMode::Code && self.job_in_view();
        // Code says on a group's row that something in it waits. Only this list knows the group of a
        // request from a conversation that is not open, unless the chat it is from says it.
        let asked = || {
            self.crew.mode == WorkspaceMode::Code
                && !self.crew.groups.is_empty()
                && self.crew_ui.approvals.pending().any(|r| r.turn_id.as_deref().is_some_and(|id| id.starts_with("crew-")) && !self.crew.only_to_read(&r.session_id))
        };
        if shown || asked() { vec![Of::Everyone] } else { Vec::new() }
    }

    /// The host said how many changes there were, and which groups it has. The hand-offs of a
    /// deleted one are gone, and its number tells only when the newest was among them.
    pub(super) fn hand_offs_changed(&mut self, frame: &Value) {
        let ui = &mut self.crew_ui.hand_offs;
        ui.heard = Heard::Answer;
        let rev = crew_handoffs::rev(frame);
        if rev != ui.rev {
            ui.rev = rev;
            for list in ui.lists.values_mut() {
                list.tries = 0;
            }
        }
        let rows = frame.get("groups").and_then(Value::as_array).into_iter().flatten();
        let groups: BTreeSet<String> = rows.filter_map(|row| row.get("groupId")?.as_str().map(str::to_owned)).collect();
        if !ui.groups.is_subset(&groups) {
            for list in ui.lists.values_mut() {
                list.stale = true;
                list.tries = 0;
            }
        }
        ui.groups = groups;
        for list in ui.lists.values_mut().filter(|list| list.read_at == rev && !list.stale) {
            list.old = false;
        }
    }

    /// Read what is on screen and changed. True when a member's chat has something new to show.
    pub(super) fn hand_offs_tick(&mut self) -> bool {
        let Some(rev) = self.crew_ui.hand_offs.rev.filter(|_| !self.crew_ui.hand_offs.unsupported) else { return false };
        let now = now_ms();
        for of in self.hand_offs_shown() {
            let list = self.crew_ui.hand_offs.lists.entry(of.clone()).or_default();
            if list.reading || (list.read_at == Some(rev) && !list.stale) || list.tries >= TRIES || now < list.again_at {
                continue;
            }
            list.reading = true;
            list.stale = false;
            self.crew_ui.hand_offs.reads += 1;
            list.sent = self.crew_ui.hand_offs.reads;
            let payload = match &of {
                Of::Everyone => json!({"limit": LISTED}),
                Of::Member(id) => json!({"memberId": id, "limit": LISTED}),
            };
            self.raw_call_with(READ, payload, |_| Pending::Crew(Call::HandOffs(of, rev)));
        }
        self.hold_hand_offs()
    }

    /// Give every member's own chat what was read, as a group's page holds its turns. All of them,
    /// so a chat has its cards in the first frame it is on screen.
    fn hold_hand_offs(&mut self) -> bool {
        let mut changed = false;
        for id in self.crew.members.iter().map(|member| member.id.clone()).collect::<Vec<_>>() {
            let of = [Of::Everyone, Of::Member(id.clone())];
            let ui = &self.crew_ui.hand_offs;
            let now = of.each_ref().map(|of| ui.lists.get(of).map_or(0, |list| list.read));
            if ui.held.get(&id).copied().unwrap_or_default() == now {
                continue;
            }
            let room = self.crew_ui.rooms.group_mut(&own_room(&id));
            for of in &of {
                room.room.hold(self.crew_ui.hand_offs.rows(of));
            }
            room.room.drop_turns(|turn| self.crew_ui.hand_offs.gone(&id, turn));
            self.crew_ui.hand_offs.held.insert(id, now);
            changed = true;
        }
        changed
    }

    pub(super) fn hand_offs_read(&mut self, of: Of, rev: i64, result: Result<Option<Value>, WsError>) {
        let ui = &mut self.crew_ui.hand_offs;
        let list = ui.lists.entry(of.clone()).or_default();
        list.reading = false;
        match result {
            Ok(value) => {
                let value = value.unwrap_or_default();
                ui.take(of, crew_handoffs::parse(&value), crew_handoffs::whole(&value), rev);
            }
            Err(e) if e.code == CLOSED => {}
            Err(e) if e.code == "unsupported" || e.code == "forbidden" || unknown_command(&e.code, &e.message) => {
                log::warn!("[crew.handoffs] this host does not list hand-offs: {}", e.code);
                ui.unsupported = true;
            }
            Err(e) => {
                log::warn!("[crew.handoffs] reading the hand-offs failed: {}", e.code);
                list.tries += 1;
                // Also when the host's number is the one of the last good read.
                list.stale = true;
                list.again_at = now_ms() + RETRY_MS * f64::from(list.tries);
            }
        }
    }

    pub(super) fn retry_hand_offs(&mut self) {
        for list in self.crew_ui.hand_offs.lists.values_mut() {
            list.tries = 0;
            list.again_at = 0.0;
        }
    }

    pub(super) fn group_named(&self, id: &str) -> Option<&CrewGroupView> {
        self.crew.groups.iter().find(|group| group.id == id)
    }

    /// Why a turn has not started, with what is known of its member.
    pub(super) fn waiting_words(&self, turn: &Turn) -> WaitingWords {
        words::waiting_words(turn, |id| self.group_called(id), self.waiter(turn))
    }

    /// The same in a few words, after the name.
    pub(super) fn waiting_short(&self, turn: &Turn) -> String {
        words::waiting_short(turn, |id| self.group_called(id), self.waiter(turn))
    }

    fn group_called(&self, id: &str) -> Option<&str> {
        self.group_named(id).map(|group| group.name.as_str())
    }

    fn waiter(&self, turn: &Turn) -> Waiter {
        let paused = self.crew.members.iter().any(|member| member.id == turn.member_id && member.paused);
        let needs_you = match &turn.waits_for {
            Some(WaitsFor::Place(Some(place))) => self.crew.chats_at(&turn.member_id, place).any(|chat| self.chat_needs_you(chat, false)),
            _ => false,
        };
        Waiter { paused, needs_you }
    }

    /// Why a turn did not finish, with the settings that can be the reason.
    pub(super) fn failure_words(&self, turn: &Turn) -> String {
        words::failure_words(turn, self.asked_by(turn))
    }

    fn asked_by(&self, turn: &Turn) -> Option<AskedBy<'_>> {
        let member = self.crew.members.iter().find(|member| member.id == turn.member_id)?;
        let member = asks_first(member.rest.get("approvals").and_then(Value::as_str))?;
        let Some(id) = turn.group_id.as_deref() else { return Some(AskedBy { member, group: None }) };
        let group = self.group_named(id)?;
        let asks = asks_first(group.approvals.as_deref())?;
        Some(AskedBy { member, group: asks.then_some(group.name.as_str()) })
    }

    /// The crew's hand-offs as Activity shows them.
    pub(super) fn crew_hand_offs(&self) -> HandOffs<'_> {
        HandOffs::of(self.crew_ui.hand_offs.rows(&Of::Everyone), |id| self.group_named(id).map(|group| group.name.as_str()))
    }
}
